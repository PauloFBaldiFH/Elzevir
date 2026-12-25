// SPDX-License-Identifier: GPL-3.0-or-later
//! The delivery of the results of a schedule (docs/specs/operations/reports.md, "Delivery of a
//! report"): who gets them, whether each may still have one, and what became of it.
//!
//! Koha: `misc/cronjobs/runreport.pl`.

use elzevir_domain::acquisitions::vendor::is_email;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};

use super::ReportError;
use super::compiler::CompileError;
use super::kept::{KeptResult, OpenError, ResultId};
use super::schedule::ScheduleId;
use super::studio::PreviewError;
use crate::notices::MailNowError;
use crate::staff::{Permission, StaffId};

/// The most accounts, and the most destinations, that a schedule names.
pub const MOST_RECIPIENTS: usize = 10;
/// The most destinations of the institution.
pub const MOST_DESTINATIONS: usize = 100;
/// The longest name of a destination, in characters.
pub const DESTINATION_NAME: usize = 80;
/// The longest e-mail address, in bytes.
const ADDRESS: usize = 254;
/// The largest file that goes in a message, in bytes.
pub const MOST_FILE: usize = 5 * 1024 * 1024;
/// How many hours a message that does not go is tried.
const TRIED: i64 = 24;
/// How many minutes between two tries.
const BETWEEN: i64 = 15;

/// An e-mail address as it is stored: without the spaces around it, and with nothing that
/// breaks the header of a message.
#[must_use]
pub fn mail_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let fits = typed.len() <= ADDRESS && !typed.chars().any(char::is_control) && is_email(typed);
    fits.then(|| typed.to_owned())
}

/// The number of a destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DestinationId(pub i64);

/// Somebody outside the accounts who gets results by e-mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    /// Its number.
    pub id: DestinationId,
    /// Who it is.
    pub fields: DestinationFields,
    /// The login of who marked it for personal data, when it is and the account is there.
    pub marked_by: Option<String>,
}

/// What an administrator sets of a destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestinationFields {
    /// Its name.
    pub name: String,
    /// Its e-mail address.
    pub email: String,
    /// Whether it may get a result with something personal of a patron.
    pub personal: bool,
}

impl DestinationFields {
    /// What was typed, when it is a name and an address.
    #[must_use]
    pub fn typed(name: &str, email: &str, personal: bool) -> Option<Self> {
        let name = name.trim();
        let fits = !name.is_empty()
            && name.chars().count() <= DESTINATION_NAME
            && !name.chars().any(char::is_control);
        Some(Self {
            name: fits.then(|| name.to_owned())?,
            email: mail_address(email)?,
            personal,
        })
    }
}

/// What an administrator does to the destinations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestinationChange {
    /// Makes one.
    Make(DestinationFields),
    /// Sets one anew.
    Set(DestinationId, DestinationFields),
    /// Deletes one, with the name the person saw, which its History keeps.
    Delete(DestinationId, String),
}

impl DestinationChange {
    /// The name of the command in the log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Make(_) => "reports.new_destination",
            Self::Set(..) => "reports.change_destination",
            Self::Delete(..) => "reports.delete_destination",
        }
    }

    /// The name of the destination.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Make(fields) | Self::Set(_, fields) => &fields.name,
            Self::Delete(_, name) => name,
        }
    }

    /// Whether it leaves the destination marked for personal data.
    #[must_use]
    pub const fn personal(&self) -> bool {
        match self {
            Self::Make(fields) | Self::Set(_, fields) => fields.personal,
            Self::Delete(..) => false,
        }
    }
}

/// Who gets the results of a schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recipients {
    /// The accounts.
    pub accounts: Vec<StaffId>,
    /// The destinations.
    pub destinations: Vec<DestinationId>,
    /// Whether a result without lines goes too.
    pub empty: bool,
}

impl Recipients {
    /// Whether they are no more than a schedule names, each once.
    #[must_use]
    pub fn fit(&self) -> bool {
        fn few<T: Ord + Copy>(all: &[T]) -> bool {
            let each: std::collections::BTreeSet<T> = all.iter().copied().collect();
            all.len() <= MOST_RECIPIENTS && each.len() == all.len()
        }
        few(&self.accounts) && few(&self.destinations)
    }
}

