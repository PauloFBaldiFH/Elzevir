// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking the patrons' Telegram chats: the server reads the library's bot now and then
//! (docs/specs/circulation/message-preferences.md, item 26).
//!
//! Koha Nexus runs `kei-telegram-link` from cron every two minutes; here the server reads
//! the bot on its own, as often, and keeps the last message read in the database.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::notices::{NoticeQueue, TelegramChange};
use elzevir_domain::mobile_number::{MobileNumber, NumberDefaults};
use elzevir_store::ElzevirStore;
use elzevir_web_templates::I18n;
use jiff::tz::TimeZone;
use serde::Deserialize;

/// How long between readings (Koha Nexus: every two minutes).
const EVERY: Duration = Duration::from_mins(2);

/// How long the bot may take to answer.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Most bytes of one answer of the bot: 100 messages fit well within it.
const MAX_ANSWER: u64 = 1024 * 1024;

/// The bot, from `[notices.telegram]` in `elzevir.toml`.
#[derive(Clone)]
pub(crate) struct Bot {
    /// The Bot API's address.
    pub(crate) api: String,
    /// The bot's token.
    pub(crate) token: String,
}

/// The answer of `getUpdates`.
#[derive(Debug, Deserialize)]
struct Updates {
    ok: bool,
    #[serde(default)]
    result: Vec<Update>,
}

/// One message the bot received.
#[derive(Debug, Deserialize)]
struct Update {
    update_id: i64,
    message: Option<Message>,
}

#[derive(Debug, Deserialize)]
struct Message {
    chat: Chat,
    from: Option<User>,
    contact: Option<Contact>,
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Chat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Deserialize)]
struct User {
    id: i64,
}

#[derive(Debug, Deserialize)]
struct Contact {
    phone_number: String,
    user_id: Option<i64>,
}

/// What a message in a private chat asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    /// The sender's own contact, with its number.
    Link(MobileNumber),
    /// A contact of someone else, or one whose number is not one.
    NotOwn,
    /// `/stop`.
    Stop,
    /// Anything else: the bot asks for the contact.
    Other,
}

/// The chat and what its message asks for; `None` for a message out of a private chat.
///
/// Koha Nexus: `KohaEasy::Messaging::telegram_poll`.
fn read_update(update: &Update, numbers: &NumberDefaults) -> Option<(i64, Read)> {
    let message = update.message.as_ref()?;
    if message.chat.kind != "private" {
        return None;
    }
    let chat = message.chat.id;
    if let Some(contact) = &message.contact {
        let own =
            contact.user_id.is_some() && contact.user_id == message.from.as_ref().map(|u| u.id);
        let digits: String = contact
            .phone_number
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        return Some(match MobileNumber::read(&format!("+{digits}"), numbers) {
            Ok((number, _)) if own => (chat, Read::Link(number)),
            _ => (chat, Read::NotOwn),
        });
    }
    if message
        .text
        .as_deref()
        .is_some_and(|text| text.starts_with("/stop"))
    {
        return Some((chat, Read::Stop));
    }
    Some((chat, Read::Other))
}

impl Bot {
    fn call(
        &self,
        agent: &ureq::Agent,
        method: &str,
        body: &serde_json::Value,
    ) -> Result<String, String> {
        let url = format!(
            "{}/bot{}/{method}",
            self.api.trim_end_matches('/'),
            self.token
        );
        let mut response = agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            // The error would name the address, and with it the token.
            .map_err(|_| format!("Telegram {method}: no answer"))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_string()
            .map_err(|_| format!("Telegram {method}: unreadable answer"))?;
        if (200..300).contains(&status) {
            Ok(text)
        } else {
            Err(format!("Telegram {method}: HTTP {status}"))
        }
    }
}

/// The bot's answer to what a message asked for, once the store applied it: the text's
/// key, and whether it asks for the contact with its button.
fn reply(read: &Read, linked: usize) -> (&'static str, bool) {
    match read {
        Read::Link(_) if linked > 0 => ("telegram-linked", false),
        Read::Link(_) => ("telegram-no-patron", false),
        Read::NotOwn => ("telegram-not-own", false),
        Read::Stop => ("telegram-stopped", false),
        Read::Other => ("telegram-start", true),
    }
}

