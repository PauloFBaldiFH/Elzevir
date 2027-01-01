// SPDX-License-Identifier: GPL-3.0-or-later
//! The queue of notices as the sender reads it (docs/specs/circulation/notices.md).

use elzevir_domain::auto_renewal::AutoRenewal;
use elzevir_domain::booking::BookedPeriod;
use elzevir_domain::booking_notices::BookingNotice;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary_notices::RequestNotice;
use elzevir_domain::language::Language;
use elzevir_domain::notice::{NoticeLevel, Transport};
use elzevir_domain::notice_text::NoticeText;
use elzevir_domain::suggestion::SuggestionDecision;
use elzevir_domain::work_notices::WorkNotice;
use jiff::civil::Date;
use jiff::{SignedDuration, Zoned};
use serde::{Deserialize, Serialize};

use crate::account_messages::PaymentAbout;
use crate::notice_center::{DailyRun, NoticeAsk, NoticesPage};
use crate::registries::BranchContact;
use crate::staff::StaffId;

/// `notices.id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NoticeId(pub i64);

/// What became of a notice the sender tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeOutcome {
    /// The mail server took it.
    Sent,
    /// The mail server took it, for this many of the patron's guarantors too
    /// (docs/specs/circulation/guarantors.md, item 25).
    SentWithCopies(u32),
    /// It failed, in an entry written before the reason was recorded.
    Failed,
    /// It will not go out, and why.
    NotDelivered(NoticeFailure),
    /// It did not go this time, and waits for other tries
    /// (docs/specs/circulation/notices.md, item 21b).
    Postponed {
        /// The server's reply code, when it gave one.
        code: Option<u16>,
    },
}

/// The days a notice that is refused for now is tried again before it fails
/// (docs/specs/circulation/notices.md, item 21c; RFC 5321, section 4.5.4.1, asks for four or
/// five).
pub const DAYS_OF_TRIES: i64 = 5;

/// A notice that was refused for now at least once and still waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostponedNotice {
    /// The notice.
    pub notice: PendingNotice,
    /// When it was first refused.
    pub since: Zoned,
    /// Whether the channel took any other notice since then: what tells one full mailbox
    /// from a server that takes nothing.
    pub others_went: bool,
}

impl PostponedNotice {
    /// Whether one more refusal at `now` ends the tries: they lasted [`DAYS_OF_TRIES`], and
    /// the channel took other notices meanwhile. While it takes none the fault is not of this
    /// notice, which waits as the others do.
    #[must_use]
    pub fn is_given_up(&self, now: &Zoned) -> bool {
        self.others_went
            && now.duration_since(&self.since) >= SignedDuration::from_hours(24 * DAYS_OF_TRIES)
    }
}

/// Why a notice did not go out (docs/specs/circulation/notices.md, item 44).
///
/// Koha: `message_queue.failure_code`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeFailure {
    /// The address cannot be read (Koha: `INVALID_EMAIL`).
    BadAddress,
    /// The message could not be written.
    NotWritten,
    /// The mail server refused it for good (Koha: `SENDMAIL`).
    Refused {
        /// The server's reply code, when it gave one.
        code: Option<u16>,
    },
    /// The mail server refused the message for good, for a reason that is not the address.
    NotAccepted {
        /// The server's reply code.
        code: u16,
    },
    /// The library has no channel to the phone.
    NoChannel,
    /// Every channel to the phone refused it.
    NotTaken,
    /// It was refused for now at every try, for [`DAYS_OF_TRIES`].
    GaveUp {
        /// The last reply code, when there was one.
        code: Option<u16>,
    },
}

impl NoticeFailure {
    /// Whether the failure is about the patron's own address: it cannot be read, or the mail
    /// server says that nobody receives there (`550`, `551` and `553`, RFC 5321, section
    /// 4.2.3). Any other refusal may come from the library's side: its password, a message
    /// taken for spam, or a phone channel, which gives the same answer for its own key and
    /// for the number.
    #[must_use]
    pub const fn is_about_the_address(self) -> bool {
        matches!(
            self,
            Self::BadAddress
                | Self::Refused {
                    code: Some(550 | 551 | 553)
                }
        )
    }

