// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending the queued notices to the patrons' mobile numbers, by the library's channels
//! (docs/specs/circulation/message-preferences.md, items 15, 20 and 21).
//!
//! Koha sends its SMS queue with `misc/cronjobs/process_message_queue.pl` and an
//! `SMS::Send` driver; Koha Nexus's driver posts to a `WhatsApp` gateway. Here the server
//! sends the pending notices on its own every 15 minutes, as it sends e-mail.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::notices::{
    NoticeFailure, NoticeOutcome, NoticeQueue, PhoneChannel, PhoneReach, PhoneTest, PhoneTestError,
};
use elzevir_domain::mobile_number::MobileNumber;
use elzevir_store::ElzevirStore;
use elzevir_web::{cut_to, short_notice_text};
use jiff::tz::TimeZone;

use crate::logging::{self, Event};
use crate::notice_languages::NoticeLanguages;

/// How long between runs, as for e-mail.
const EVERY: Duration = Duration::from_mins(15);

/// Most notices one run sends.
const BATCH: usize = 100;

/// How long one channel may take to answer (Koha Nexus: 15 seconds).
const TIMEOUT: Duration = Duration::from_secs(15);

/// The hours of the day, in the library's time zone, in which notices go to the phone: a
/// message in the small hours wakes people up (message-preferences.md, item 20a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PhoneHours {
    /// From this hour on.
    pub(crate) from: i8,
    /// Until this hour, not included; 24 is the end of the day.
    pub(crate) until: i8,
}

impl PhoneHours {
    /// `phone_from_hour` and `phone_until_hour` of `[notices]`, 8 and 20 when absent, or what
    /// is wrong with them.
    pub(crate) fn new(from: Option<i8>, until: Option<i8>) -> Result<Self, String> {
        let (from, until) = (from.unwrap_or(8), until.unwrap_or(20));
        if (0..until).contains(&from) && until <= 24 {
            Ok(Self { from, until })
        } else {
            Err(format!(
                "phone_from_hour ({from}) comes before phone_until_hour ({until}), from 0 to 24"
            ))
        }
    }

    /// Whether a notice may go out at `now`.
    fn has(self, now: &jiff::Zoned) -> bool {
        (self.from..self.until).contains(&now.hour())
    }
}

/// The kind of `WhatsApp` gateway, from `gateway` in `[notices.whatsapp]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Gateway {
    /// Evolution API v2, with its instance.
    Evolution { instance: String },
    /// A gateway that takes Koha Nexus's JSON body.
    Json,
}

/// A channel to the phone, from `elzevir.toml`.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Channel {
    /// `WhatsApp`, through a gateway.
    WhatsApp {
        url: String,
        gateway: Gateway,
        token: String,
    },
    /// SMS, through a provider that takes the JSON body.
    Sms {
        url: String,
        token: String,
        max_chars: usize,
    },
    /// Telegram, through the library's bot, to the chats the patrons linked.
    Telegram { api: String, token: String },
    /// A channel that is configured and whose token is not on this computer: what it would
    /// take waits for it (docs/specs/circulation/message-preferences.md, item 20b).
    Stopped(PhoneReach),
}

impl std::fmt::Debug for Channel {
    // The token never goes to a log or an error message.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WhatsApp { url, gateway, .. } => f
                .debug_struct("WhatsApp")
                .field("url", url)
                .field("gateway", gateway)
                .finish_non_exhaustive(),
            Self::Sms { url, max_chars, .. } => f
                .debug_struct("Sms")
                .field("url", url)
                .field("max_chars", max_chars)
                .finish_non_exhaustive(),
            Self::Telegram { api, .. } => f
                .debug_struct("Telegram")
                .field("api", api)
                .finish_non_exhaustive(),
            Self::Stopped(reach) => f.debug_tuple("Stopped").field(&reach.channel).finish(),
        }
    }
}

/// One request to a channel: where it goes, its header and its JSON body.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    url: String,
    header: (&'static str, String),
    body: serde_json::Value,
}

impl Channel {
    /// Which channel this is.
    const fn name(&self) -> PhoneChannel {
        match self {
            Self::WhatsApp { .. } => PhoneChannel::WhatsApp,
            Self::Sms { .. } => PhoneChannel::Sms,
            Self::Telegram { .. } => PhoneChannel::Telegram,
            Self::Stopped(reach) => reach.channel,
        }
    }