/// The body of the bot's reply in `chat`.
fn reply_body(t: &I18n, chat: i64, (key, ask): (&str, bool)) -> serde_json::Value {
    let markup = if ask {
        serde_json::json!({
            "keyboard": [[{ "text": t.get("telegram-button"), "request_contact": true }]],
            "resize_keyboard": true,
            "one_time_keyboard": true,
        })
    } else {
        serde_json::json!({ "remove_keyboard": true })
    };
    serde_json::json!({ "chat_id": chat, "text": t.get(key), "reply_markup": markup })
}

/// Reads the bot's new messages, applies them and answers each; how many chats were linked.
fn read_bot(
    store: &ElzevirStore,
    bot: &Bot,
    (t, numbers, time_zone): (&I18n, &NumberDefaults, &TimeZone),
) -> Result<usize, String> {
    let offset = store.telegram_offset().map_err(|e| e.to_string())?;
    let agent = crate::http_client::agent(0, TIMEOUT, false)?;
    let request = serde_json::json!({
        "offset": offset, "timeout": 0, "allowed_updates": ["message"],
    });
    let answer: Updates = serde_json::from_str(&bot.call(&agent, "getUpdates", &request)?)
        .map_err(|_| "Telegram getUpdates: unreadable answer".to_owned())?;
    if !answer.ok {
        return Err("Telegram getUpdates: refused".to_owned());
    }
    let Some(last) = answer.result.iter().map(|update| update.update_id).max() else {
        return Ok(0);
    };
    let reads: Vec<(i64, Read)> = answer
        .result
        .iter()
        .filter_map(|update| read_update(update, numbers))
        .collect();
    let changes = reads
        .iter()
        .filter_map(|(chat, read)| match read {
            Read::Link(number) => Some(TelegramChange::Link {
                chat: *chat,
                number: number.clone(),
            }),
            Read::Stop => Some(TelegramChange::Unlink { chat: *chat }),
            Read::NotOwn | Read::Other => None,
        })
        .collect();
    let applied = store
        .submit(WriteCommand::Circulation(
            CirculationCommand::ReadTelegram {
                changes,
                next_update: last.saturating_add(1),
                at: jiff::Timestamp::now().to_zoned(time_zone.clone()),
            },
        ))
        .map(elzevir_store::Pending::wait);
    let Ok(Ok(WriteOutput::Circulation(CirculationOutput::TelegramRead { linked }))) = applied
    else {
        return Err("the bot's messages could not be recorded".to_owned());
    };
    // Each change has its count, in the order of the reads that made one.
    let mut counts = linked.into_iter();
    let mut chats = 0;
    for (chat, read) in &reads {
        let count = match read {
            Read::Link(_) | Read::Stop => counts.next().unwrap_or_default(),
            Read::NotOwn | Read::Other => 0,
        };
        if matches!(read, Read::Link(_)) && count > 0 {
            chats += 1;
        }
        // A reply that does not go is not worth stopping for: the link is recorded.
        drop(bot.call(
            &agent,
            "sendMessage",
            &reply_body(t, *chat, reply(read, count)),
        ));
    }
    Ok(chats)
}

