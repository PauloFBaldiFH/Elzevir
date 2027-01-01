// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending the queued e-mail notices (docs/specs/circulation/notices.md, part c).
//!
//! Koha runs `misc/cronjobs/process_message_queue.pl` every 15 minutes from cron; here the
//! server sends the pending notices on its own, as often. The text is written when the
//! notice goes out, in the server's language.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::basket_mail::{OrderMail, OrderMessage};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::interlibrary::partner_mail::{AskMail, AskMessage};
use elzevir_app::notices::{
    MailNow, MailNowError, NoticeFailure, NoticeId, NoticeOutcome, NoticeQueue, PendingNotice,
};
use elzevir_app::page_problems::PageProblemCommand;
use elzevir_app::patrons::PatronCommand;
use elzevir_app::purchase_suggestions::{SuggestionCommand, SuggestionToTell};
use elzevir_app::record_reports::RecordReportCommand;
use elzevir_app::self_registration::RegistrationsToTell;
use elzevir_app::serial_claims::{ClaimMail, ClaimMessage, Recipient};
use elzevir_domain::notice::Transport as Channel;
use elzevir_domain::technical_policy::TechnicalPolicy;
use elzevir_store::ElzevirStore;
use elzevir_web::{
    mistakes_text, notice_text, overdue_report_text, passed_on_report_text, problems_text,
};
use elzevir_web_templates::I18n;
use jiff::tz::TimeZone;
use lettre::address::Envelope;
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, Mailboxes, MessageBuilder};
use lettre::transport::smtp::Error as SmtpError;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, Message, SmtpTransport, Transport};
use sha2::{Digest, Sha256};

use crate::clock_watch::Clock;
use crate::logging::{self, Event};
use crate::notice_languages::NoticeLanguages;
use crate::notice_queue::{self, Delivery, Done, RefusedKeys, Stopped, failed};

/// How long between runs (Koha's crontab runs the queue every 15 minutes).
const EVERY: Duration = Duration::from_mins(15);

/// How long the mail server may take in each step of a mail that somebody waits for.
const PATIENCE: Duration = Duration::from_secs(10);

/// How the connection to the mail server is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    /// TLS from the start (port 465).
    Tls,
    /// Plain, then `STARTTLS`, which must succeed (port 587).
    StartTls,
    /// No protection, for a server on the same machine.
    None,
}

/// The mail server, from `[notices.email]` in `elzevir.toml`.
#[derive(Clone)]
pub(crate) struct MailSettings {
    /// The sender.
    pub(crate) from: Mailbox,
    /// The server's name.
    pub(crate) host: String,
    /// Its port.
    pub(crate) port: u16,
    /// How the connection is protected.
    pub(crate) security: Security,
    /// The user and the password, when the server asks for them.
    pub(crate) credentials: Option<(String, String)>,
    /// Where answers go when a message has no reply address of its own; the sender when
    /// absent (docs/specs/circulation/notices.md, item 18a).
    pub(crate) reply_to: Option<Mailbox>,
    /// Where the servers on the way return what they could not deliver; the sender when
    /// absent (item 18b).
    pub(crate) return_path: Option<Address>,
    /// Who is told of the overdue notices that wait on paper; the branch when absent (item
    /// 33e).
    pub(crate) overdue_report_to: Option<Mailbox>,
    /// The library's own mailbox, which gets a hidden copy of each notice sent; none when
    /// absent (item 18d).
    pub(crate) notice_copy_to: Option<Address>,
    /// Who is told of the Items that passed from an expired hold to the next one; the branch
    /// that has them when absent (holds.md, item 18b.6).
    pub(crate) passed_on_report_to: Option<Mailbox>,
    /// Who is told of the mistakes reported in the records; nobody when absent
    /// (docs/specs/opac/record-reports.md, item 25).
    pub(crate) mistakes_to: Option<Mailboxes>,
    /// Who is told of the problems reported in the pages (page-problems.md, item 14).
    pub(crate) problems_to: Option<Mailboxes>,
}

impl std::fmt::Debug for MailSettings {
    // The password never goes to a log or an error message.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailSettings")
            .field("from", &self.from)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("user", &self.credentials.as_ref().map(|(user, _)| user))
            .field("reply_to", &self.reply_to)
            .field("return_path", &self.return_path)
            .field("overdue_report_to", &self.overdue_report_to)
            .field("notice_copy_to", &self.notice_copy_to)
            .field("passed_on_report_to", &self.passed_on_report_to)
            .field("mistakes_to", &self.mistakes_to)
            .field("problems_to", &self.problems_to)
            .finish_non_exhaustive()
    }
}

impl MailSettings {
    pub(crate) fn transport(&self) -> Result<SmtpTransport, SmtpError> {
        self.transport_within(None)
    }

    /// The connection, with how long the server may take in each step; without it, the minute
    /// of the library that speaks to it.
    fn transport_within(&self, patience: Option<Duration>) -> Result<SmtpTransport, SmtpError> {
        let builder = match self.security {
            Security::Tls => SmtpTransport::relay(&self.host)?,
            Security::StartTls => SmtpTransport::starttls_relay(&self.host)?,
            Security::None => SmtpTransport::builder_dangerous(&self.host),
        };
        let builder = builder.port(self.port);
        let builder = match patience {
            Some(patience) => builder.timeout(Some(patience)),
            None => builder,
        };
        Ok(match &self.credentials {
            Some((user, password)) => {
                builder.credentials(Credentials::new(user.clone(), password.clone()))
            }
            None => builder,
        }
        .build())
    }

    /// Sends `message`; the address it is returned to, when set, goes to the server only,
    /// not into the message.
    ///
    /// Koha: `Koha::Email::send_or_die`
    pub(crate) fn send(
        &self,
        transport: &SmtpTransport,
        message: &Message,
    ) -> Result<(), SmtpError> {
        let envelope = self.return_path.clone().and_then(|path| {
            // Only a message to nobody has no envelope, and a message is built with `To`.
            Envelope::new(Some(path), message.envelope().to().to_vec()).ok()
        });
        match envelope {
            Some(envelope) => transport.send_raw(&envelope, &message.formatted()),
            None => transport.send(message),
        }
        .map(|_| ())
    }
}

/// A message from `from` with its `Message-ID`: `id`, or one of its own. The receiving
/// servers may refuse a message without it, and not every mail server adds one (RFC 5322,
/// section 3.6.4). Every message of Elzevir starts here.
pub(crate) fn new_message(from: &Mailbox, id: Option<String>) -> MessageBuilder {
    let id = id.or_else(|| {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).ok()?;
        Some(message_id(u128::from_be_bytes(bytes), from))
    });
    // Without a source of random numbers, the library that writes the message makes one.
    Message::builder().from(from.clone()).message_id(id)
}

/// `number` as a `Message-ID` of the domain of `from`, which says nothing of the computer.
fn message_id(number: u128, from: &Mailbox) -> String {
    format!("<{number:032x}@{}>", from.email.domain())
}

/// The `Message-ID` of `notice`, which the staff sent again `times`. A notice that goes twice
/// because the connection fell has the same, so that the patron's mailbox may show it once;
/// one that a person sends again is another message. Nobody reads the patron in it.
fn notice_message_id(settings: &MailSettings, notice: &PendingNotice, times: u64) -> String {
    let mut seen = Sha256::new();
    seen.update(notice.id.0.to_be_bytes());
    seen.update(times.to_be_bytes());
    for text in [notice.to.as_deref().unwrap_or_default(), &notice.library] {
        seen.update(text.as_bytes());
        seen.update([0]);
    }
    let first =
        (seen.finalize().iter().take(16)).fold(0, |number, byte| (number << 8) | u128::from(*byte));
    message_id(first, &settings.from)
}

/// Why a message did not go: in words for the screen that asked, which may repeat the
/// address, and the family of the cause for the log.
pub(crate) struct Unsent {
    reason: String,
    cause: &'static str,
}

impl From<String> for Unsent {
    /// The message could not be written.
    fn from(reason: String) -> Self {
        Self {
            reason,
            cause: "not_written",
        }
    }
}

impl From<SmtpError> for Unsent {
    fn from(error: SmtpError) -> Self {
        Self {
            reason: error.to_string(),
            cause: match answered(&error) {
                Delivery::KeyRefused => "key_refused",
                Delivery::NoAnswer => "no_connection",
                Delivery::Stop | Delivery::Waits => "unavailable",
                Delivery::Done(_) | Delivery::Postponed(_) => "refused",
            },
        }
    }
}

impl Unsent {
    /// Leaves the cause in the log as `failed`, and gives back the reason.
    pub(crate) fn logged(self, instance: &str, failed: Event) -> MailNowError {
        logging::mail_failed(instance, failed, self.cause);
        MailNowError(self.reason)
    }
}

/// The mail server for a message that cannot wait for the queue: the link of a password
/// recovery (docs/specs/opac/patron-account.md, item 31).
#[derive(Clone)]
pub(crate) struct MailAtOnce {
    pub(crate) settings: MailSettings,
    /// The instance named in the log.
    pub(crate) instance: String,
    /// What the log says when a message does not go.
    pub(crate) failed: Event,
}

impl MailNow for MailAtOnce {
    fn send_now(&self, to: &str, subject: &str, body: &str) -> Result<(), MailNowError> {
        let sent = (|| {
            let to = to.parse::<Mailbox>().map_err(|e| e.to_string())?;
            let mut builder = new_message(&self.settings.from, None)
                .to(to)
                .subject(subject)
                .header(ContentType::TEXT_PLAIN);
            if let Some(reply_to) = &self.settings.reply_to {
                builder = builder.reply_to(reply_to.clone());
            }
            let message = builder.body(body.to_owned()).map_err(|e| e.to_string())?;
            let transport = self.settings.transport_within(Some(PATIENCE))?;
            self.settings.send(&transport, &message)?;
            Ok(())
        })();
        sent.map_err(|unsent: Unsent| unsent.logged(&self.instance, self.failed))
    }
}

/// Password recovery's mail server and the OPAC address its links point to.
pub(crate) struct RecoveryMail {
    /// The OPAC's public address, without a trailing `/`.
    pub(crate) address: String,
    /// The mail server.
    pub(crate) mail: MailAtOnce,
}

impl RecoveryMail {
    /// Password recovery when the library turned it on; it needs the mail server, and the
    /// configuration refuses one without the other (docs/specs/opac/patron-account.md,
    /// item 28).
    pub(crate) fn of(loaded: &crate::config::Loaded, instance: &str) -> Option<Self> {
        let address = loaded.password_reset.clone()?;
        let settings = loaded.mail.clone()?;
        Some(Self {
            address,
            mail: MailAtOnce {
                settings,
                instance: instance.to_owned(),
                failed: Event::RecoveryMailFailed,
            },
        })
    }
}