    /// Which channel this is and how much of a text it takes: only SMS cuts one.
    pub(crate) const fn reach(&self) -> PhoneReach {
        if let Self::Stopped(reach) = self {
            return *reach;
        }
        PhoneReach {
            channel: self.name(),
            max_chars: match self {
                Self::Sms { max_chars, .. } => *max_chars,
                Self::WhatsApp { .. } | Self::Telegram { .. } | Self::Stopped(_) => 0,
            },
        }
    }

    /// The request that sends `text` to `number`, stored with `+`, or to its linked
    /// Telegram `chat`; `None` for Telegram without a chat, and for a channel that is stopped.
    ///
    /// Koha Nexus: `KohaEasy::Messaging::send_whatsapp` and `send_telegram`.
    fn request(&self, (number, chat): (&str, Option<i64>), text: &str) -> Option<Request> {
        let digits = number.trim_start_matches('+');
        let json = |url: &str, token: &str, text: String| Request {
            url: url.to_owned(),
            header: ("Authorization", format!("Bearer {token}")),
            body: serde_json::json!({ "number": digits, "to": number, "text": text }),
        };
        Some(match self {
            Self::Telegram { api, token } => Request {
                url: format!("{}/bot{token}/sendMessage", api.trim_end_matches('/')),
                header: ("Accept", "application/json".to_owned()),
                body: serde_json::json!({ "chat_id": chat?, "text": text }),
            },
            Self::WhatsApp {
                url,
                gateway: Gateway::Evolution { instance },
                token,
            } => Request {
                url: format!("{}/message/sendText/{instance}", url.trim_end_matches('/')),
                header: ("apikey", token.clone()),
                body: serde_json::json!({ "number": digits, "text": text }),
            },
            Self::WhatsApp {
                url,
                gateway: Gateway::Json,
                token,
            } => json(url, token, text.to_owned()),
            Self::Sms {
                url,
                token,
                max_chars,
            } => json(url, token, cut_to(text, *max_chars)),
            Self::Stopped(_) => return None,
        })
    }
}

/// What a channel did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Taken (2xx).
    Taken,
    /// Refused for good (another 4xx): the next channel may take it.
    Refused,
    /// Not reached, or busy (408, 429, 5xx): the run stops until the next.
    Later,
}

/// The answer an HTTP status means; `None` is no answer.
fn answer(status: Option<u16>) -> Answer {
    match status {
        Some(200..=299) => Answer::Taken,
        Some(408 | 429) | None => Answer::Later,
        Some(400..=499) => Answer::Refused,
        Some(_) => Answer::Later,
    }
}

fn post(agent: &ureq::Agent, request: &Request) -> Answer {
    let sent = agent
        .post(&request.url)
        .header(request.header.0, &request.header.1)
        .header("Content-Type", "application/json")
        .send(request.body.to_string());
    answer(sent.ok().map(|response| response.status().as_u16()))
}

/// What became of one notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delivery {
    /// Taken or failed for good: recorded on the notice.
    Done(NoticeOutcome),
    /// Tried again next run.
    Later,
}

/// The first channel that takes `text` for `number`, trying them in order.
///
/// Koha Nexus: `KohaEasy::Messaging::send_message`.
fn first_taker(
    agent: &ureq::Agent,
    channels: &[Channel],
    to: (&str, Option<i64>),
    text: &str,
) -> Result<PhoneChannel, PhoneTestError> {
    for channel in channels {
        // One without its token takes nothing yet, and what is its own waits for it: passed
        // on, every message could go by the next channel, which may be a paid one.
        if let Channel::Stopped(reach) = channel
            && (reach.channel != PhoneChannel::Telegram || to.1.is_some())
        {
            return Err(PhoneTestError::Unreachable);
        }
        // Telegram without a linked chat passes the message on.
        let Some(request) = channel.request(to, text) else {
            continue;
        };
        match post(agent, &request) {
            Answer::Taken => return Ok(channel.name()),
            Answer::Refused => {}
            Answer::Later => return Err(PhoneTestError::Unreachable),
        }
    }
    Err(PhoneTestError::NotTaken)
}