    /// Whether the failure may be the library's own: its account, its channels or its text.
    /// Sent again after that is put right, the notice may go
    /// (docs/specs/circulation/notices.md, item 45a).
    #[must_use]
    pub const fn is_about_the_library(self) -> bool {
        !self.is_about_the_address() && !matches!(self, Self::GaveUp { .. })
    }
}

impl NoticeOutcome {
    /// Whether the notice failed because of the patron's own address
    /// ([`NoticeFailure::is_about_the_address`]).
    #[must_use]
    pub const fn is_about_the_address(self) -> bool {
        matches!(self, Self::NotDelivered(why) if why.is_about_the_address())
    }

    /// The status stored with the notice.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sent | Self::SentWithCopies(_) => "sent",
            Self::Failed | Self::NotDelivered(_) => "failed",
            Self::Postponed { .. } => "pending",
        }
    }

    /// To how many guarantors a notice that was sent went in copy; `None` for one that was
    /// not sent.
    #[must_use]
    pub const fn copies(self) -> Option<u32> {
        match self {
            Self::Sent => Some(0),
            Self::SentWithCopies(copies) => Some(copies),
            Self::Failed | Self::NotDelivered(_) | Self::Postponed { .. } => None,
        }
    }
}

/// One Item a notice lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeItem {
    /// The title of the Item's Instance.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// When it is or was due; `None` in a hold notice.
    pub due: Option<Zoned>,
    /// What the automatic renewal did, in a result notice.
    pub renewal: Option<AutoRenewal>,
    /// The desk of the branch where it waits, in a notice of a hold
    /// (docs/specs/circulation/branch-desks.md, item 15).
    pub desk: Option<String>,
}

/// The suggestion a decision notice is about, as it was when queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionAbout {
    /// The decision.
    pub decision: SuggestionDecision,
    /// The suggested title.
    pub title: String,
    /// Its author, when the reader gave one.
    pub author: Option<String>,
    /// The staff's reason, when they gave one.
    pub reason: Option<String>,
    /// What it says about the reader's hold on the title, when there is something to say.
    pub hold: Option<SuggestionHold>,
}

/// What the notice of a suggestion ordered or available says about the reader's hold
/// (docs/specs/acquisitions/suggestions.md, item 24a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionHold {
    /// The reader has none and may place one in the portal.
    Offered,
    /// The reader waits for the title already.
    Placed,
}

impl SuggestionHold {
    /// The stored name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Offered => "offered",
            Self::Placed => "placed",
        }
    }

    /// The value named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Offered, Self::Placed]
            .into_iter()
            .find(|hold| hold.as_str() == name)
    }
}

/// The serial issue an alert is about, as it was when queued
/// (docs/specs/serials/history-and-alerts.md, item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialIssueAbout {
    /// The subscription's title.
    pub title: String,
    /// The issue's number, as the list of issues reads it.
    pub issue: String,
    /// When the issue was published, when known.
    pub published: Option<Date>,
    /// The subscription's branch.
    pub branch: String,
}

/// The hold a cancellation notice is about, as it was when queued
/// (docs/specs/circulation/holds.md, item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelledHoldAbout {
    /// The title the hold was for.
    pub title: String,
    /// The library's reason, by its name.
    pub reason: String,
}

/// The booking a message is about, as it was then
/// (docs/specs/circulation/bookings.md, section 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingAbout {
    /// Which message.
    pub notice: BookingNotice,
    /// The title.
    pub title: String,
    /// When.
    pub period: BookedPeriod,
    /// Why the library cancelled it, when it said.
    pub reason: Option<String>,
}

/// The hold a message that it was placed is about, as it was then
/// (docs/specs/circulation/renewal-and-hold-placed-notices.md, items 4 to 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedHoldAbout {
    /// Whether the message goes to the patron's branch, and not to the patron.
    pub to_library: bool,
    /// The title the hold is for.
    pub title: String,
    /// The name of the pickup branch.
    pub pickup: String,
    /// The patron's card number, as it is now.
    pub card: String,
}