/// The mail server for what goes at once to a vendor's contacts: claims of serial issues
/// (docs/specs/serials/late-issues.md, item 18) or baskets' orders
/// (docs/specs/acquisitions/orders.md, item 8), each from its own sender, with its own
/// reply address.
pub(crate) struct VendorMailer {
    /// The mail server, with the library's own addresses.
    pub(crate) settings: MailSettings,
    /// The instance named in the log.
    pub(crate) instance: String,
    /// What the log says when a message does not go.
    pub(crate) failed: Event,
    /// Where the library's choices are, with those of the addresses of this mail.
    pub(crate) library: Option<(Arc<ElzevirStore>, OwnAddresses)>,
}

/// Which of the library's choices are the sender and the reply address of a mail.
pub(crate) type OwnAddresses = fn(&TechnicalPolicy) -> [&str; 2];

impl VendorMailer {
    /// The claims' mail server when the library has one: `[notices.email]`. The addresses the
    /// library chose come with [`Self::of_the_library`].
    pub(crate) fn claims(loaded: &crate::config::Loaded, instance: &str) -> Option<Self> {
        Self::of(loaded, instance, Event::ClaimMailFailed)
    }

    /// The orders' mail server when the library has one: `[notices.email]`. The addresses the
    /// library chose come with [`Self::of_the_library`].
    pub(crate) fn orders(loaded: &crate::config::Loaded, instance: &str) -> Option<Self> {
        Self::of(loaded, instance, Event::OrderMailFailed)
    }

    /// The mail server of what is asked of partner libraries, from the sender of the
    /// notices (docs/specs/circulation/interlibrary-loan.md, item 70).
    pub(crate) fn asks(loaded: &crate::config::Loaded, instance: &str) -> Option<Self> {
        Self::of(loaded, instance, Event::PartnerMailFailed)
    }

    fn of(loaded: &crate::config::Loaded, instance: &str, failed: Event) -> Option<Self> {
        let settings = loaded.mail.clone()?;
        Some(Self {
            settings,
            instance: instance.to_owned(),
            failed,
            library: None,
        })
    }

    /// The same mail, from and answered at the addresses the library chooses, read at each
    /// message (docs/specs/operations/policy-choices.md, item 129).
    pub(crate) fn of_the_library(self, store: Arc<ElzevirStore>, addresses: OwnAddresses) -> Self {
        Self {
            library: Some((store, addresses)),
            ..self
        }
    }

    /// The sender and the reply address the library chose for this mail, each `None` for its
    /// own, or why they cannot be read.
    fn chosen(&self) -> Result<(Option<Mailbox>, Option<Mailbox>), String> {
        use elzevir_app::circulation_settings::CirculationSettingsStore as _;
        let Some((library, addresses)) = &self.library else {
            return Ok((None, None));
        };
        let policies = library.policies_in_force().map_err(|e| e.to_string())?;
        let address = |text: &str| {
            Some(text)
                .filter(|text| !text.is_empty())
                .map(|text| {
                    text.parse()
                        .map_err(|_| format!("no e-mail address: {text}"))
                })
                .transpose()
        };
        let [from, reply_to] = addresses(&policies.technical);
        Ok((address(from)?, address(reply_to)?))
    }

    /// Sends the message to `to`, `copies` in copy, or why it did not go.
    fn send(
        &self,
        to: &Recipient,
        copies: &[Recipient],
        subject: &str,
        body: &str,
    ) -> Result<(), MailNowError> {
        self.send_answered((to, copies), None, subject, body)
    }

    /// The same, with its answers at `answers_to` instead of at the address of this mail.
    fn send_answered(
        &self,
        (to, copies): (&Recipient, &[Recipient]),
        answers_to: Option<&Mailbox>,
        subject: &str,
        body: &str,
    ) -> Result<(), MailNowError> {
        let sent = (|| {
            let (from, reply_to) = self.chosen()?;
            let from = from.as_ref().unwrap_or(&self.settings.from);
            let message = vendor_message(
                new_message(from, None),
                answers_to
                    .or(reply_to.as_ref())
                    .or(self.settings.reply_to.as_ref()),
                (to, copies),
                subject,
                body,
            )?;
            let transport = self.settings.transport()?;
            self.settings.send(&transport, &message)?;
            Ok(())
        })();
        sent.map_err(|unsent: Unsent| unsent.logged(&self.instance, self.failed))
    }
}

/// The e-mail of a claim or an order: to the first contact, the others in copy, each with
/// their name when they have one.
///
/// Koha: `C4::Letters::SendAlerts` (`claimissues`, `orderacquisition`)
fn vendor_message(
    builder: MessageBuilder,
    reply_to: Option<&Mailbox>,
    (to, copies): (&Recipient, &[Recipient]),
    subject: &str,
    body: &str,
) -> Result<Message, String> {
    let mailbox = |recipient: &Recipient| {
        let address = recipient
            .email
            .parse()
            .map_err(|e: lettre::address::AddressError| e.to_string())?;
        let name = recipient.name.trim();
        Ok::<_, String>(Mailbox::new(
            (!name.is_empty()).then(|| name.to_owned()),
            address,
        ))
    };
    let mut builder = builder
        .to(mailbox(to)?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN);
    for copy in copies {
        builder = builder.cc(mailbox(copy)?);
    }
    if let Some(reply_to) = reply_to {
        builder = builder.reply_to(reply_to.clone());
    }
    builder.body(body.to_owned()).map_err(|e| e.to_string())
}

impl ClaimMail for VendorMailer {
    fn send_claim(&self, claim: &ClaimMessage) -> Result<(), MailNowError> {
        self.send(&claim.to, &claim.copies, &claim.subject, &claim.body)
    }
}

impl OrderMail for VendorMailer {
    fn send_order(&self, order: &OrderMessage) -> Result<(), MailNowError> {
        self.send(&order.to, &order.copies, &order.subject, &order.body)
    }
}

impl AskMail for VendorMailer {
    fn send_ask(&self, message: &AskMessage) -> Result<(), MailNowError> {
        // One that does not read as an address leaves the answers to the reply address of
        // the notices, as for a notice (docs/specs/circulation/notices.md, item 18a).
        let answers_to = (message.reply_to.as_deref()).and_then(|address| address.parse().ok());
        self.send_answered(
            (&message.to, &[]),
            answers_to.as_ref(),
            &message.text.subject,
            &message.text.body,
        )
    }
}

/// Sends one notice. One that was refused before, `again`, goes without the guarantors when
/// they are what the server refuses for now: the patron's own does not wait for them.
fn deliver(
    transport: &SmtpTransport,
    settings: &MailSettings,
    id: &str,
    text: (String, String),
    notice: &PendingNotice,
    again: bool,
) -> Delivery {
    let Some(addresses) = addresses(notice) else {
        return failed(NoticeFailure::BadAddress);
    };
    let copies: Vec<Mailboxes> = (notice.copies.iter())
        .filter_map(|to| to.parse().ok())
        .collect();
    // Of guarantors, and not of addresses: the library may send to both of a patron's.
    let guarantors = u32::try_from(copies.len()).unwrap_or(u32::MAX);
    let copies: Vec<Mailbox> = copies.into_iter().flatten().collect();
    if !copies.is_empty() {
        match deliver_copied(
            transport,
            settings,
            Some(id.to_owned()),
            text.clone(),
            addresses.clone(),
            &copies,
        ) {
            Delivery::Done(NoticeOutcome::Sent) => {
                return Delivery::Done(NoticeOutcome::SentWithCopies(guarantors));
            }
            // A refusal may be of a guarantor's address, and says nothing of the patron's.
            Delivery::Done(_) => {}
            Delivery::Postponed(_) if again => {}
            waits => return waits,
        }
    }
    let id = Some(id.to_owned());
    deliver_copied(transport, settings, id, text, addresses, &[])
}

/// Whom the notice goes to and where its answers go; `None` without an address that reads as
/// one. There are two when the library sends to both of the patron's (patrons.md, item 76),
/// in one message.
fn addresses(notice: &PendingNotice) -> Option<(Mailboxes, Option<Mailbox>)> {
    let to = notice.to.as_deref()?.parse().ok()?;
    let reply_to = notice
        .reply_to
        .as_deref()
        .and_then(|address| address.parse().ok());
    Some((to, reply_to))
}

/// Sends one text to `to`; answers go to `reply_to`, or to the library's reply address.
fn deliver_to(
    transport: &SmtpTransport,
    settings: &MailSettings,
    text: (String, String),
    addresses: (Mailboxes, Option<Mailbox>),
) -> Delivery {
    deliver_copied(transport, settings, None, text, addresses, &[])
}

/// The same, with `copies` in copy: the server takes it for all of them or for none.
///
/// Koha: `C4::Letters::_send_message_by_email` (`RedirectGuaranteeEmail`).
fn deliver_copied(
    transport: &SmtpTransport,
    settings: &MailSettings,
    id: Option<String>,
    text: (String, String),
    addresses: (Mailboxes, Option<Mailbox>),
    copies: &[Mailbox],
) -> Delivery {
    let Some(message) = compose(settings, id, text, addresses, copies) else {
        return failed(NoticeFailure::NotWritten);
    };
    match settings.send(transport, &message) {
        Ok(()) => Delivery::Done(NoticeOutcome::Sent),
        Err(error) => answered(&error),
    }
}

/// What the answer `error` of the mail server means.
fn answered(error: &SmtpError) -> Delivery {
    let said = std::error::Error::source(error).map(ToString::to_string);
    let code = error.status().map(u16::from);
    if error.is_permanent() {
        refused(code, said.as_deref())
    } else {
        refused_for_now(code, said.as_deref())
    }
}