/// The notice will not go out, and why (docs/specs/circulation/notices.md, item 44).
const fn failed(why: NoticeFailure) -> Delivery {
    Delivery::Done(NoticeOutcome::NotDelivered(why))
}

/// Sends `text` to `number` by the first channel that takes it; fails without a number or
/// a channel that takes it.
///
/// Koha: `C4::Letters::_send_message_by_sms`.
fn deliver(
    agent: Option<&ureq::Agent>,
    channels: &[Channel],
    (number, chat): (Option<&str>, Option<i64>),
    text: &str,
) -> Delivery {
    let Some(agent) = agent else {
        return failed(NoticeFailure::NoChannel);
    };
    let Some(number) = number else {
        return failed(NoticeFailure::BadAddress);
    };
    match first_taker(agent, channels, (number, chat), text) {
        Ok(_) => Delivery::Done(NoticeOutcome::Sent),
        Err(PhoneTestError::NotTaken) => failed(NoticeFailure::NotTaken),
        Err(PhoneTestError::Unreachable) => Delivery::Later,
    }
}

/// The library's channels, for the test message of the notices screen
/// (docs/specs/circulation/message-preferences.md, item 24).
pub(crate) struct Phone(pub(crate) Vec<Channel>);

impl PhoneTest for Phone {
    fn send_test(&self, number: &MobileNumber, text: &str) -> Result<PhoneChannel, PhoneTestError> {
        let agent = crate::http_client::agent(0, TIMEOUT, false)
            .map_err(|_| PhoneTestError::Unreachable)?;
        // A typed number has no chat, so Telegram passes it on (item 25).
        first_taker(&agent, &self.0, (number.as_str(), None), text)
    }

    fn channels(&self) -> Vec<PhoneReach> {
        self.0.iter().map(Channel::reach).collect()
    }
}

/// Sends up to [`BATCH`] pending notices and records each outcome; how many were sent and
/// how many failed, or `None` when the queue or a channel could not be reached.
fn send_pending(
    store: &ElzevirStore,
    channels: &[Channel],
    languages: &NoticeLanguages,
    time_zone: &TimeZone,
) -> Option<(u64, u64)> {
    let mut pending = store.pending_mobiles(BATCH).ok()?;
    if pending.is_empty() {
        return Some((0, 0));
    }
    // Without a channel no agent is needed: every notice fails.
    let agent = if channels.is_empty() {
        None
    } else {
        Some(crate::http_client::agent(0, TIMEOUT, false).ok()?)
    };
    let (mut sent, mut failed) = (0, 0);
    for notice in &mut pending {
        let texts = languages.choose(notice);
        let text = short_notice_text(texts, notice, time_zone);
        let to = (notice.to.as_deref(), notice.chat);
        let outcome = match deliver(agent.as_ref(), channels, to, &text) {
            Delivery::Done(outcome) => outcome,
            Delivery::Later => return None,
        };
        let at = jiff::Timestamp::now().to_zoned(time_zone.clone());
        let marked = store
            .submit(WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice: notice.id,
                outcome,
                at,
            }))
            .map(elzevir_store::Pending::wait);
        if !matches!(
            marked,
            Ok(Ok(WriteOutput::Circulation(
                CirculationOutput::NoticeMarked { .. }
            )))
        ) {
            return None;
        }
        match outcome {
            NoticeOutcome::Sent | NoticeOutcome::SentWithCopies(_) => sent += 1,
            NoticeOutcome::Failed | NoticeOutcome::NotDelivered(_) => failed += 1,
        }
    }
    Some((sent, failed))
}