/// Why a result was not delivered to somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undelivered {
    /// The account is disabled, or no longer runs the report.
    Account,
    /// The result reads something the account may not see.
    Permission,
    /// The result is of branches or funds the account does not have.
    Reach,
    /// The destination is not marked for the personal data in the result.
    Unmarked,
    /// The account of the schedule may not take a report out as a file.
    Export,
    /// The file is over the limit of a message.
    Large,
    /// The result is no longer there, or was emptied.
    Gone,
    /// The configuration has no mail server.
    NoMail,
    /// The mail server did not take it in a whole day.
    Mail,
}

impl Undelivered {
    /// Every one.
    pub const ALL: &[Self] = &[
        Self::Account,
        Self::Permission,
        Self::Reach,
        Self::Unmarked,
        Self::Export,
        Self::Large,
        Self::Gone,
        Self::NoMail,
        Self::Mail,
    ];

    /// The word that is stored.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Permission => "permission",
            Self::Reach => "reach",
            Self::Unmarked => "unmarked",
            Self::Export => "export",
            Self::Large => "large",
            Self::Gone => "gone",
            Self::NoMail => "no_mail_server",
            Self::Mail => "mail",
        }
    }
}

impl From<&OpenError> for Undelivered {
    fn from(error: &OpenError) -> Self {
        match error {
            // The result is there, since its delivery waits.
            OpenError::Unknown => Self::Account,
            OpenError::Refused(CompileError::Forbidden { .. } | CompileError::Closed { .. }) => {
                Self::Permission
            }
            OpenError::Branches(_) | OpenError::Funds => Self::Reach,
            // Its definition no longer compiles, or it is not read.
            OpenError::Refused(_) | OpenError::Unavailable(_) => Self::Gone,
        }
    }
}

/// What became of a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It waits for the next round, or for the next try.
    Waiting,
    /// The account finds it among the results sent to it.
    Shown,
    /// And has a message with where it is.
    Told,
    /// A message with the file went.
    Sent,
    /// It was not delivered.
    Not(Undelivered),
}

impl Outcome {
    /// The word that is stored.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Shown => "shown",
            Self::Told => "told",
            Self::Sent => "sent",
            Self::Not(why) => why.code(),
        }
    }

    /// The name of the command that notes it.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Waiting => "reports.try_delivery",
            Self::Shown | Self::Told | Self::Sent => "reports.deliver",
            Self::Not(_) => "reports.not_delivered",
        }
    }

    /// The one of a stored word.
    #[must_use]
    pub fn of_code(code: &str) -> Option<Self> {
        let delivered = [Self::Waiting, Self::Shown, Self::Told, Self::Sent];
        let not = Undelivered::ALL.iter().map(|why| Self::Not(*why));
        delivered
            .into_iter()
            .chain(not)
            .find(|it| it.code() == code)
    }
}

/// The number of a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryId(pub i64);

/// A delivery on the page of its schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The schedule.
    pub schedule: ScheduleId,
    /// The login of the account or the name of the destination.
    pub to: String,
    /// What became of it.
    pub outcome: Outcome,
    /// When that was, or when it began to wait.
    pub at: Timestamp,
}

/// Whom a waiting result goes to, as they are now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recipient {
    /// An account, with its address when it gave one.
    Account {
        /// Its login.
        login: String,
        /// Its number.
        id: StaffId,
        /// Its address.
        email: Option<String>,
    },
    /// A destination.
    Destination(DestinationFields),
}

/// A result that waits for its delivery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The delivery.
    pub id: DeliveryId,
    /// The report.
    pub report_id: i64,
    /// The result.
    pub result: ResultId,
    /// The account of the schedule.
    pub from: StaffId,
    /// Its login.
    pub login: String,
    /// Whom it goes to.
    pub to: Recipient,
    /// Since when it waits.
    pub since: Timestamp,
    /// When it was last tried.
    pub tried: Option<Timestamp>,
}

impl Pending {
    /// Whether it is time to try it, at first or again.
    #[must_use]
    pub fn due(&self, now: Timestamp) -> bool {
        self.tried
            .is_none_or(|tried| now < tried || tried + BETWEEN.minutes() <= now)
    }