/// What a refusal for good means. A server also refuses for good what is the library's own: a
/// password that changed, or the messages a day may have. Then no notice goes out, and none
/// fails: they wait for the next run (docs/specs/circulation/notices.md, item 17b.1).
fn refused(code: Option<u16>, said: Option<&str>) -> Delivery {
    let Some(code) = code else {
        return failed(NoticeFailure::Refused { code });
    };
    match (code, said.and_then(|said| enhanced('5', said))) {
        // The account or its password (RFC 4954, sections 4 and 6).
        (530 | 534 | 535 | 538, _) | (_, Some((7, 8 | 9 | 11))) => Delivery::KeyRefused,
        // The day's limit, and `x.1.7` and `x.1.8`, the sender's own address.
        (_, Some((1, 7 | 8) | (4, 5) | (7, 0))) => Delivery::Stop,
        // Nobody receives at the address: `5.1.x` and `5.2.1`, and `5.4.1` from the servers
        // that hide it so. Without the longer code, the short one says it.
        (_, Some((1, _) | (2 | 4, 1)) | None) => {
            failed(NoticeFailure::Refused { code: Some(code) })
        }
        (code, Some(_)) => failed(NoticeFailure::NotAccepted { code }),
    }
}

/// What a refusal for now, or no answer at all, means. A full mailbox, a server that asks a
/// new sender to come back later or an address nobody can check yet is of one notice, and the
/// others go on. Without a code nobody answered, and the rest is the server's or the
/// account's: every notice waits (docs/specs/circulation/notices.md, item 21b).
fn refused_for_now(code: Option<u16>, said: Option<&str>) -> Delivery {
    match (code, said.and_then(|said| enhanced('4', said))) {
        (None, _) => Delivery::NoAnswer,
        // The sign-in (RFC 4954, sections 4 and 6), which the server could not check now.
        (Some(421 | 432 | 454), _)
        // The mail system itself (`x.3.x`), the messages it takes in a while, and who sends.
        | (_, Some((3, _) | (4, 5) | (7, 0 | 8 | 28))) => Delivery::Stop,
        (code, _) => Delivery::Postponed(code),
    }
}

/// The subject and the detail of the enhanced status code of `class` a refusal starts with,
/// such as `5.4.5` (RFC 3463, section 2).
fn enhanced(class: char, said: &str) -> Option<(u16, u16)> {
    let mut parts = said.split_whitespace().next()?.split('.');
    let given = parts.next()?;
    let subject = parts.next()?.parse().ok()?;
    let detail = parts.next()?.parse().ok()?;
    (given.chars().eq([class]) && parts.next().is_none()).then_some((subject, detail))
}

/// The message of one text, with `id` or one of its own; `None` when it cannot be written.
fn compose(
    settings: &MailSettings,
    id: Option<String>,
    (subject, body): (String, String),
    (to, reply_to): (Mailboxes, Option<Mailbox>),
    copies: &[Mailbox],
) -> Option<Message> {
    let mut builder = new_message(&settings.from, id)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN);
    for to in to {
        builder = builder.to(to);
    }
    for copy in copies {
        builder = builder.cc(copy.clone());
    }
    if let Some(reply_to) = reply_to.or_else(|| settings.reply_to.clone()) {
        builder = builder.reply_to(reply_to);
    }
    builder.body(body).ok()
}

/// Sends the hidden copy of a notice that was sent, to the library's mailbox alone, as it
/// went to `to`; whether it went. It goes on its own, after the notice, so that a wrong
/// address of the library never stops a notice nor counts as the patron's (item 18d).
///
/// Koha: `C4::Letters::_send_message_by_email` (`NoticeBcc`)
fn send_copy(
    transport: &SmtpTransport,
    settings: &MailSettings,
    id: String,
    text: (String, String),
    addresses: (Mailboxes, Option<Mailbox>),
    copy_to: &Address,
) -> bool {
    let Some(message) = compose(settings, Some(id), text, addresses, &[]) else {
        return false;
    };
    let from = settings
        .return_path
        .clone()
        .unwrap_or_else(|| settings.from.email.clone());
    Envelope::new(Some(from), vec![copy_to.clone()])
        .is_ok_and(|envelope| transport.send_raw(&envelope, &message.formatted()).is_ok())
}

/// Tells each branch, once a day, how many of its overdue notices of `today` wait on paper
/// because their patrons have no e-mail address (notices.md, items 33d to 33f), and how many
/// Items of its hold shelf passed to the next hold (holds.md, item 18b.6). How many messages
/// were sent and how many failed, or `None` when the storage or the server could not be
/// reached.
///
/// Koha: `misc/cronjobs/overdue_notices.pl` (`EmailOverduesNoEmail`,
/// `AddressForFailedOverdueNotices`) and `C4::Reserves::_koha_notify_hold_changed`
/// (`ExpireReservesAutoFillEmail`).
fn send_reports(
    store: &ElzevirStore,
    settings: &MailSettings,
    t: &I18n,
    day: jiff::civil::Date,
) -> Option<(u64, u64)> {
    let mut reports = Vec::new();
    for report in store.overdue_reports(day).ok()? {
        let branch = report.branch;
        reports.push(BranchReport {
            text: overdue_report_text(t, &report),
            to: settings.overdue_report_to.clone(),
            branch: report.email,
            told: WriteCommand::Circulation(CirculationCommand::MarkOverdueReport { branch, day }),
        });
    }
    for report in store.passed_on_reports().ok()? {
        let branch = report.branch;
        reports.push(BranchReport {
            text: passed_on_report_text(t, &report),
            to: settings.passed_on_report_to.clone(),
            branch: report.email,
            told: WriteCommand::Circulation(CirculationCommand::MarkPassedOnReport { branch, day }),
        });
    }
    for new in store.suggestions_to_tell().ok()? {
        let chosen = new.to.as_deref().and_then(|text| text.parse().ok());
        let library = settings.reply_to.clone();
        reports.push(BranchReport {
            text: new_suggestion_text(t, &new),
            to: chosen.or(library).or_else(|| Some(settings.from.clone())),
            branch: None,
            told: WriteCommand::PurchaseSuggestions(SuggestionCommand::Told(new.id)),
        });
    }
    for new in store.registrations_to_tell().ok()? {
        let chosen = new.to.as_deref().and_then(|text| text.parse().ok());
        let library = settings.reply_to.clone();
        let (branch, people) = (new.branch, new.people);
        reports.push(BranchReport {
            text: registrations_text(t, &new),
            to: chosen.or(library).or_else(|| Some(settings.from.clone())),
            branch: None,
            told: WriteCommand::Patrons(PatronCommand::RegistrationsTold { branch, people }),
        });
    }
    let (mut sent, mut failed) = (0, 0);
    for report in reports {
        match tell_branch(store, settings, report)? {
            Told::Sent => sent += 1,
            Told::Failed => failed += 1,
            Told::NoAddress | Told::Waits => {}
        }
    }
    Some((sent, failed))
}

/// The message that tells the library of a new suggestion: what was asked for, and never by
/// whom (docs/specs/acquisitions/suggestions.md, item 24b).
///
/// Koha: the letter `NEW_SUGGESTION`, which names the patron.
fn new_suggestion_text(t: &I18n, new: &SuggestionToTell) -> (String, String) {
    let fields = &new.fields;
    let year = fields.year.map(|year| year.to_string());
    let lines: Vec<String> = [
        ("suggestion-field-title", Some(fields.title.as_str())),
        ("suggestion-field-author", fields.author.as_deref()),
        ("suggestion-field-publisher", fields.publisher.as_deref()),
        ("suggestion-field-year", year.as_deref()),
        ("suggestion-field-isbn", fields.isbn.as_deref()),
        ("suggestion-field-branch", new.library.as_deref()),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some(format!("{}: {}", t.get(key), value?)))
    .collect();
    (
        t.get_with("notice-new-suggestion-subject", "title", &fields.title),
        t.get_with(
            "notice-new-suggestion-body",
            "suggestion",
            &lines.join("\n"),
        ),
    )
}

/// The message that tells the library that people registered themselves: how many and where,
/// and never who (docs/specs/opac/patron-account.md, item 40e).
///
/// Koha: the letter `OPAC_REG`, one for each person, with their data.
fn registrations_text(t: &I18n, new: &RegistrationsToTell) -> (String, String) {
    let numbers = [("count", u64::from(new.people))];
    let library = t.get_with("notice-registrations-library", "library", &new.library);
    (
        t.get_numbers("notice-registrations-subject", &numbers),
        format!(
            "{}\n{library}\n\n{}",
            t.get_numbers("notice-registrations-body", &numbers),
            t.get("notice-registrations-where")
        ),
    )
}

/// What one branch is to be told.
struct BranchReport {
    /// The subject and the text.
    text: (String, String),
    /// The address the library set for this kind of report.
    to: Option<Mailbox>,
    /// The branch's own address.
    branch: Option<String>,
    /// What records that the branch was told.
    told: WriteCommand,
}

/// What became of a report.
enum Told {
    /// It went out.
    Sent,
    /// The server refused it.
    Failed,
    /// The branch has nowhere to be told.
    NoAddress,
    /// Its mailbox refused it for now: it is told at the next run.
    Waits,
}

/// Sends `report` to the address the library set, else to the branch's, else to the
/// library's reply address, and records that the branch was told. `None` when the storage
/// or the server could not be reached.
fn tell_branch(
    store: &ElzevirStore,
    settings: &MailSettings,
    report: BranchReport,
) -> Option<Told> {
    let branch = report.branch.as_deref().and_then(|text| text.parse().ok());
    let Some(to) = report.to.or(branch).or_else(|| settings.reply_to.clone()) else {
        return Some(Told::NoAddress);
    };
    let transport = settings.transport().ok()?;
    let outcome = match deliver_to(&transport, settings, report.text, (to.into(), None)) {
        Delivery::Done(outcome) => outcome,
        // One mailbox does not keep the other branches from being told.
        Delivery::Postponed(_) => return Some(Told::Waits),
        Delivery::Waits | Delivery::NoAnswer | Delivery::Stop | Delivery::KeyRefused => {
            return None;
        }
    };
    let told = if outcome == NoticeOutcome::Sent {
        Told::Sent
    } else {
        Told::Failed
    };
    let marked = store.submit(report.told).map(elzevir_store::Pending::wait);
    matches!(marked, Ok(Ok(_))).then_some(told)
}

/// Tells the cataloger of the mistakes reported since the last message, in one message with
/// the titles and without what people wrote (record-reports.md, items 25 and 26). How many
/// messages were sent and how many failed, or `None` when the storage or the server could
/// not be reached.
///
/// Koha: `Koha::Ticket::store` (`CatalogerEmails`), one message for each concern.
fn send_mistakes(store: &ElzevirStore, settings: &MailSettings, t: &I18n) -> Option<(u64, u64)> {
    let Some(to) = settings.mistakes_to.clone() else {
        return Some((0, 0));
    };
    let Some(untold) = store.untold_reports().ok()? else {
        return Some((0, 0));
    };
    let told = WriteCommand::RecordReports(RecordReportCommand::Told(untold.last));
    tell(store, settings, mistakes_text(t, &untold), to, told)
}