/// Sends the pending notices to the phone now and then every 15 minutes, in the `hours` of the
/// day it may, until `shutdown` turns true. Outside them the notices wait.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    (channels, hours, t, time_zone): (Vec<Channel>, PhoneHours, Arc<NoticeLanguages>, TimeZone),
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let channels = Arc::new(channels);
    loop {
        let (store_now, channels_now, t_now, zone_now) = (
            Arc::clone(&store),
            Arc::clone(&channels),
            Arc::clone(&t),
            time_zone.clone(),
        );
        let done = tokio::task::spawn_blocking(move || {
            // Without a channel every notice fails, which wakes nobody up.
            let now = jiff::Timestamp::now().to_zoned(zone_now.clone());
            if !channels_now.is_empty() && !hours.has(&now) {
                return Some((0, 0));
            }
            send_pending(&store_now, &channels_now, &t_now, &zone_now)
        })
        .await;
        match done {
            // A quiet run leaves no line in the log.
            Ok(Some((0, 0))) => {}
            Ok(Some((sent, failed))) => {
                logging::emit(
                    &instance,
                    Event::NoticesSent {
                        by: "phone",
                        sent,
                        failed,
                    },
                );
            }
            _ => logging::emit(&instance, Event::NoticesSendFailed { by: "phone" }),
        }
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    const NUMBER: &str = "+5544998765432";

    fn whatsapp(url: &str, gateway: Gateway) -> Channel {
        Channel::WhatsApp {
            url: url.to_owned(),
            gateway,
            token: "secret".to_owned(),
        }
    }

    fn sms(url: &str) -> Channel {
        Channel::Sms {
            url: url.to_owned(),
            token: "secret".to_owned(),
            max_chars: 160,
        }
    }

    /// message-preferences.md, item 20a: from 8:00 to 19:59 by the library's clock.
    #[test]
    fn no_notice_goes_out_at_night() {
        let hours = PhoneHours::new(None, None).unwrap();
        let at = |time: &str| -> jiff::Zoned {
            format!("2026-11-20T{time}[America/Sao_Paulo]")
                .parse()
                .unwrap()
        };
        assert!(!hours.has(&at("00:40-03:00")));
        assert!(!hours.has(&at("07:59-03:00")));
        assert!(hours.has(&at("08:00-03:00")));
        assert!(hours.has(&at("19:59-03:00")));
        assert!(!hours.has(&at("20:00-03:00")));
        let always = PhoneHours::new(Some(0), Some(24)).unwrap();
        assert!(always.has(&at("00:00-03:00")) && always.has(&at("23:59-03:00")));
        assert!(PhoneHours::new(Some(20), Some(8)).is_err());
    }

    #[test]
    fn each_gateway_gets_koha_nexuss_request() {
        let evolution = Gateway::Evolution {
            instance: "biblioteca".to_owned(),
        };
        assert_eq!(
            whatsapp("http://localhost:8080/", evolution).request((NUMBER, None), "Oi"),
            Some(Request {
                url: "http://localhost:8080/message/sendText/biblioteca".to_owned(),
                header: ("apikey", "secret".to_owned()),
                body: serde_json::json!({ "number": "5544998765432", "text": "Oi" }),
            })
        );
        let json = serde_json::json!({ "number": "5544998765432", "to": NUMBER, "text": "Oi" });
        assert_eq!(
            whatsapp("https://gw.example.org/send", Gateway::Json).request((NUMBER, None), "Oi"),
            Some(Request {
                url: "https://gw.example.org/send".to_owned(),
                header: ("Authorization", "Bearer secret".to_owned()),
                body: json,
            })
        );
        let long = "a".repeat(200);
        let cut = sms("https://sms.example.org")
            .request((NUMBER, None), &long)
            .unwrap();
        assert_eq!(
            cut.body["text"].as_str().map(|text| text.chars().count()),
            Some(160)
        );
        let whole = whatsapp("https://gw.example.org", Gateway::Json)
            .request((NUMBER, None), &long)
            .unwrap();
        assert_eq!(whole.body["text"].as_str(), Some(long.as_str()));
        // Telegram goes to the linked chat, and passes a number without one on.
        let bot = Channel::Telegram {
            api: "https://api.telegram.org/".to_owned(),
            token: "123:abc".to_owned(),
        };
        assert_eq!(bot.request((NUMBER, None), "Oi"), None);
        assert_eq!(
            bot.request((NUMBER, Some(77)), "Oi")
                .map(|request| (request.url, request.body)),
            Some((
                "https://api.telegram.org/bot123:abc/sendMessage".to_owned(),
                serde_json::json!({ "chat_id": 77, "text": "Oi" })
            ))
        );
    }

    #[test]
    fn the_token_stays_out_of_debug() {
        let shown = format!("{:?}", sms("https://sms.example.org"));
        assert!(!shown.contains("secret"), "{shown}");
    }

    #[test]
    fn statuses_take_refuse_or_wait() {
        assert_eq!(answer(Some(201)), Answer::Taken);
        assert_eq!(answer(Some(400)), Answer::Refused);
        assert_eq!(answer(Some(404)), Answer::Refused);
        for busy in [Some(408), Some(429), Some(500), Some(503), None] {
            assert_eq!(answer(busy), Answer::Later);
        }
    }

    /// A gateway on this machine that answers each request with the next status; the
    /// requests it read, as their first lines.
    fn gateway(statuses: Vec<u16>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let mut lines = Vec::new();
            for status in statuses {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                lines.push(first.trim().to_owned());
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
            lines
        });
        (url, served)
    }

    #[test]
    fn a_refused_notice_goes_by_the_next_channel_and_a_busy_one_waits() {
        let agent = crate::http_client::agent(0, TIMEOUT, false).unwrap();
        let (url, served) = gateway(vec![400, 200]);
        let channels = [whatsapp(&url, Gateway::Json), sms(&format!("{url}/sms"))];
        assert_eq!(
            deliver(Some(&agent), &channels, (Some(NUMBER), None), "Oi"),
            Delivery::Done(NoticeOutcome::Sent)
        );
        assert_eq!(
            served.join().unwrap(),
            ["POST / HTTP/1.1", "POST /sms HTTP/1.1"]
        );
        let (url, served) = gateway(vec![503]);
        let channels = [whatsapp(&url, Gateway::Json), sms(&url)];
        assert_eq!(
            deliver(Some(&agent), &channels, (Some(NUMBER), None), "Oi"),
            Delivery::Later
        );
        assert_eq!(served.join().unwrap().len(), 1);
        let (url, served) = gateway(vec![404]);
        assert_eq!(
            deliver(Some(&agent), &[sms(&url)], (Some(NUMBER), None), "Oi"),
            failed(NoticeFailure::NotTaken)
        );
        served.join().unwrap();
    }

    /// message-preferences.md, item 20b.
    #[test]
    fn a_notice_waits_for_the_channel_without_its_token_and_is_not_lost() {
        let agent = crate::http_client::agent(0, TIMEOUT, false).unwrap();
        let stopped = |channel| {
            Channel::Stopped(PhoneReach {
                channel,
                max_chars: 0,
            })
        };
        // The SMS behind it is not used in its place.
        let nowhere = sms("http://127.0.0.1:9");
        assert_eq!(
            deliver(
                Some(&agent),
                &[stopped(PhoneChannel::WhatsApp), nowhere],
                (Some(NUMBER), None),
                "Oi"
            ),
            Delivery::Later
        );
        // Telegram never takes a number without a linked chat, so it holds only those with one.
        let (url, served) = gateway(vec![200]);
        let channels = [stopped(PhoneChannel::Telegram), sms(&url)];
        assert_eq!(
            deliver(Some(&agent), &channels, (Some(NUMBER), Some(77)), "Oi"),
            Delivery::Later
        );
        assert_eq!(
            deliver(Some(&agent), &channels, (Some(NUMBER), None), "Oi"),
            Delivery::Done(NoticeOutcome::Sent)
        );
        served.join().unwrap();
    }

    #[test]
    fn without_a_channel_or_a_number_the_notice_fails() {
        assert_eq!(
            deliver(None, &[], (Some(NUMBER), None), "Oi"),
            failed(NoticeFailure::NoChannel)
        );
        let agent = crate::http_client::agent(0, TIMEOUT, false).unwrap();
        let channels = [sms("http://127.0.0.1:9")];
        assert_eq!(
            deliver(Some(&agent), &channels, (None, None), "Oi"),
            failed(NoticeFailure::BadAddress)
        );
    }

    #[test]
    fn the_test_message_names_the_channel_that_took_it() {
        let (url, served) = gateway(vec![400, 200]);
        let phone = Phone(vec![whatsapp(&url, Gateway::Json), sms(&url)]);
        let number = MobileNumber::try_from(NUMBER.to_owned()).unwrap();
        assert_eq!(phone.send_test(&number, "Teste"), Ok(PhoneChannel::Sms));
        served.join().unwrap();
        let (url, served) = gateway(vec![404]);
        let phone = Phone(vec![sms(&url)]);
        assert_eq!(
            phone.send_test(&number, "Teste"),
            Err(PhoneTestError::NotTaken)
        );
        served.join().unwrap();
    }
}