    /// What it is after a message that did not go: tried again for a day.
    #[must_use]
    pub fn after_failure(&self, now: Timestamp) -> Outcome {
        if self.since + TRIED.hours() <= now {
            Outcome::Not(Undelivered::Mail)
        } else {
            Outcome::Waiting
        }
    }
}

/// What the server notes of a delivery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteDelivery {
    /// The delivery.
    pub id: DeliveryId,
    /// The report.
    pub report_id: i64,
    /// Whom it is to, in words.
    pub to: String,
    /// What becomes of it. Before a message leaves, that it waits.
    pub outcome: Outcome,
    /// When.
    pub at: Timestamp,
    /// The names of the personal fields that go with it.
    pub personal: Vec<String>,
}

/// What is written about where the results go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeliveryCommand {
    /// `reports.deliver`, `reports.not_delivered`, `reports.try_delivery`: what the server did
    /// of the delivery of a result.
    Note(NoteDelivery),
    /// A change to the destinations of the results.
    Change(StaffId, DestinationChange),
    /// `reports.own_address`: the address an account gives for the results sent to it.
    Address(StaffId, Option<String>),
}

impl DeliveryCommand {
    /// The permission to submit it: who runs reports sends and says its own address, and the
    /// destinations are the administrator's.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Note(_) | Self::Address(..) => Permission::RunReports,
            Self::Change(..) => Permission::System,
        }
    }

    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Note(note) => note.outcome.kind(),
            Self::Change(_, change) => change.kind(),
            Self::Address(..) => "reports.own_address",
        }
    }

    /// The permission it needs: where the results of the library go is a matter of the
    /// system; the rest is of who runs reports.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Note(_) | Self::Address(..) => Permission::RunReports,
            Self::Change(..) => Permission::System,
        }
    }
}

/// A result sent to an account, on its own page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentToMe {
    /// The report.
    pub report_id: i64,
    /// Its title.
    pub title: String,
    /// The result, with how many lines it has only while it opens for the account.
    pub result: KeptResult,
}

/// A file in a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailFile {
    /// Its name.
    pub name: String,
    /// Its media type.
    pub media_type: &'static str,
    /// What it holds.
    pub bytes: Vec<u8>,
}

/// A message with a result, or with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportMessage {
    /// The address it goes to.
    pub to: String,
    /// Its subject.
    pub subject: String,
    /// Its text.
    pub body: String,
    /// The result, for one without anything personal or a destination marked for it.
    pub file: Option<MailFile>,
}

/// The library's mail server for results.
pub trait ReportMail: Send + Sync {
    /// Sends one message.
    ///
    /// Koha: `runreport.pl` (`Koha::Email`)
    ///
    /// # Errors
    /// When an address does not read, or the server refuses or cannot be reached.
    fn send_report(&self, message: &ReportMessage) -> Result<(), MailNowError>;
}

/// Who gets the results of the schedules, and what became of each.
pub trait ReportDeliveries: Send + Sync {
    /// The destinations of the institution, by name.
    ///
    /// # Errors
    /// On a storage failure.
    fn destinations(&self) -> Result<Vec<Destination>, ReportError>;

    /// Makes a change for an administrator.
    ///
    /// # Errors
    /// [`PreviewError::Told`] when the name is taken or there are as many as there can be, and
    /// a refusal when it is gone or the account is no administrator.
    fn change_destination(
        &self,
        by: StaffId,
        change: DestinationChange,
    ) -> Result<(), PreviewError>;

    /// The accounts that can be named for the results of a report this account runs: all that
    /// run reports, for one of the institution, or only itself.
    ///
    /// # Errors
    /// On a storage failure.
    fn delivery_accounts(
        &self,
        operator: StaffId,
        report: i64,
    ) -> Result<Vec<(StaffId, String)>, ReportError>;

    /// What became of the last result of each schedule of a report that this account sees.
    ///
    /// # Errors
    /// On a storage failure.
    fn deliveries(&self, operator: StaffId, report: i64) -> Result<Vec<Delivery>, ReportError>;