/// The patron's note about a loan, as the message to the branch says it
/// (docs/specs/circulation/loan-notes.md, item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanNoteAbout {
    /// The title of the Item's Instance.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// What the patron wrote.
    pub note: String,
}

/// The request between libraries a message is about, as it was then
/// (docs/specs/circulation/interlibrary-loan.md, item 58).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestAbout {
    /// Which message.
    pub notice: RequestNotice,
    /// The number of the request.
    pub number: i64,
    /// The title asked for.
    pub title: String,
    /// Its author; empty when nobody said.
    pub author: String,
    /// The reason, the news, or the patron's note; empty when the message has none.
    pub said: String,
    /// The patron's card number, as it is now.
    pub card: String,
}

/// The work sent to the repository a message is about, as it was then
/// (docs/specs/repository/academic-output.md, item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkAbout {
    /// Which message.
    pub notice: WorkNotice,
    /// Its title.
    pub title: String,
    /// What the library wrote to the author; empty when nothing.
    pub said: String,
    /// The day it opens to the public, while an embargo holds it.
    pub opens: Option<Date>,
}

/// What a notice is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeAbout {
    /// Items overdue, at this level.
    Overdue(NoticeLevel),
    /// A hold waiting to be picked up until this day.
    HoldWaiting(Date),
    /// Holds still waiting, until this day (docs/specs/circulation/hold-reminder.md).
    HoldReminder(Date),
    /// Loans due soon.
    Advance,
    /// Loans due today.
    Due,
    /// The result of the automatic renewals.
    AutoRenewal,
    /// Items checked out, with their due dates.
    Checkout,
    /// Items checked in.
    Checkin,
    /// The library's decision on a purchase suggestion
    /// (docs/specs/acquisitions/suggestions.md, item 24).
    Suggestion(SuggestionAbout),
    /// A new issue of a subscription the patron asked to be told about
    /// (docs/specs/serials/history-and-alerts.md, item 26).
    SerialIssue(SerialIssueAbout),
    /// The patron's enrolment ends on this day
    /// (docs/specs/circulation/expiry-notices.md).
    EnrolmentEnding(Date),
    /// The patron renewed their own enrolment, which now ends on this day
    /// (docs/specs/circulation/self-renewal.md, item 13).
    EnrolmentRenewed(Date),
    /// The library cancelled the patron's hold (docs/specs/circulation/holds.md, item 24).
    HoldCancelled(CancelledHoldAbout),
    /// The patron has a new account, with this card number
    /// (docs/specs/circulation/account-messages.md, item 3).
    Welcome(String),
    /// The password of the patron's account changed (account-messages.md, item 4).
    PasswordChange,
    /// A payment or a write-off was recorded (account-messages.md, item 5).
    Payment(PaymentAbout),
    /// Items renewed, with their new due dates
    /// (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 2).
    Renewed,
    /// Loans asked back, with their new due dates (docs/specs/circulation/recall.md, item 28).
    AskedBack,
    /// A hold was placed (renewal-and-hold-placed-notices.md, items 4 and 5).
    HoldPlaced(PlacedHoldAbout),
    /// A patron wrote a note about a loan (loan-notes.md, item 9).
    LoanNote(LoanNoteAbout),
    /// Something came of a request to another library
    /// (docs/specs/circulation/interlibrary-loan.md, item 58).
    Request(RequestAbout),
    /// Something came of a booking (docs/specs/circulation/bookings.md, section 6).
    Booking(BookingAbout),
    /// A work its author sent to the repository.
    Work(WorkAbout),
}