/// Tells whoever keeps the portal of the problems reported in the pages since the last
/// message (page-problems.md, items 14 and 15), as [`send_mistakes`] does.
///
/// Koha: `opac-reportproblem.pl` (`KohaAdminEmailAddress`), one message for each problem.
fn send_problems(store: &ElzevirStore, settings: &MailSettings, t: &I18n) -> Option<(u64, u64)> {
    let Some(to) = settings.problems_to.clone() else {
        return Some((0, 0));
    };
    let Some(untold) = store.untold_problems().ok()? else {
        return Some((0, 0));
    };
    let told = WriteCommand::PageProblems(PageProblemCommand::Told(untold.last));
    tell(store, settings, problems_text(t, untold.count), to, told)
}

/// Sends `text` to `to` and records with `told` that it went.
fn tell(
    store: &ElzevirStore,
    settings: &MailSettings,
    text: (String, String),
    to: Mailboxes,
    told: WriteCommand,
) -> Option<(u64, u64)> {
    let transport = settings.transport().ok()?;
    let done = match deliver_to(&transport, settings, text, (to, None)) {
        Delivery::Done(NoticeOutcome::Sent) => (1, 0),
        Delivery::Done(_) => (0, 1),
        Delivery::Postponed(_) => return Some((0, 0)),
        Delivery::Waits | Delivery::NoAnswer | Delivery::Stop | Delivery::KeyRefused => {
            return None;
        }
    };
    // Refused for good, it is not tried again: the list still has everything.
    let marked = store.submit(told).map(elzevir_store::Pending::wait);
    matches!(marked, Ok(Ok(_))).then_some(done)
}

/// Sends the notices that wait, from `turn` on for those refused before, and records each
/// outcome; what was done and how many copies for the library did not go (item 18d), or
/// `None` when the queue could not be reached.
fn send_pending(
    store: &ElzevirStore,
    (settings, keys): (&MailSettings, &RefusedKeys),
    languages: &NoticeLanguages,
    time_zone: &TimeZone,
    turn: &mut NoticeId,
) -> Option<(Done, u64)> {
    let transport = settings.transport().ok()?;
    let mut to_copy = Vec::new();
    let done = notice_queue::run((store, Channel::Email, time_zone), turn, |notice, again| {
        let texts = languages.choose(notice);
        let text = notice_text(texts, notice, time_zone);
        // Unread, it only makes a copy of a notice look like the first one.
        let times = store.times_sent_again(notice.id).unwrap_or(0);
        let id = notice_message_id(settings, notice, times);
        let delivery = deliver(&transport, settings, &id, text.clone(), notice, again);
        keys.set(Channel::Email, delivery == Delivery::KeyRefused);
        if let Delivery::Done(outcome) = delivery
            && outcome.copies().is_some()
            && let Some(copy_to) = &settings.notice_copy_to
            && let Some(addresses) = addresses(notice)
        {
            to_copy.push((id, text, addresses, copy_to));
        }
        delivery
    });
    // After the marks: a notice sent is never sent again for the sake of its copy.
    let mut uncopied = 0;
    for (id, text, addresses, copy_to) in to_copy {
        if !send_copy(&transport, settings, id, text, addresses, copy_to) {
            uncopied += 1;
        }
    }
    Some((done?, uncopied))
}

/// Sends what else goes by e-mail: the reports to the branches, the mistakes and the problems
/// reported. How many went and how many failed, or `None` when the storage or the server
/// could not be reached.
fn send_others(
    store: &ElzevirStore,
    settings: &MailSettings,
    t: &I18n,
    time_zone: &TimeZone,
) -> Option<(u64, u64)> {
    let today = jiff::Timestamp::now().to_zoned(time_zone.clone()).date();
    let reports = send_reports(store, settings, t, today)?;
    let mistakes = send_mistakes(store, settings, t)?;
    let problems = send_problems(store, settings, t)?;
    Some((
        reports.0 + mistakes.0 + problems.0,
        reports.1 + mistakes.1 + problems.1,
    ))
}