/// Reads the bot now and then every two minutes, until `shutdown` turns true.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    (bot, t, numbers, time_zone): (Bot, Arc<I18n>, NumberDefaults, TimeZone),
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        let (store_now, bot_now, t_now, numbers_now, zone_now) = (
            Arc::clone(&store),
            bot.clone(),
            Arc::clone(&t),
            numbers.clone(),
            time_zone.clone(),
        );
        let done = tokio::task::spawn_blocking(move || {
            read_bot(&store_now, &bot_now, (&t_now, &numbers_now, &zone_now))
        })
        .await;
        match done {
            Ok(Ok(0)) => {}
            Ok(Ok(linked)) => crate::logging::emit(
                &instance,
                crate::logging::Event::NoticesSent {
                    by: "telegram_link",
                    sent: u64::try_from(linked).unwrap_or(u64::MAX),
                    failed: 0,
                },
            ),
            _ => crate::logging::emit(
                &instance,
                crate::logging::Event::NoticesSendFailed {
                    by: "telegram_link",
                    cause: "unavailable",
                },
            ),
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
    use std::io::{BufRead, BufReader, Read as _, Write};
    use std::net::TcpListener;

    use super::*;

    /// A Bot API on this machine that answers each request with the next body; the
    /// requests it read, as their path and body.
    fn bot_api(answers: Vec<&'static str>) -> (Bot, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let bot = Bot {
            api: format!("http://{}", listener.local_addr().unwrap()),
            token: "123:abc".to_owned(),
        };
        let api = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in answers {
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
                let path = first.split(' ').nth(1).unwrap().to_owned();
                seen.push(format!("{path} {}", String::from_utf8(body).unwrap()));
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
            seen
        });
        (bot, api)
    }

    #[test]
    fn the_bot_is_read_from_the_stored_offset_and_answers_each_chat() {
        let directory = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &directory.path().join("elzevir.db"),
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        let t = I18n::english().unwrap();
        let numbers = NumberDefaults::default();
        let (bot, api) = bot_api(vec![
            r#"{"ok":true,"result":[{"update_id":40,"message":{"chat":{"id":7,"type":"private"},
               "from":{"id":5},"contact":{"phone_number":"5544998765432","user_id":5}}}]}"#,
            r#"{"ok":true,"result":{}}"#,
            r#"{"ok":true,"result":[]}"#,
            r#"{"ok":false}"#,
        ]);
        let settings = (&t, &numbers, &TimeZone::UTC);
        // No patron has the number: nothing is linked, and the chat is told so.
        assert_eq!(read_bot(&store, &bot, settings), Ok(0));
        assert_eq!(read_bot(&store, &bot, settings), Ok(0));
        let refused = read_bot(&store, &bot, settings).unwrap_err();
        assert!(!refused.contains("123:abc"), "{refused}");
        let seen = api.join().unwrap();
        assert!(
            seen[0].starts_with("/bot123:abc/getUpdates {"),
            "{}",
            seen[0]
        );
        assert!(seen[0].contains(r#""offset":0"#), "{}", seen[0]);
        assert!(
            seen[1].starts_with("/bot123:abc/sendMessage {"),
            "{}",
            seen[1]
        );
        assert!(
            seen[1].contains(&t.get("telegram-no-patron")),
            "{}",
            seen[1]
        );
        // The next reading starts after the last message read.
        assert!(seen[2].contains(r#""offset":41"#), "{}", seen[2]);
        assert!(seen[3].contains(r#""offset":41"#), "{}", seen[3]);
    }

    fn updates(json: &str) -> Vec<Update> {
        let answer: Updates = serde_json::from_str(json).unwrap();
        assert!(answer.ok);
        answer.result
    }

    #[test]
    fn a_private_chat_links_its_own_contact_and_stops() {
        let numbers = NumberDefaults::default();
        let read = updates(
            r#"{"ok":true,"result":[
              {"update_id":10,"message":{"chat":{"id":7,"type":"private"},"from":{"id":5},
               "contact":{"phone_number":"55 44 99876-5432","user_id":5}}},
              {"update_id":11,"message":{"chat":{"id":7,"type":"private"},"from":{"id":5},
               "contact":{"phone_number":"5544998765432","user_id":6}}},
              {"update_id":12,"message":{"chat":{"id":7,"type":"private"},"from":{"id":5},
               "text":"/stop"}},
              {"update_id":13,"message":{"chat":{"id":7,"type":"private"},"text":"oi"}},
              {"update_id":14,"message":{"chat":{"id":-9,"type":"group"},"text":"/stop"}},
              {"update_id":15}
            ]}"#,
        )
        .iter()
        .map(|update| read_update(update, &numbers))
        .collect::<Vec<_>>();
        let number = MobileNumber::try_from("+5544998765432".to_owned()).unwrap();
        assert_eq!(
            read,
            [
                Some((7, Read::Link(number))),
                Some((7, Read::NotOwn)),
                Some((7, Read::Stop)),
                Some((7, Read::Other)),
                None,
                None,
            ]
        );
    }

    #[test]
    fn the_bot_answers_each_read() {
        let number = MobileNumber::try_from("+5544998765432".to_owned()).unwrap();
        assert_eq!(
            reply(&Read::Link(number.clone()), 2),
            ("telegram-linked", false)
        );
        assert_eq!(reply(&Read::Link(number), 0), ("telegram-no-patron", false));
        assert_eq!(reply(&Read::Other, 0), ("telegram-start", true));
        let t = I18n::portuguese().unwrap();
        let body = reply_body(&t, 7, ("telegram-start", true));
        assert_eq!(body["chat_id"], 7);
        assert_eq!(
            body["reply_markup"]["keyboard"][0][0]["request_contact"],
            true
        );
        let body = reply_body(&t, 7, ("telegram-stopped", false));
        assert_eq!(body["reply_markup"]["remove_keyboard"], true);
    }
}