/// A notice waiting to go out, by e-mail or on paper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingNotice {
    /// The notice.
    pub id: NoticeId,
    /// The e-mail address or mobile number it goes to; `None` on paper.
    pub to: Option<String>,
    /// The e-mail addresses of the patron's guarantors, who get it in copy while the library
    /// chose so (docs/specs/circulation/guarantors.md, item 21).
    pub copies: Vec<String>,
    /// The patron's postal address, for a printed notice.
    pub address: Option<String>,
    /// The patron's name, first name first.
    pub name: String,
    /// The branch it comes from.
    pub library: String,
    /// How people reach that branch.
    pub contact: BranchContact,
    /// The branch's e-mail address, for replies.
    pub reply_to: Option<String>,
    /// What it is about.
    pub about: NoticeAbout,
    /// The Items, the first due first.
    pub items: Vec<NoticeItem>,
    /// How many Items the library's limit of printed lines left out of `items`
    /// (docs/specs/circulation/notices.md, item 33a).
    pub left_out: u64,
    /// The patron's Telegram chat for a notice to the phone, linked for its number
    /// (message-preferences.md, item 25).
    pub chat: Option<i64>,
    /// The library's text for this notice; `None` is the built-in one. A notice to the
    /// phone has its short text in `body` and an empty `subject`.
    pub text: Option<NoticeText>,
    /// The language the patron reads the library's messages in, while the library offers
    /// it; `None` is the library's (docs/specs/circulation/notice-language.md, items 1
    /// and 2).
    pub language: Option<Language>,
    /// The library's text for this notice written in `language`.
    pub translation: Option<NoticeText>,
}

impl PendingNotice {
    /// The language this notice goes in, from a library whose own is `own`; `text` becomes
    /// the library's text in it. What the library wrote only in its own language goes as it
    /// is, whole, because it may say what the built-in text does not
    /// (docs/specs/circulation/notice-language.md, item 3).
    ///
    /// Koha: `C4::Letters::GetPreparedLetter`, which takes the patron's language, else the
    /// letter `default`.
    pub fn choose_language(&mut self, own: Language) -> Language {
        let Some(theirs) = self.language.filter(|language| *language != own) else {
            return own;
        };
        if let Some(translation) = self.translation.take() {
            self.text = Some(translation);
            return theirs;
        }
        if self.text.is_some() { own } else { theirs }
    }
}

/// The overdue notices of a day that wait on paper at a branch because their patrons have no
/// e-mail address, to be told to the library (docs/specs/circulation/notices.md, item 33d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueReport {
    /// The branch.
    pub branch: BranchId,
    /// Its name.
    pub library: String,
    /// Its e-mail address.
    pub email: Option<String>,
    /// How many notices.
    pub notices: u64,
}

/// The Items on the hold shelf of a branch that passed to the next hold by themselves, to be
/// told to the library (docs/specs/circulation/holds.md, item 18b.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedOnReport {
    /// The branch that has the Items.
    pub branch: BranchId,
    /// Its name.
    pub library: String,
    /// Its e-mail address.
    pub email: Option<String>,
    /// How many Items.
    pub items: u64,
}

/// Reading the queue failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("notice queue unavailable: {0}")]
pub struct NoticeQueueError(pub String);

/// The queue of notices, for the sender and the print screen.
pub trait NoticeQueue: Send + Sync {
    /// The oldest e-mail notices still pending, at most `limit`.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pending_emails(&self, limit: usize) -> Result<Vec<PendingNotice>, NoticeQueueError>;