/// Sends the pending e-mail notices now and then every 15 minutes, until `shutdown` turns
/// true.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    (settings, t, time_zone): (MailSettings, Arc<NoticeLanguages>, TimeZone),
    (instance, keys, clock): (String, Arc<RefusedKeys>, Arc<Clock>),
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut turn = NoticeId(0);
    loop {
        let (store_now, settings_now, t_now, zone_now, keys_now, clock_now) = (
            Arc::clone(&store),
            settings.clone(),
            Arc::clone(&t),
            time_zone.clone(),
            Arc::clone(&keys),
            Arc::clone(&clock),
        );
        let done = tokio::task::spawn_blocking(move || {
            let mut turn = turn;
            let how = (&settings_now, &*keys_now);
            // They wait for whoever confirms the date (docs/specs/operations/clock.md, item 4).
            let (notices, uncopied) = if clock_now.is_held() {
                Default::default()
            } else {
                send_pending(&store_now, how, &t_now, &zone_now, &mut turn)?
            };
            // A server that takes no notice takes no report: they wait for the next run too.
            let others = if notices.stopped.is_some() {
                None
            } else {
                send_others(&store_now, &settings_now, t_now.own(), &zone_now)
            };
            Some((notices, others, uncopied, turn))
        })
        .await;
        let (mut sent, mut failed) = (0, 0);
        let mut stopped = Some(Stopped::Unreachable);
        if let Ok(Some((notices, others, copies, next))) = done {
            turn = next;
            let others_done = others.unwrap_or_default();
            sent = notices.sent + others_done.0;
            failed = notices.failed + others_done.1;
            stopped = (notices.stopped).or(others.is_none().then_some(Stopped::Unavailable));
            if copies > 0 {
                logging::emit(&instance, Event::NoticeCopiesFailed { copies });
            }
        }
        // A quiet run leaves no line in the log.
        if (sent, failed) != (0, 0) {
            logging::emit(
                &instance,
                Event::NoticesSent {
                    by: "email",
                    sent,
                    failed,
                },
            );
        }
        if let Some(stopped) = stopped {
            let (by, cause) = ("email", stopped.cause());
            logging::emit(&instance, Event::NoticesSendFailed { by, cause });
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
pub(crate) mod tests {
    use super::*;
    use elzevir_app::notices::OverdueReport;
    use elzevir_app::notices::{NoticeAbout, NoticeItem};
    use elzevir_domain::notice::NoticeLevel;
    use elzevir_domain::notice_text::NoticeText;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const ID: &str = "<1@example.org>";

    fn notice() -> PendingNotice {
        PendingNotice {
            id: NoticeId(1),
            to: Some("ana@example.org".to_owned()),
            address: None,
            name: "Ana Silva".to_owned(),
            library: "Central".to_owned(),
            contact: elzevir_app::registries::BranchContact::default(),
            reply_to: Some("central@example.org".to_owned()),
            about: NoticeAbout::Overdue(NoticeLevel::Second),
            items: vec![NoticeItem {
                title: "Dom Casmurro".to_owned(),
                barcode: "0001".to_owned(),
                due: Some(
                    "2026-11-16T23:59:00-03:00[America/Sao_Paulo]"
                        .parse()
                        .unwrap(),
                ),
                renewal: None,
                desk: None,
            }],
            copies: Vec::new(),
            left_out: 0,
            chat: None,
            text: None,
            language: None,
            translation: None,
        }
    }

    #[test]
    fn the_librarys_own_text_takes_the_place_of_the_built_in_one() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut written = notice();
        written.text = Some(NoticeText {
            subject: "{library}: atraso".to_owned(),
            body: "Olá, {name}!\n{items}\n{date}".to_owned(),
        });
        let (subject, body) = notice_text(&I18n::english().unwrap(), &written, &zone);
        assert_eq!(subject, "Central: atraso");
        assert_eq!(
            body,
            "Olá, Ana Silva!\n- Dom Casmurro (0001), due 2026-11-16\n"
        );
    }

    #[test]
    fn the_notice_lists_its_items_in_the_servers_language() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let (subject, body) = notice_text(&I18n::english().unwrap(), &notice(), &zone);
        assert_eq!(subject, "Second notice: overdue items at Central");
        assert!(body.starts_with("Dear Ana Silva,\n\n"), "{body}");
        assert!(
            body.contains("\n- Dom Casmurro (0001), due 2026-11-16\n"),
            "{body}"
        );
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &notice(), &zone);
        assert_eq!(subject, "Segundo aviso: exemplares em atraso na Central");
        assert!(
            body.contains("- Dom Casmurro (0001), venceu em 16/11/2026"),
            "{body}"
        );
    }

    #[test]
    fn the_hold_notice_says_where_and_until_when() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut waiting = notice();
        waiting.about = NoticeAbout::HoldWaiting(jiff::civil::date(2026, 11, 27));
        waiting.items[0].due = None;
        let (subject, body) = notice_text(&I18n::english().unwrap(), &waiting, &zone);
        assert_eq!(subject, "Your hold is waiting at Central");
        assert!(
            body.contains("- Dom Casmurro (0001)\n") && body.contains("until 2026-11-27"),
            "{body}"
        );
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &waiting, &zone);
        assert_eq!(subject, "Sua reserva aguarda retirada na Central");
        assert!(body.contains("até 27/11/2026"), "{body}");
    }

    #[test]
    fn the_notices_before_and_on_the_due_date_say_the_items_are_due() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut soon = notice();
        soon.about = NoticeAbout::Advance;
        let (subject, body) = notice_text(&I18n::english().unwrap(), &soon, &zone);
        assert_eq!(subject, "Items due soon at Central");
        assert!(
            body.contains("are due soon:\n\n- Dom Casmurro (0001), due 2026-11-16\n"),
            "{body}"
        );
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &soon, &zone);
        assert_eq!(subject, "Empréstimos a vencer na Central");
        assert!(
            body.contains("- Dom Casmurro (0001), vence em 16/11/2026"),
            "{body}"
        );
        soon.about = NoticeAbout::Due;
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &soon, &zone);
        assert_eq!(subject, "Empréstimos que vencem hoje na Central");
        assert!(body.contains("vencem hoje:"), "{body}");
    }

    #[test]
    fn the_renewal_notice_gives_each_result() {
        use elzevir_domain::auto_renewal::{AutoRenewal, AutoRenewalRefusal};
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut renewal = notice();
        renewal.about = NoticeAbout::AutoRenewal;
        renewal.items[0].renewal = Some(AutoRenewal::Renewed { last: false });
        let mut held = renewal.items[0].clone();
        held.barcode = "0002".to_owned();
        held.renewal = Some(AutoRenewal::Refused(AutoRenewalRefusal::OnHold));
        renewal.items.push(held);
        let (subject, body) = notice_text(&I18n::english().unwrap(), &renewal, &zone);
        assert_eq!(subject, "Automatic renewal at Central");
        assert!(
            body.contains("- Dom Casmurro (0001), renewed until 2026-11-16\n")
                && body.contains(
                    "- Dom Casmurro (0002), due 2026-11-16, not renewed: another patron has a hold on it."
                ),
            "{body}"
        );
        renewal.items[0].renewal = Some(AutoRenewal::Renewed { last: true });
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &renewal, &zone);
        assert_eq!(subject, "Renovação automática na Central");
        assert!(
            body.contains("renovado até 16/11/2026. Esta foi a última renovação automática."),
            "{body}"
        );
    }

    /// notices.md, item 33b: what the limit of printed lines leaves out is said under the
    /// last Item, in the library's own text too.
    #[test]
    fn a_shortened_list_says_how_many_items_it_leaves_out() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut cut = notice();
        cut.left_out = 1;
        let (_, body) = notice_text(&I18n::english().unwrap(), &cut, &zone);
        assert!(
            body.contains("2026-11-16\n- and 1 more item that does not fit on this form."),
            "{body}"
        );
        cut.left_out = 12;
        cut.text = Some(NoticeText {
            subject: "Atraso".to_owned(),
            body: "Devolva:\n{items}\nObrigado.".to_owned(),
        });
        let (_, body) = notice_text(&I18n::portuguese().unwrap(), &cut, &zone);
        assert!(
            body.contains(
                "\n- e mais 12 exemplares que não cabem neste formulário. \
                 Peça a lista completa à biblioteca.\nObrigado."
            ),
            "{body}"
        );
    }

    #[test]
    fn the_desk_notices_list_the_items_checked_out_and_in() {
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let mut desk = notice();
        desk.about = NoticeAbout::Checkout;
        let (subject, body) = notice_text(&I18n::english().unwrap(), &desk, &zone);
        assert_eq!(subject, "Items checked out at Central");
        assert!(
            body.contains("at Central:\n\n- Dom Casmurro (0001), due 2026-11-16\n"),
            "{body}"
        );
        desk.about = NoticeAbout::Checkin;
        desk.items[0].due = None;
        let (subject, body) = notice_text(&I18n::portuguese().unwrap(), &desk, &zone);
        assert_eq!(subject, "Exemplares devolvidos na Central");
        assert!(
            body.contains("na Central:\n\n- Dom Casmurro (0001)\n"),
            "{body}"
        );
    }

    /// A mail server that answers one session, refusing the recipient when `refuse` is set,
    /// and hands back what it was given: who from, who to and the message.
    pub(crate) fn mail_server(refuse: bool) -> (u16, std::thread::JoinHandle<String>) {
        mail_server_of(refuse.then_some(""), 1)
    }

    /// The same over `sessions`, refusing the recipients that have `refused` in their address.
    fn mail_server_of(
        refused: Option<&'static str>,
        sessions: usize,
    ) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            (0..sessions).map(|_| session(&listener, refused)).collect()
        });
        (port, server)
    }

    /// One session of [`mail_server_of`], and what it was given.
    fn session(listener: &TcpListener, refused: Option<&str>) -> String {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut seen = String::new();
        writer.write_all(b"220 localhost ESMTP\r\n").unwrap();
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap() > 0 {
            let command = line.to_ascii_uppercase();
            if command.starts_with("MAIL FROM") || command.starts_with("RCPT TO") {
                seen.push_str(&line);
            }
            let answer: &[u8] = if command.starts_with("EHLO") {
                b"250-localhost\r\n250 8BITMIME\r\n"
            } else if command.starts_with("RCPT")
                && refused.is_some_and(|refused| line.contains(refused))
            {
                b"550 no such mailbox\r\n"
            } else if command.starts_with("DATA") {
                writer.write_all(b"354 go on\r\n").unwrap();
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    if line == ".\r\n" {
                        break;
                    }
                    seen.push_str(&line);
                }
                // Whatever it is about (notices.md, item 20b).
                assert!(seen.contains("\nMessage-ID: <"), "{seen}");
                b"250 queued\r\n"
            } else if command.starts_with("QUIT") {
                writer.write_all(b"221 bye\r\n").unwrap();
                break;
            } else {
                b"250 ok\r\n"
            };
            writer.write_all(answer).unwrap();
            line.clear();
        }
        seen
    }

    pub(crate) fn settings(port: u16) -> MailSettings {
        MailSettings {
            from: "Biblioteca <biblioteca@example.org>".parse().unwrap(),
            host: "127.0.0.1".to_owned(),
            port,
            security: Security::None,
            credentials: None,
            reply_to: None,
            return_path: None,
            overdue_report_to: None,
            notice_copy_to: None,
            passed_on_report_to: None,
            mistakes_to: None,
            problems_to: None,
        }
    }

    /// notices.md, item 33d: the message counts the notices and names no patron.
    #[test]
    fn the_report_of_notices_on_paper_says_the_branch_and_how_many() {
        let mut report = OverdueReport {
            branch: elzevir_domain::catalog::BranchId(1),
            library: "Central".to_owned(),
            email: None,
            notices: 1,
        };
        let (subject, body) = overdue_report_text(&I18n::english().unwrap(), &report);
        assert_eq!(subject, "Overdue notices to print at Central: 1");
        assert!(body.starts_with("1 overdue notice of today is"), "{body}");
        report.notices = 12;
        let (subject, body) = overdue_report_text(&I18n::portuguese().unwrap(), &report);
        assert_eq!(subject, "Avisos de atraso para imprimir, Central: 12");
        assert!(
            body.starts_with("12 avisos de atraso de hoje são de leitores sem e-mail"),
            "{body}"
        );
    }

    /// docs/specs/acquisitions/suggestions.md, item 24b: the library is told once, at the
    /// address it chose or its own, and never who suggested.
    #[test]
    #[expect(clippy::too_many_lines, reason = "one story, told in order")]
    fn a_new_suggestion_is_told_once_without_who_made_it() {
        use elzevir_app::circulation_settings::{
            Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
        };
        use elzevir_app::purchase_suggestions::{
            NewSuggestion, PurchaseSuggestions, SuggestionFields,
        };
        use elzevir_domain::catalog::BranchId;
        use elzevir_domain::patron::PatronId;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO branches (id, name, email)
                 VALUES (1, 'Anexo', NULL), (2, 'Central', 'central@example.org');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Adulto', 12);
                 INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                      expires)
                 VALUES (1, '1', 'Pessoa', 1, 1, '2026-01-31', '2027-01-31');",
            )
            .unwrap();
        let today = jiff::civil::date(2026, 11, 19);
        let suggest = |title: &str, branch| {
            let new = NewSuggestion {
                patron: Some(PatronId(1)),
                fields: SuggestionFields {
                    title: title.to_owned(),
                    author: Some("Autora Inventada".to_owned()),
                    branch: Some(BranchId(branch)),
                    ..SuggestionFields::default()
                },
                instance: None,
                today,
                limits: None,
                cost: elzevir_app::suggestion_cost::SuggestionCost::default(),
            };
            store.create(None, new).unwrap().unwrap()
        };
        let choose = |mail: &'static str, address: &str| {
            let values = vec![
                (
                    Choice(ChoiceKey::NewSuggestionMail),
                    ChoiceValue::Option(OptionName(mail)),
                ),
                (
                    Choice(ChoiceKey::SuggestionMailAddress),
                    ChoiceValue::Text(address.to_owned()),
                ),
            ];
            let command = CirculationSettingsCommand::MigrateKoha { values };
            store
                .submit(WriteCommand::CirculationSettings(command))
                .unwrap()
                .wait()
                .unwrap();
        };
        let t = I18n::portuguese().unwrap();
        let sent = || {
            let (port, server) = mail_server(false);
            assert_eq!(
                send_reports(&store, &settings(port), &t, today),
                Some((1, 0))
            );
            server.join().unwrap()
        };

        // Made while nobody was to be told: never told.
        suggest("Antes", 2);
        choose("BranchEmailAddress", "");
        assert!(store.suggestions_to_tell().unwrap().is_empty());

        suggest("Pedido novo", 2);
        let seen = sent();
        assert!(seen.contains("RCPT TO:<central@example.org>"), "{seen}");
        assert!(!seen.contains("Pessoa"), "{seen}");
        assert!(store.suggestions_to_tell().unwrap().is_empty());

        // The branch has no address: the library's own.
        suggest("Do anexo", 1);
        assert!(sent().contains("RCPT TO:<biblioteca@example.org>"));

        choose("EmailAddressForSuggestions", "compras@example.org");
        suggest("Para compras", 1);
        assert!(sent().contains("RCPT TO:<compras@example.org>"));

        // Decided before it was told: news to nobody.
        let decided = suggest("Decidido", 1);
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE suggestions SET status = 'accepted' WHERE id = ?1",
                [decided.0],
            )
            .unwrap();
        assert!(store.suggestions_to_tell().unwrap().is_empty());
        let (_, body) = new_suggestion_text(
            &t,
            &SuggestionToTell {
                id: decided,
                fields: SuggestionFields {
                    title: "Um".to_owned(),
                    isbn: Some("9780000000002".to_owned()),
                    ..SuggestionFields::default()
                },
                library: Some("Central".to_owned()),
                to: None,
            },
        );
        for line in ["Um", "9780000000002", "Central"] {
            assert!(body.contains(line), "{body}");
        }
    }

    /// patron-account.md, item 40e: the library hears of who registered, once, where it chose,
    /// with how many and never who.
    #[test]
    fn the_library_is_told_that_people_registered_and_never_who() {
        use elzevir_app::circulation_settings::{
            Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
        };
        use elzevir_app::self_registration::{SelfRegistration, SelfRegistrations};
        use elzevir_domain::catalog::BranchId;
        use elzevir_domain::patron::PatronCategoryId;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO branches (id, name, email)
                 VALUES (1, 'Anexo', NULL), (2, 'Central', 'central@example.org');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Em espera', 12);",
            )
            .unwrap();
        let register = |surname: &str, branch| {
            let person = SelfRegistration {
                surname: surname.to_owned(),
                first_name: "Fictícia".to_owned(),
                preferred_name: None,
                date_of_birth: None,
                email: Some("pessoa@example.org".to_owned()),
                phone: None,
                address: None,
                branch: BranchId(branch),
                category: PatronCategoryId(1),
                enrolled: jiff::civil::date(2026, 11, 19),
                password_hash: "$argon2id$synthetic".to_owned(),
                accepted_policy: None,
            };
            store.register(person).unwrap().unwrap();
        };
        let choose = |mail: &'static str, address: &str| {
            let values = vec![
                (
                    Choice(ChoiceKey::RegistrationMail),
                    ChoiceValue::Option(OptionName(mail)),
                ),
                (
                    Choice(ChoiceKey::RegistrationMailAddress),
                    ChoiceValue::Text(address.to_owned()),
                ),
            ];
            let command = CirculationSettingsCommand::MigrateKoha { values };
            store
                .submit(WriteCommand::CirculationSettings(command))
                .unwrap()
                .wait()
                .unwrap();
        };
        let t = I18n::portuguese().unwrap();
        let sent = || {
            let (port, server) = mail_server(false);
            let today = jiff::civil::date(2026, 11, 19);
            assert_eq!(
                send_reports(&store, &settings(port), &t, today),
                Some((1, 0))
            );
            server.join().unwrap()
        };

        // While nobody was to be told: never told.
        register("Antes", 2);
        choose("BranchEmailAddress", "");
        assert!(store.registrations_to_tell().unwrap().is_empty());

        register("Souza", 2);
        register("Lima", 2);
        let [waiting] = store.registrations_to_tell().unwrap().try_into().unwrap();
        let (subject, body) = registrations_text(&t, &waiting);
        assert!(subject.contains('2') && body.contains("Central"), "{body}");
        let seen = sent();
        assert!(seen.contains("RCPT TO:<central@example.org>"), "{seen}");
        for who in ["Souza", "Lima", "pessoa@example.org"] {
            assert!(!seen.contains(who), "{seen}");
        }
        assert!(store.registrations_to_tell().unwrap().is_empty());

        // The branch has no address: the library's own.
        register("Rocha", 1);
        assert!(sent().contains("RCPT TO:<biblioteca@example.org>"));

        choose("EmailAddressForPatronRegistrations", "cadastro@example.org");
        register("Dias", 1);
        assert!(sent().contains("RCPT TO:<cadastro@example.org>"));

        // Who came while the message went is told in the next one.
        register("Melo", 1);
        register("Reis", 1);
        store
            .submit(WriteCommand::Patrons(PatronCommand::RegistrationsTold {
                branch: BranchId(1),
                people: 1,
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(store.registrations_to_tell().unwrap()[0].people, 1);
    }

    /// notices.md, items 33d to 33f, from the storage to the mail server: each branch is told
    /// once, at the first address there is, with the number and no name; a branch with no
    /// address waits, and so does one whose server cannot be reached.
    #[test]
    fn the_report_of_notices_on_paper_goes_once_to_the_first_address_there_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO branches (id, name, email)
                 VALUES (1, 'Anexo', NULL), (2, 'Central', 'central@example.org');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Adulto', 12);
                 INSERT INTO overdue_notice_rules
                     (branch_id, category_id, level, delay, email, print, restricts)
                 VALUES (NULL, 1, 1, 3, 1, 0, 0);
                 INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                      expires)
                 VALUES (1, '1', 'Fictícia', 1, 1, '2026-01-31', '2027-01-31');
                 INSERT INTO notices (patron_id, kind, level, branch_id, transport, day,
                                      created_at)
                 VALUES (1, 'OVERDUE', 1, 1, 'print', '2026-11-19',
                         '2026-11-19T08:00:00-03:00[America/Sao_Paulo]'),
                        (1, 'OVERDUE', 1, 2, 'print', '2026-11-19',
                         '2026-11-19T08:00:00-03:00[America/Sao_Paulo]');",
            )
            .unwrap();
        let t = I18n::portuguese().unwrap();
        let today = jiff::civil::date(2026, 11, 19);
        let libraries = |store: &ElzevirStore| {
            let waiting = store.overdue_reports(today).unwrap();
            waiting
                .into_iter()
                .map(|report| report.library)
                .collect::<Vec<_>>()
        };

        // The branch with no address is passed over and stays to be told.
        let (port, server) = mail_server(false);
        assert_eq!(
            send_reports(&store, &settings(port), &t, today),
            Some((1, 0))
        );
        let seen = server.join().unwrap();
        assert!(seen.contains("RCPT TO:<central@example.org>"), "{seen}");
        assert!(!seen.contains("Fict"), "no patron is named: {seen}");
        assert_eq!(libraries(&store), ["Anexo"]);

        // Nobody listens on the port any more: tried again later.
        let library = |port| MailSettings {
            overdue_report_to: address("avisos@example.org"),
            reply_to: address("atendimento@example.org"),
            ..settings(port)
        };
        assert_eq!(send_reports(&store, &library(port), &t, today), None);
        assert_eq!(libraries(&store), ["Anexo"]);

        // Refused for good: counted as failed, and not tried again that day.
        let (port, server) = mail_server(true);
        assert_eq!(
            send_reports(&store, &library(port), &t, today),
            Some((0, 1))
        );
        let seen = server.join().unwrap();
        assert!(seen.contains("RCPT TO:<avisos@example.org>"), "{seen}");
        assert_eq!(libraries(&store), Vec::<String>::new());
        assert_eq!(
            send_reports(&store, &library(port), &t, today),
            Some((0, 0))
        );
    }

    /// holds.md, item 18b.6, from the storage to the mail server: the branch that has the
    /// Items is told of each once, with how many and no name; while the server cannot be
    /// reached the message waits, for the next day too.
    #[test]
    fn a_branch_is_told_once_of_the_holds_passed_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        let database = rusqlite::Connection::open(&path).unwrap();
        database
            .execute_batch(
                "INSERT INTO branches (id, name, email)
                 VALUES (1, 'Anexo', 'anexo@example.org'), (2, 'Central', 'central@example.org');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Adulto', 12);
                 INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                      expires)
                 VALUES (1, '1', 'Fictícia', 1, 1, '2026-01-31', '2027-01-31');
                 INSERT INTO works (id, title) VALUES (1, 'Obra fictícia');
                 INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Obra fictícia');
                 INSERT INTO circulation_policies (id, name) VALUES (1, 'Livros');
                 INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch,
                                    policy_id)
                 VALUES (1, 1, '0001', 1, 1, 1), (2, 1, '0002', 1, 1, 1),
                        (3, 1, '0003', 1, 1, 1);",
            )
            .unwrap();
        // Both wait at "Central": one passed on by the run, the other set aside by the staff.
        let hold = |item: i64, found: &str, passed_on: Option<&str>| {
            database
                .execute(
                    "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                        created_at, priority, found, passed_on)
                     VALUES (1, 1, ?1, 2, '2026-11-01', '2026-11-01T10:00:00Z', 0, ?2, ?3)",
                    (item, found, passed_on),
                )
                .unwrap();
        };
        let run = |day: u8| format!("2026-11-{day}T06:00:00-03:00[America/Sao_Paulo]");
        hold(1, "W", Some(&run(19)));
        hold(2, "W", None);
        let day = |day| jiff::civil::date(2026, 11, day);
        let t = I18n::portuguese().unwrap();
        let waiting = |store: &ElzevirStore| {
            let reports = store.passed_on_reports().unwrap();
            reports
                .into_iter()
                .map(|report| (report.library, report.items))
                .collect::<Vec<_>>()
        };
        let central = ("Central".to_owned(), 1);
        assert_eq!(waiting(&store), std::slice::from_ref(&central));
        // Nobody listens on the port: tried again later.
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = nobody.local_addr().unwrap().port();
        drop(nobody);
        assert_eq!(send_reports(&store, &settings(port), &t, day(19)), None);
        assert_eq!(waiting(&store), std::slice::from_ref(&central));

        let (port, server) = mail_server(false);
        assert_eq!(
            send_reports(&store, &settings(port), &t, day(20)),
            Some((1, 0))
        );
        let seen = server.join().unwrap();
        assert!(seen.contains("RCPT TO:<central@example.org>"), "{seen}");
        assert!(!seen.contains("Fict"), "nobody is named: {seen}");
        assert_eq!(waiting(&store), []);

        // Another day, another Item: only the new one, at the address the library set.
        hold(3, "W", Some(&run(21)));
        assert_eq!(waiting(&store), [central]);
        let (port, server) = mail_server(true);
        let library = MailSettings {
            passed_on_report_to: address("reservas@example.org"),
            ..settings(port)
        };
        assert_eq!(send_reports(&store, &library, &t, day(21)), Some((0, 1)));
        let seen = server.join().unwrap();
        assert!(seen.contains("RCPT TO:<reservas@example.org>"), "{seen}");
        assert_eq!(send_reports(&store, &library, &t, day(21)), Some((0, 0)));

        // To be picked up at "Central" and still at "Anexo", which has to send it.
        database
            .execute_batch(
                "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch,
                                    policy_id)
                 VALUES (4, 1, '0004', 1, 1, 1);
                 INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
                 VALUES (4, 1, 2, 'Reserve', '2026-11-22T06:00:00-03:00[America/Sao_Paulo]');",
            )
            .unwrap();
        hold(4, "T", Some(&run(22)));
        assert_eq!(waiting(&store), [("Anexo".to_owned(), 1)]);
    }

    /// record-reports.md, items 25 and 26, from the storage to the mail server: each mistake
    /// is told of once, with the title and not with what was written; one that is solved is
    /// not told of, and while the server cannot be reached the message waits.
    #[test]
    fn the_cataloger_is_told_once_of_the_mistakes_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        let database = rusqlite::Connection::open(&path).unwrap();
        database
            .execute_batch(
                "INSERT INTO works (id, title) VALUES (1, 'Obra');
                 INSERT INTO instances (id, work_id, title)
                 VALUES (1, 1, 'Primeira edicao'), (2, 1, 'Segunda edicao');",
            )
            .unwrap();
        let report = |instance: i64, note: &str, solved: Option<i64>| {
            database
                .execute(
                    "INSERT INTO record_reports (instance_id, note, reported_at, solved_at)
                     VALUES (?1, ?2, 1, ?3)",
                    (instance, note, solved),
                )
                .unwrap();
        };
        report(1, "Autor trocado", None);
        report(1, "Data trocada", None);
        report(2, "Ja corrigido", Some(2));
        let t = I18n::english().unwrap();
        let told = |port: u16| MailSettings {
            mistakes_to: address("cat@example.org, acervo@example.org"),
            ..settings(port)
        };
        // Nobody to tell: they stay for the day the library names someone.
        assert_eq!(send_mistakes(&store, &settings(1), &t), Some((0, 0)));
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = nobody.local_addr().unwrap().port();
        drop(nobody);
        assert_eq!(send_mistakes(&store, &told(port), &t), None);
        assert_eq!(store.untold_reports().unwrap().unwrap().count, 2);

        let (port, server) = mail_server(false);
        assert_eq!(send_mistakes(&store, &told(port), &t), Some((1, 0)));
        let seen = server.join().unwrap();
        assert!(
            seen.contains("RCPT TO:<cat@example.org>")
                && seen.contains("RCPT TO:<acervo@example.org>")
                && seen.contains("Subject: 2 mistakes reported in the catalog"),
            "{seen}"
        );
        assert_eq!(seen.matches("- Primeira edicao").count(), 1, "{seen}");
        assert!(
            !seen.contains("trocad") && !seen.contains("Segunda"),
            "{seen}"
        );
        assert_eq!(store.untold_reports().unwrap(), None);
        assert_eq!(send_mistakes(&store, &told(port), &t), Some((0, 0)));

        // Refused for good: counted as failed, and not tried again.
        report(2, "Outro erro", None);
        let (port, server) = mail_server(true);
        assert_eq!(send_mistakes(&store, &told(port), &t), Some((0, 1)));
        server.join().unwrap();
        assert_eq!(store.untold_reports().unwrap(), None);
    }

    /// Gives `text` to `lettre`'s reader of addresses.
    fn address<A: std::str::FromStr>(text: &str) -> Option<A> {
        text.parse().ok()
    }

    #[test]
    fn a_branch_without_an_address_answers_at_the_librarys() {
        let library = |port| MailSettings {
            reply_to: address("Atendimento <atendimento@example.org>"),
            return_path: address("devolvidos@example.org"),
            ..settings(port)
        };
        let sent = |notice: &PendingNotice| {
            let (port, server) = mail_server(false);
            let settings = library(port);
            let transport = settings.transport().unwrap();
            let text = ("Subject".to_owned(), "Body".to_owned());
            assert_eq!(
                deliver(&transport, &settings, ID, text, notice, false),
                Delivery::Done(NoticeOutcome::Sent)
            );
            drop(transport);
            server.join().unwrap()
        };
        let seen = sent(&notice());
        assert!(seen.contains("Reply-To: central@example.org"), "{seen}");
        for reply_to in [None, Some("central at example.org".to_owned())] {
            let seen = sent(&PendingNotice {
                reply_to,
                ..notice()
            });
            assert!(
                seen.contains("Reply-To: Atendimento <atendimento@example.org>"),
                "{seen}"
            );
            assert!(
                seen.contains("MAIL FROM:<devolvidos@example.org>"),
                "{seen}"
            );
            assert!(seen.contains("RCPT TO:<ana@example.org>"), "{seen}");
            // The patron sees the library's address, not the one of returned mail.
            let (_, message) = seen.split_once("From: ").unwrap();
            assert!(message.starts_with("Biblioteca <biblioteca@example.org>"));
            assert!(!message.contains("devolvidos@"), "{seen}");
        }
    }

    #[test]
    fn what_goes_at_once_uses_the_librarys_reply_and_return_addresses() {
        let (port, server) = mail_server(false);
        let mail = MailAtOnce {
            settings: MailSettings {
                reply_to: address("atendimento@example.org"),
                return_path: address("devolvidos@example.org"),
                ..settings(port)
            },
            instance: "test".to_owned(),
            failed: Event::RecoveryMailFailed,
        };
        mail.send_now("ana@example.org", "Subject", "Body").unwrap();
        let seen = server.join().unwrap();
        assert!(seen.contains("Reply-To: atendimento@example.org"), "{seen}");
        assert!(
            seen.contains("MAIL FROM:<devolvidos@example.org>"),
            "{seen}"
        );

        let (port, server) = mail_server(false);
        let mailer = VendorMailer {
            settings: MailSettings {
                reply_to: address("atendimento@example.org"),
                ..settings(port)
            },
            instance: "test".to_owned(),
            failed: Event::OrderMailFailed,
            library: None,
        };
        let vendor = Recipient {
            name: String::new(),
            email: "vendas@livraria.example".to_owned(),
        };
        mailer.send(&vendor, &[], "Subject", "Body").unwrap();
        let seen = server.join().unwrap();
        assert!(seen.contains("Reply-To: atendimento@example.org"), "{seen}");
        assert!(
            seen.contains("MAIL FROM:<biblioteca@example.org>"),
            "{seen}"
        );
    }

    #[test]
    fn a_notice_goes_to_the_mail_server_with_its_reply_address() {
        let (port, server) = mail_server(false);
        let settings = settings(port);
        let transport = settings.transport().unwrap();
        let text = ("Subject".to_owned(), "Olá, Ana.".to_owned());
        assert_eq!(
            deliver(&transport, &settings, ID, text, &notice(), false),
            Delivery::Done(NoticeOutcome::Sent)
        );
        drop(transport);
        let seen = server.join().unwrap();
        assert!(seen.contains("To: ana@example.org"), "{seen}");
        assert!(seen.contains("Message-ID: <1@example.org>"), "{seen}");
        assert!(seen.contains("Reply-To: central@example.org"), "{seen}");
        assert!(
            seen.contains("From: Biblioteca <biblioteca@example.org>"),
            "{seen}"
        );
    }

    /// guarantors.md, items 21 and 24: in one message with the patron's, and one address of
    /// theirs that the server refuses leaves the patron's notice going.
    #[test]
    fn the_guarantors_get_the_notice_in_copy() {
        let to = |copies: &[&str], refused: Option<&'static str>| {
            let (port, server) = mail_server_of(refused, if refused.is_some() { 2 } else { 1 });
            let settings = settings(port);
            let transport = settings.transport().unwrap();
            let notice = PendingNotice {
                copies: copies.iter().map(ToString::to_string).collect(),
                ..notice()
            };
            let text = ("Subject".to_owned(), "Body".to_owned());
            let done = deliver(&transport, &settings, ID, text, &notice, false);
            drop(transport);
            (done, server.join().unwrap())
        };
        let (done, seen) = to(
            &["mae@example.org", "pai@example.org, pai@work.example"],
            None,
        );
        assert_eq!(done, Delivery::Done(NoticeOutcome::SentWithCopies(2)));
        assert_eq!(seen.matches("RCPT TO:").count(), 4, "{seen}");
        assert!(seen.contains("To: ana@example.org"), "{seen}");
        assert!(
            seen.contains("Cc: mae@example.org, pai@example.org, pai@work.example"),
            "{seen}"
        );
        // One that does not read as an address gets no copy.
        let (done, seen) = to(&["mae at example.org"], None);
        assert_eq!(done, Delivery::Done(NoticeOutcome::Sent));
        assert!(!seen.contains("Cc:"), "{seen}");

        let (done, seen) = to(&["mae@example.org"], Some("mae@example.org"));
        assert_eq!(done, Delivery::Done(NoticeOutcome::Sent));
        let (_, message) = seen.split_once("From: ").unwrap();
        assert!(message.contains("To: ana@example.org"), "{seen}");
        assert!(!message.contains("Cc:"), "{seen}");
    }

    /// notices.md, item 18d: the copy goes on its own to the library's mailbox, as the patron
    /// got it, and neither says so to anyone nor stops anything when it is refused.
    #[test]
    fn the_library_gets_a_hidden_copy_of_a_notice() {
        let copy = |refuse: bool| {
            let (port, server) = mail_server(refuse);
            let settings = settings(port);
            let transport = settings.transport().unwrap();
            let went = send_copy(
                &transport,
                &settings,
                ID.to_owned(),
                ("Subject".to_owned(), "Olá, Ana.".to_owned()),
                addresses(&notice()).unwrap(),
                &address("avisos@example.org").unwrap(),
            );
            drop(transport);
            (went, server.join().unwrap())
        };
        let (went, seen) = copy(false);
        assert!(went);
        assert_eq!(seen.matches("RCPT TO:").count(), 1, "{seen}");
        assert!(seen.contains("RCPT TO:<avisos@example.org>"), "{seen}");
        let (_, message) = seen.split_once("From: ").unwrap();
        assert!(message.contains("To: ana@example.org"), "{seen}");
        assert!(!message.contains("avisos@example.org"), "{seen}");
        assert!(!copy(true).0);
    }

    /// The same from the queue: the notice is marked as sent when its copy does not go,
    /// because the server took one message and was gone.
    #[test]
    fn a_copy_that_does_not_go_leaves_the_notice_sent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO branches (id, name) VALUES (1, 'Central');
                 INSERT INTO patron_categories (id, name, enrolment_months)
                 VALUES (1, 'Adulto', 12);
                 INSERT INTO patrons (id, cardnumber, surname, email, branch_id, category_id,
                                      enrolled, expires)
                 VALUES (1, '1', 'Fictícia', 'ana@example.org', 1, 1, '2026-01-31',
                         '2027-01-31');
                 INSERT INTO notices (patron_id, kind, level, branch_id, transport, to_address, day,
                                      created_at)
                 VALUES (1, 'WELCOME', 1, 1, 'email', 'ana@example.org', '2026-11-19',
                         '2026-11-19T08:00:00-03:00[America/Sao_Paulo]');",
            )
            .unwrap();
        let (port, server) = mail_server(false);
        let settings = MailSettings {
            notice_copy_to: address("copias@example.org"),
            ..settings(port)
        };
        let zone = TimeZone::get("America/Sao_Paulo").unwrap();
        let languages = NoticeLanguages::of(I18n::portuguese().unwrap()).unwrap();
        let done = send_pending(
            &store,
            (&settings, &RefusedKeys::default()),
            &languages,
            &zone,
            &mut NoticeId(0),
        );
        let sent = Done {
            sent: 1,
            ..Done::default()
        };
        assert_eq!(done, Some((sent, 1)));
        let seen = server.join().unwrap();
        assert!(seen.contains("RCPT TO:<ana@example.org>"), "{seen}");
        assert!(!seen.contains("copias@example.org"), "{seen}");
        assert!(store.pending_emails(1).unwrap().is_empty());
    }

    /// notices.md, item 17b.1: what the library's own account did wrong leaves the notices
    /// waiting, and only an address nobody has counts as the patron's.
    #[test]
    fn a_refusal_tells_the_account_from_the_address() {
        let address = |code| failed(NoticeFailure::Refused { code: Some(code) });
        let other = |code| failed(NoticeFailure::NotAccepted { code });
        for (code, said, means) in [
            (
                535,
                "5.7.8 Username and Password not accepted",
                Delivery::KeyRefused,
            ),
            (530, "Authentication required", Delivery::KeyRefused),
            (
                550,
                "5.4.5 Daily user sending limit exceeded",
                Delivery::Stop,
            ),
            (550, "5.1.8 Sender address rejected", Delivery::Stop),
            (550, "5.7.1 Message rejected as spam", other(550)),
            (552, "5.2.2 Mailbox full", other(552)),
            (550, "5.1.1 No such user here", address(550)),
            (
                550,
                "5.4.1 Recipient address rejected: Access denied",
                address(550),
            ),
            (553, "Nobody by that name", address(553)),
        ] {
            assert_eq!(refused(Some(code), Some(said)), means, "{code} {said}");
        }
        assert_eq!(refused(Some(550), None), address(550));
        assert!(!NoticeFailure::NotAccepted { code: 550 }.is_about_the_address());
    }

    /// notices.md, item 21b.
    #[test]
    fn a_refusal_for_now_tells_one_mailbox_from_the_server() {
        for (code, said, means) in [
            (450, "4.2.2 Mailbox full", Delivery::Postponed(Some(450))),
            (452, "4.2.2 Over quota", Delivery::Postponed(Some(452))),
            (451, "4.7.1 Greylisted", Delivery::Postponed(Some(451))),
            (450, "Host not found", Delivery::Postponed(Some(450))),
            (421, "4.7.0 Try again later", Delivery::Stop),
            (454, "4.7.0 Temporary failure", Delivery::Stop),
            (452, "4.3.1 Insufficient storage", Delivery::Stop),
            (450, "4.7.28 Unusual rate", Delivery::Stop),
        ] {
            assert_eq!(
                refused_for_now(Some(code), Some(said)),
                means,
                "{code} {said}"
            );
        }
        assert_eq!(refused_for_now(None, None), Delivery::NoAnswer);
    }

    /// docs/specs/circulation/patrons.md, item 76: `both` is one message to the two.
    #[test]
    fn a_notice_to_two_addresses_is_one_message() {
        let (port, server) = mail_server(false);
        let settings = settings(port);
        let transport = settings.transport().unwrap();
        let mut both = notice();
        both.to = Some("ana@home.example, ana@work.example".to_owned());
        let text = ("Subject".to_owned(), "Olá, Ana.".to_owned());
        assert_eq!(
            deliver(&transport, &settings, ID, text, &both, false),
            Delivery::Done(NoticeOutcome::Sent)
        );
        drop(transport);
        let seen = server.join().unwrap();
        assert!(
            seen.contains("To: ana@home.example, ana@work.example"),
            "{seen}"
        );
    }

    /// notices.md, item 20b.
    #[test]
    fn every_message_has_an_id_and_the_same_notice_keeps_its_own() {
        let settings = settings(25);
        let id = |notice: &PendingNotice, times| notice_message_id(&settings, notice, times);
        let first = id(&notice(), 0);
        assert!(
            first.starts_with('<') && first.ends_with("@example.org>"),
            "{first}"
        );
        assert_eq!(id(&notice(), 0), first, "a try after the connection fell");
        assert_ne!(id(&notice(), 1), first, "the staff sent it again");
        let mut other = notice();
        other.id = NoticeId(2);
        assert_ne!(id(&other, 0), first);
        // What goes at once, a claim, an order or a report has one of its own each time.
        let of = || {
            let message = new_message(&settings.from, None);
            let message = message
                .to(settings.from.clone())
                .body(String::new())
                .unwrap();
            let text = String::from_utf8(message.formatted()).unwrap();
            let line = text.lines().find(|line| line.starts_with("Message-ID: <"));
            line.unwrap().to_owned()
        };
        assert!(of().ends_with("@example.org>"));
        assert_ne!(of(), of());
    }

    #[test]
    fn a_refused_address_fails_and_an_unreachable_server_waits() {
        let (port, server) = mail_server(true);
        let settings = settings(port);
        let transport = settings.transport().unwrap();
        let text = || ("Subject".to_owned(), "Body".to_owned());
        assert_eq!(
            deliver(&transport, &settings, ID, text(), &notice(), false),
            failed(NoticeFailure::Refused { code: Some(550) }),
            "the reason keeps the server's reply code"
        );
        let mut unreadable = notice();
        unreadable.to = Some("ana at example.org".to_owned());
        assert_eq!(
            deliver(&transport, &settings, ID, text(), &unreadable, false),
            failed(NoticeFailure::BadAddress)
        );
        drop(transport);
        server.join().unwrap();
        // Nobody listens on the port any more.
        let transport = settings.transport().unwrap();
        assert_eq!(
            deliver(&transport, &settings, ID, text(), &notice(), false),
            Delivery::NoAnswer
        );
    }

    /// Operational logs, item 13: the family of the cause, and never what the server said.
    #[test]
    fn a_mail_that_cannot_wait_says_why_it_did_not_go() {
        let message = || {
            let to: Mailbox = "ana@example.org".parse().unwrap();
            let from = "library@example.org".parse().unwrap();
            new_message(&from, None)
                .to(to)
                .subject("s")
                .body("b".to_owned())
                .unwrap()
        };
        let (port, server) = mail_server(true);
        let settings = settings(port);
        let cause = || {
            let transport = settings.transport().unwrap();
            let refused = settings.send(&transport, &message()).unwrap_err();
            Unsent::from(refused).cause
        };
        assert_eq!(cause(), "refused");
        server.join().unwrap();
        assert_eq!(cause(), "no_connection");
        assert_eq!(Unsent::from("no address".to_owned()).cause, "not_written");
    }

    #[test]
    fn a_claim_goes_to_its_contacts_from_the_claims_sender() {
        let (port, server) = mail_server(false);
        let dir = tempfile::tempdir().unwrap();
        let library = Arc::new(
            ElzevirStore::open(
                &dir.path().join("elzevir.db"),
                &elzevir_store::StoreConfig::default(),
                elzevir_store::ElzevirHandler,
            )
            .unwrap(),
        );
        rusqlite::Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(
                "UPDATE technical_settings
                    SET claims_from = 'Periódicos <periodicos@example.org>',
                        claims_reply_to = 'aquisicao@example.org'",
            )
            .unwrap();
        let mailer = VendorMailer {
            settings: settings(port),
            instance: "test".to_owned(),
            failed: Event::ClaimMailFailed,
            library: Some((library, |chosen| {
                [&chosen.claims_from().value, &chosen.claims_reply_to().value]
            })),
        };
        let recipient = |name: &str, email: &str| Recipient {
            name: name.to_owned(),
            email: email.to_owned(),
        };
        let claim = ClaimMessage {
            to: recipient("Rita Assinaturas", "rita@editora.example"),
            copies: vec![
                recipient("", "pedidos@editora.example"),
                recipient("Caio", "caio@editora.example"),
            ],
            subject: "Reclamação de fascículos".to_owned(),
            body: "Não recebemos:\nRevista X, nº 3".to_owned(),
        };
        mailer.send_claim(&claim).unwrap();
        let seen = server.join().unwrap();
        for header in [
            "To: \"Rita Assinaturas\" <rita@editora.example>",
            "Cc: pedidos@editora.example, Caio <caio@editora.example>",
            "Reply-To: aquisicao@example.org",
            "periodicos@example.org>",
        ] {
            assert!(seen.contains(header), "{header} in {seen}");
        }
        let refused = ClaimMessage {
            to: recipient("", "not an address"),
            ..claim
        };
        assert!(mailer.send_claim(&refused).is_err());
    }

    #[test]
    fn what_is_asked_of_a_partner_is_answered_at_the_branch() {
        for (branch, answers) in [
            (Some("central@example.org"), "Reply-To: central@example.org"),
            (Some("no address"), "Reply-To: atendimento@example.org"),
            (None, "Reply-To: atendimento@example.org"),
        ] {
            let (port, server) = mail_server(false);
            let mailer = VendorMailer {
                settings: MailSettings {
                    reply_to: address("atendimento@example.org"),
                    ..settings(port)
                },
                instance: "test".to_owned(),
                failed: Event::PartnerMailFailed,
                library: None,
            };
            let message = AskMessage {
                to: Recipient {
                    name: "Biblioteca Vizinha".to_owned(),
                    email: "vizinha@biblioteca.example".to_owned(),
                },
                reply_to: branch.map(str::to_owned),
                text: NoticeText {
                    subject: "Pedido 12".to_owned(),
                    body: "Livro".to_owned(),
                },
            };
            mailer.send_ask(&message).unwrap();
            let seen = server.join().unwrap();
            for header in [
                "To: \"Biblioteca Vizinha\" <vizinha@biblioteca.example>",
                "MAIL FROM:<biblioteca@example.org>",
                "Subject: Pedido 12",
                answers,
            ] {
                assert!(seen.contains(header), "{header} in {seen}");
            }
        }
    }

    #[test]
    fn an_order_goes_to_its_contacts_from_the_orders_sender() {
        let (port, server) = mail_server(false);
        let mailer = VendorMailer {
            settings: MailSettings {
                from: "Compras <compras@example.org>".parse().unwrap(),
                ..settings(port)
            },
            instance: "test".to_owned(),
            failed: Event::OrderMailFailed,
            library: None,
        };
        let order = OrderMessage {
            to: Recipient {
                name: "Vendas".to_owned(),
                email: "vendas@livraria.example".to_owned(),
            },
            copies: Vec::new(),
            subject: "Pedido Livros 2027".to_owned(),
            body: "Romance fictício (2 exemplares)".to_owned(),
        };
        mailer.send_order(&order).unwrap();
        let seen = server.join().unwrap();
        for header in [
            "To: Vendas <vendas@livraria.example>",
            "compras@example.org>",
            "Subject: Pedido Livros 2027",
        ] {
            assert!(seen.contains(header), "{header} in {seen}");
        }
        assert!(!seen.contains("Reply-To"), "{seen}");
        assert!(!seen.contains("Cc:"), "{seen}");
    }

    #[test]
    fn the_password_is_not_shown() {
        let shown = format!(
            "{:?}",
            MailSettings {
                credentials: Some(("biblioteca".to_owned(), "secret-word".to_owned())),
                ..settings(25)
            }
        );
        assert!(shown.contains("biblioteca") && !shown.contains("secret-word"));
    }
}