    /// Every result that waits for its delivery.
    ///
    /// # Errors
    /// On a storage failure.
    fn pending_deliveries(&self) -> Result<Vec<Pending>, ReportError>;

    /// Notes what becomes of a delivery. `false` when it no longer waits.
    ///
    /// # Errors
    /// On a storage failure.
    fn note_delivery(&self, note: NoteDelivery) -> Result<bool, ReportError>;

    /// The results sent to an account that are kept today, the newest first.
    ///
    /// # Errors
    /// On a storage failure.
    fn sent_to(&self, account: StaffId, today: Date) -> Result<Vec<SentToMe>, ReportError>;

    /// The address an account gave for its results.
    ///
    /// # Errors
    /// On a storage failure.
    fn report_address(&self, account: StaffId) -> Result<Option<String>, ReportError>;

    /// Sets that address, or takes it away.
    ///
    /// # Errors
    /// A refusal when the account no longer runs reports, or a storage failure.
    fn set_report_address(
        &self,
        account: StaffId,
        address: Option<String>,
    ) -> Result<(), PreviewError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn waiting(tried: Option<&str>) -> Pending {
        Pending {
            id: DeliveryId(1),
            report_id: 1,
            result: ResultId(1),
            from: StaffId(1),
            login: "east".to_owned(),
            to: Recipient::Destination(
                DestinationFields::typed("Office", "office@example.org", false).unwrap(),
            ),
            since: at("2024-03-15T06:30:00Z"),
            tried: tried.map(at),
        }
    }

    #[test]
    fn a_message_is_tried_every_quarter_of_an_hour_for_a_day() {
        assert!(waiting(None).due(at("2024-03-15T06:30:00Z")));
        let again = waiting(Some("2024-03-15T06:30:00Z"));
        assert!(!again.due(at("2024-03-15T06:44:59Z")));
        assert!(again.due(at("2024-03-15T06:45:00Z")));
        // A clock that was set back does not hold it.
        assert!(again.due(at("2024-03-15T06:00:00Z")));
        let after = |now| again.after_failure(at(now));
        assert_eq!(after("2024-03-16T06:29:59Z"), Outcome::Waiting);
        let given_up = Outcome::Not(Undelivered::Mail);
        assert_eq!(after("2024-03-16T06:30:00Z"), given_up);
    }

    #[test]
    fn what_became_of_a_delivery_is_read_from_its_word() {
        let mut words = std::collections::BTreeSet::new();
        for outcome in [
            Outcome::Waiting,
            Outcome::Shown,
            Outcome::Told,
            Outcome::Sent,
        ]
        .into_iter()
        .chain(Undelivered::ALL.iter().map(|why| Outcome::Not(*why)))
        {
            assert_eq!(Outcome::of_code(outcome.code()), Some(outcome));
            assert!(words.insert(outcome.code()));
        }
        assert_eq!(Outcome::of_code("elsewhere"), None);
    }

    #[test]
    fn a_destination_has_a_name_and_an_address() {
        let typed = |name, email| DestinationFields::typed(name, email, true);
        let read = typed(" School ", " office@example.org ").unwrap();
        assert_eq!(
            (&*read.name, &*read.email),
            ("School", "office@example.org")
        );
        for (name, email) in [
            ("", "office@example.org"),
            ("School", ""),
            ("School", "office"),
            ("School\nBcc: x", "office@example.org"),
            ("School", "office@example.org\r\nBcc: x@example.org"),
        ] {
            assert_eq!(typed(name, email), None, "{name} {email}");
        }
        let wide = "n".repeat(81);
        assert_eq!(typed(&wide, "office@example.org"), None);
        let long = format!("{}@example.org", "a".repeat(250));
        assert_eq!(typed("School", &long), None);
    }

    #[test]
    fn a_schedule_names_each_once_up_to_the_limit() {
        let accounts = |numbers: std::ops::Range<i64>| Recipients {
            accounts: numbers.map(StaffId).collect(),
            ..Recipients::default()
        };
        assert!(accounts(0..10).fit());
        assert!(!accounts(0..11).fit());
        let twice = Recipients {
            destinations: vec![DestinationId(1), DestinationId(1)],
            ..Recipients::default()
        };
        assert!(!twice.fit());
    }
}