    /// The oldest notices by `transport` after `after` that wait and were not refused yet, at
    /// most `limit` (docs/specs/circulation/notices.md, item 21b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn fresh(
        &self,
        transport: Transport,
        after: NoticeId,
        limit: usize,
    ) -> Result<Vec<PendingNotice>, NoticeQueueError>;

    /// The same of those that were refused for now.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn postponed(
        &self,
        transport: Transport,
        after: NoticeId,
        limit: usize,
    ) -> Result<Vec<PostponedNotice>, NoticeQueueError>;

    /// How many times the staff sent `notice` again (docs/specs/circulation/notices.md,
    /// item 45).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn times_sent_again(&self, notice: NoticeId) -> Result<u64, NoticeQueueError>;

    /// The notices `ask` wants that failed since `since` for what may be the library's own fault
    /// ([`NoticeFailure::is_about_the_library`]) and still tell something true, the oldest first and at most `ask.per_page`, among the
    /// patrons `actor` sees (docs/specs/circulation/notices.md, item 45a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn failed_by_the_library(
        &self,
        actor: StaffId,
        ask: &NoticeAsk,
        since: Date,
    ) -> Result<Vec<NoticeId>, NoticeQueueError>;

    /// The oldest printed notices still pending, at most `limit`,
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pending_prints(
        &self,
        actor: StaffId,
        limit: usize,
    ) -> Result<Vec<PendingNotice>, NoticeQueueError>;

    /// The overdue notices of `today` still to be printed for want of an e-mail address, by
    /// branch, for the branches not told yet; none when the library chose not to be told
    /// (docs/specs/circulation/notices.md, items 33d and 33e).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn overdue_reports(&self, today: Date) -> Result<Vec<OverdueReport>, NoticeQueueError>;

    /// The Items that passed from an expired hold to the next one and that nobody read since,
    /// by the branch that has them, for the branches not told since the day it happened
    /// (docs/specs/circulation/holds.md, item 18b.6).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn passed_on_reports(&self) -> Result<Vec<PassedOnReport>, NoticeQueueError>;

    /// The oldest notices to a mobile number still pending, at most `limit`, each with the
    /// number in `to`, its Telegram chat, and the library's short text
    /// (message-preferences.md, items 20, 23 and 25).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn pending_mobiles(&self, limit: usize) -> Result<Vec<PendingNotice>, NoticeQueueError>;

    /// The first message the Telegram bot's next reading asks for; 0 before any
    /// (message-preferences.md, item 26).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn telegram_offset(&self) -> Result<i64, NoticeQueueError>;

    /// The notices of the patrons of record that `ask` wants, a page at a time, the newest
    /// first (docs/specs/circulation/notices.md, items 41 to 44),
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn center(&self, actor: StaffId, ask: &NoticeAsk) -> Result<NoticesPage, NoticeQueueError>;

    /// When each daily run of circulation last went through (docs/specs/circulation/notices.md,
    /// item 48).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn runs(&self) -> Result<Vec<DailyRun>, NoticeQueueError>;
}

/// A channel to the phone (docs/specs/circulation/message-preferences.md, item 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneChannel {
    /// `WhatsApp`, through the library's gateway.
    WhatsApp,
    /// SMS, through the library's provider.
    Sms,
    /// Telegram, through the library's bot.
    Telegram,
}

/// A channel to the phone and how much of a text it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneReach {
    /// The channel.
    pub channel: PhoneChannel,
    /// The most characters it takes, a longer text being cut; 0 takes any length.
    pub max_chars: usize,
}

/// Why a test message did not go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PhoneTestError {
    /// Every channel refused it.
    #[error("no channel took the message")]
    NotTaken,
    /// A channel could not be reached or was busy.
    #[error("a channel could not be reached")]
    Unreachable,
}

/// The library's channels to the phone, for the test message of the notices screen
/// (docs/specs/circulation/message-preferences.md, item 24).
pub trait PhoneTest: Send + Sync {
    /// Sends `text` to `number` by the first channel that takes it, and names that channel.
    ///
    /// # Errors
    ///
    /// When no channel takes it.
    fn send_test(
        &self,
        number: &elzevir_domain::mobile_number::MobileNumber,
        text: &str,
    ) -> Result<PhoneChannel, PhoneTestError>;

    /// The channels in the order a notice tries them, for the preview of a short text
    /// (docs/specs/circulation/notices.md, item 52).
    fn channels(&self) -> Vec<PhoneReach>;
}

/// Why a mail sent at once did not go.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the mail did not go: {0}")]
pub struct MailNowError(pub String);

/// The library's mail server, for a message that cannot wait for the notice queue: the
/// link of a password recovery (docs/specs/opac/patron-account.md, item 31).
pub trait MailNow: Send + Sync {
    /// Sends a plain text message to `to`.
    ///
    /// # Errors
    ///
    /// When the address does not read, or the server refuses or cannot be reached.
    fn send_now(&self, to: &str, subject: &str, body: &str) -> Result<(), MailNowError>;
}

/// A change the Telegram bot reads (docs/specs/circulation/message-preferences.md, item 26).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TelegramChange {
    /// The chat's owner shared their own contact: the chat goes to every patron with the
    /// number, in place of its earlier links.
    Link {
        /// The private chat.
        chat: i64,
        /// The number of the contact.
        number: elzevir_domain::mobile_number::MobileNumber,
    },
    /// `/stop`: the chat's links go.
    Unlink {
        /// The private chat.
        chat: i64,
    },
}
