// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of the notices a library writes in place of the built-in ones, with
//! placeholders filled in when the notice goes out (docs/specs/circulation/notices.md,
//! items 34 to 37).

use serde::{Deserialize, Serialize};

use crate::booking_notices::BookingNotice;
use crate::interlibrary_notices::RequestNotice;
use crate::notice::NoticeLevel;
use crate::suggestion::SuggestionDecision;
use crate::work_notices::WorkNotice;

/// Most characters of a subject.
pub const MAX_SUBJECT: usize = 200;

/// Most characters of a body.
pub const MAX_BODY: usize = 8_000;

/// Most characters of a short text for the phone: three SMS of 160
/// (docs/specs/circulation/message-preferences.md, item 23).
pub const MAX_SHORT: usize = 480;

/// Which notice a text is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum NoticeTextKind {
    /// An overdue notice of this level (Koha: `ODUE`, `ODUE2`, `ODUE3`).
    Overdue(NoticeLevel),
    /// A hold waiting to be picked up (Koha: `HOLD`).
    Hold,
    /// Loans due soon (Koha: `PREDUE`, `PREDUEDGST`).
    Advance,
    /// Loans due today (Koha: `DUE`, `DUEDGST`).
    Due,
    /// The result of the automatic renewals (Koha: `AUTO_RENEWALS`, `AUTO_RENEWALS_DGST`).
    AutoRenewal,
    /// Items checked out (Koha: `CHECKOUT`).
    Checkout,
    /// Items checked in (Koha: `CHECKIN`).
    Checkin,
    /// The library's decision on a purchase suggestion (Koha: `ACCEPTED`, `REJECTED`,
    /// `ORDERED`, `AVAILABLE` of the `suggestions` module;
    /// docs/specs/acquisitions/suggestions.md, item 24).
    Suggestion(SuggestionDecision),
    /// A claim of late or missing serial issues sent to a vendor (Koha: `CLAIMISSUES` of
    /// the `claimissues` module; docs/specs/serials/late-issues.md, item 19).
    Claim,
    /// A new issue of a subscription a patron asked to be told about (Koha: `SERIAL_ALERT`
    /// of the `serial` module; docs/specs/serials/history-and-alerts.md, item 27).
    SerialAlert,
    /// A basket's order sent to its vendor (Koha: `ACQORDER` of the `orderacquisition`
    /// module; docs/specs/acquisitions/orders.md, item 8).
    Order,
    /// A claim of late order lines sent to a vendor (Koha: `ACQCLAIM` of the
    /// `claimacquisition` module; docs/specs/acquisitions/late-orders.md, item 12).
    OrderClaim,
    /// The patron's enrolment is about to end (Koha: `MEMBERSHIP_EXPIRY` of the `members`
    /// module; docs/specs/circulation/expiry-notices.md, item 7).
    EnrolmentEnding,
    /// The patron renewed their own enrolment (Koha: `MEMBERSHIP_RENEWED` of the `members`
    /// module; docs/specs/circulation/self-renewal.md, item 13).
    EnrolmentRenewed,
    /// The library cancelled the patron's hold and gave a reason (Koha: `HOLD_CANCELLATION`
    /// of the `reserves` module; docs/specs/circulation/holds.md, item 24).
    HoldCancelled,
    /// A hold still waits for pickup and its last day comes (Koha: `HOLD_REMINDER` of the
    /// `reserves` module; docs/specs/circulation/hold-reminder.md, item 7).
    HoldReminder,
    /// A new patron's account exists (Koha: `WELCOME` of the `members` module;
    /// docs/specs/circulation/account-messages.md, item 3).
    Welcome,
    /// The password of a patron's account changed (Koha: `PASSWORD_CHANGE` of the
    /// `members` module; account-messages.md, item 4).
    PasswordChange,
    /// A payment was recorded (Koha: `ACCOUNT_PAYMENT` of the `circulation` module;
    /// account-messages.md, item 5).
    Payment,
    /// A write-off was recorded (Koha: `ACCOUNT_WRITEOFF` of the `circulation` module;
    /// account-messages.md, item 5).
    Writeoff,
    /// A loan was renewed (Koha: `RENEWAL` of the `circulation` module;
    /// docs/specs/circulation/renewal-and-hold-placed-notices.md, item 2). `RENEWAL` is
    /// here the result of the automatic renewals, Koha's `AUTO_RENEWALS`.
    Renewed,
    /// A hold was placed, to its patron (Koha: `HOLDPLACED_PATRON` of the `reserves`
    /// module; renewal-and-hold-placed-notices.md, item 4).
    HoldPlaced,
    /// A hold was placed, to the patron's branch (Koha: `HOLDPLACED` of the `reserves`
    /// module; renewal-and-hold-placed-notices.md, item 5).
    HoldPlacedToLibrary,
    /// A patron wrote a note about a loan, to the branch it was made at (Koha:
    /// `CHECKOUT_NOTE` of the `circulation` module;
    /// docs/specs/circulation/loan-notes.md, item 9).
    LoanNote,
    /// A message about a request between libraries (Koha: the `ill` module;
    /// docs/specs/circulation/interlibrary-loan.md, item 58).
    Request(RequestNotice),
    /// A partner library is asked for a book or a copy (Koha: `ILL_PARTNER_REQ` of the `ill`
    /// module; interlibrary-loan.md, item 71).
    PartnerRequest,
    /// A loan was asked back and is due sooner, to whoever has it (Koha:
    /// `RETURN_RECALLED_ITEM` of the `circulation` module; docs/specs/circulation/recall.md,
    /// item 28).
    AskedBack,
    /// A message about a booking (Koha: the `bookings` module;
    /// docs/specs/circulation/bookings.md, section 6).
    Booking(BookingNotice),
    /// A message to who sent a work to the repository
    /// (docs/specs/repository/academic-output.md, item 21).
    Work(WorkNotice),
}

impl NoticeTextKind {
    /// Every kind, in the order the screen shows them.
    pub const ALL: [Self; 49] = [
        Self::Checkout,
        Self::Renewed,
        Self::AskedBack,
        Self::LoanNote,
        Self::Checkin,
        Self::Advance,
        Self::Due,
        Self::AutoRenewal,
        Self::Overdue(NoticeLevel::First),
        Self::Overdue(NoticeLevel::Second),
        Self::Overdue(NoticeLevel::Third),
        Self::Hold,
        Self::HoldPlaced,
        Self::HoldPlacedToLibrary,
        Self::HoldCancelled,
        Self::HoldReminder,
        Self::Booking(BookingNotice::Made),
        Self::Booking(BookingNotice::Changed),
        Self::Booking(BookingNotice::Cancelled),
        Self::EnrolmentEnding,
        Self::EnrolmentRenewed,
        Self::Welcome,
        Self::PasswordChange,
        Self::Payment,
        Self::Writeoff,
        Self::Suggestion(SuggestionDecision::Accepted),
        Self::Suggestion(SuggestionDecision::Rejected),
        Self::Suggestion(SuggestionDecision::Ordered),
        Self::Suggestion(SuggestionDecision::Available),
        Self::Claim,
        Self::SerialAlert,
        Self::Order,
        Self::OrderClaim,
        Self::Request(RequestNotice::Arrived),
        Self::Request(RequestNotice::Unavailable),
        Self::Request(RequestNotice::News),
        Self::Request(RequestNotice::GivenUp),
        Self::Request(RequestNotice::NoteChanged),
        Self::PartnerRequest,
        Self::Work(WorkNotice::Received),
        Self::Work(WorkNotice::ToCorrect),
        Self::Work(WorkNotice::Approved),
        Self::Work(WorkNotice::Refused),
        Self::Work(WorkNotice::Opened),
        Self::Request(RequestNotice::CopyAsked),
        Self::Request(RequestNotice::CopyApproved),
        Self::Request(RequestNotice::CopyBeingMade),
        Self::Request(RequestNotice::CopyReady),
        Self::Request(RequestNotice::CopyNotMade),
    ];

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Overdue(NoticeLevel::First) => "overdue-1",
            Self::Overdue(NoticeLevel::Second) => "overdue-2",
            Self::Overdue(NoticeLevel::Third) => "overdue-3",
            Self::Hold => "hold-ready",
            Self::Advance => "due-soon",
            Self::Due => "due-today",
            Self::AutoRenewal => "automatic-renewal",
            Self::Checkout => "checkout",
            Self::Checkin => "return",
            Self::Suggestion(SuggestionDecision::Accepted) => "suggestion-accepted",
            Self::Suggestion(SuggestionDecision::Rejected) => "suggestion-rejected",
            Self::Suggestion(SuggestionDecision::Ordered) => "suggestion-ordered",
            Self::Suggestion(SuggestionDecision::Available) => "suggestion-available",
            Self::Claim => "issue-claim",
            Self::SerialAlert => "issue-arrived",
            Self::Order => "order",
            Self::OrderClaim => "order-claim",
            Self::EnrolmentEnding => "enrolment-ending",
            Self::EnrolmentRenewed => "enrolment-renewed",
            Self::HoldCancelled => "hold-cancelled",
            Self::HoldReminder => "hold-reminder",
            Self::Welcome => "welcome",
            Self::PasswordChange => "password-change",
            Self::Payment => "payment",
            Self::Writeoff => "write-off",
            Self::Renewed => "renewal",
            Self::AskedBack => "asked-back",
            Self::Booking(BookingNotice::Made) => "booking-made",
            Self::Booking(BookingNotice::Changed) => "booking-changed",
            Self::Booking(BookingNotice::Cancelled) => "booking-cancelled",
            Self::HoldPlaced => "hold-placed",
            Self::HoldPlacedToLibrary => "hold-placed-library",
            Self::LoanNote => "loan-note",
            Self::Request(RequestNotice::Arrived) => "request-arrived",
            Self::Request(RequestNotice::Unavailable) => "request-unavailable",
            Self::Request(RequestNotice::News) => "request-news",
            Self::Request(RequestNotice::GivenUp) => "request-given-up",
            Self::Request(RequestNotice::NoteChanged) => "request-note-changed",
            Self::PartnerRequest => "request-to-partner",
            Self::Work(WorkNotice::Received) => "work-received",
            Self::Work(WorkNotice::ToCorrect) => "work-to-correct",
            Self::Work(WorkNotice::Approved) => "work-approved",
            Self::Work(WorkNotice::Refused) => "work-refused",
            Self::Work(WorkNotice::Opened) => "work-opened",
            Self::Request(RequestNotice::CopyAsked) => "copy-asked",
            Self::Request(RequestNotice::CopyApproved) => "copy-approved",
            Self::Request(RequestNotice::CopyBeingMade) => "copy-being-made",
            Self::Request(RequestNotice::CopyReady) => "copy-ready",
            Self::Request(RequestNotice::CopyNotMade) => "copy-not-made",
        }
    }

    /// The name stored and sent by forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Overdue(NoticeLevel::First) => "OVERDUE1",
            Self::Overdue(NoticeLevel::Second) => "OVERDUE2",
            Self::Overdue(NoticeLevel::Third) => "OVERDUE3",
            Self::Hold => "HOLD",
            Self::Advance => "ADVANCE",
            Self::Due => "DUE",
            Self::AutoRenewal => "RENEWAL",
            Self::Checkout => "CHECKOUT",
            Self::Checkin => "CHECKIN",
            Self::Suggestion(SuggestionDecision::Accepted) => "SUGGESTION_ACCEPTED",
            Self::Suggestion(SuggestionDecision::Rejected) => "SUGGESTION_REJECTED",
            Self::Suggestion(SuggestionDecision::Ordered) => "SUGGESTION_ORDERED",
            Self::Suggestion(SuggestionDecision::Available) => "SUGGESTION_AVAILABLE",
            Self::Claim => "CLAIM",
            Self::SerialAlert => "SERIAL_ALERT",
            Self::Order => "ORDER",
            Self::OrderClaim => "ORDER_CLAIM",
            Self::EnrolmentEnding => "MEMBERSHIP_EXPIRY",
            Self::EnrolmentRenewed => "MEMBERSHIP_RENEWED",
            Self::HoldCancelled => "HOLD_CANCELLATION",
            Self::HoldReminder => "HOLD_REMINDER",
            Self::Welcome => "WELCOME",
            Self::PasswordChange => "PASSWORD_CHANGE",
            Self::Payment => "ACCOUNT_PAYMENT",
            Self::Writeoff => "ACCOUNT_WRITEOFF",
            Self::Renewed => "RENEWED",
            Self::AskedBack => "RETURN_RECALLED_ITEM",
            Self::HoldPlaced => "HOLDPLACED_PATRON",
            Self::HoldPlacedToLibrary => "HOLDPLACED",
            Self::LoanNote => "CHECKOUT_NOTE",
            Self::Request(notice) => notice.as_str(),
            Self::Booking(notice) => notice.as_str(),
            Self::PartnerRequest => "ILL_PARTNER_REQ",
            Self::Work(notice) => notice.as_str(),
        }
    }

    /// The number a report has for it, which a new kind never takes from another.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Checkout => 1,
            Self::Renewed => 2,
            Self::LoanNote => 3,
            Self::Checkin => 4,
            Self::Advance => 5,
            Self::Due => 6,
            Self::AutoRenewal => 7,
            Self::Overdue(NoticeLevel::First) => 8,
            Self::Overdue(NoticeLevel::Second) => 9,
            Self::Overdue(NoticeLevel::Third) => 10,
            Self::Hold => 11,
            Self::HoldPlaced => 12,
            Self::HoldPlacedToLibrary => 13,
            Self::HoldCancelled => 14,
            Self::HoldReminder => 15,
            Self::EnrolmentEnding => 16,
            Self::Welcome => 17,
            Self::PasswordChange => 18,
            Self::Payment => 19,
            Self::Writeoff => 20,
            Self::Suggestion(SuggestionDecision::Accepted) => 21,
            Self::Suggestion(SuggestionDecision::Rejected) => 22,
            Self::Suggestion(SuggestionDecision::Ordered) => 23,
            Self::Suggestion(SuggestionDecision::Available) => 24,
            Self::Claim => 25,
            Self::SerialAlert => 26,
            Self::Order => 27,
            Self::OrderClaim => 28,
            Self::EnrolmentRenewed => 29,
            Self::Request(RequestNotice::Arrived) => 30,
            Self::Request(RequestNotice::Unavailable) => 31,
            Self::Request(RequestNotice::News) => 32,
            Self::Request(RequestNotice::GivenUp) => 33,
            Self::Request(RequestNotice::NoteChanged) => 34,
            Self::PartnerRequest => 35,
            Self::AskedBack => 36,
            Self::Booking(BookingNotice::Made) => 37,
            Self::Booking(BookingNotice::Changed) => 38,
            Self::Booking(BookingNotice::Cancelled) => 39,
            Self::Work(WorkNotice::Received) => 40,
            Self::Work(WorkNotice::ToCorrect) => 41,
            Self::Work(WorkNotice::Approved) => 42,
            Self::Work(WorkNotice::Refused) => 43,
            Self::Work(WorkNotice::Opened) => 44,
            Self::Request(RequestNotice::CopyAsked) => 45,
            Self::Request(RequestNotice::CopyApproved) => 46,
            Self::Request(RequestNotice::CopyBeingMade) => 47,
            Self::Request(RequestNotice::CopyReady) => 48,
            Self::Request(RequestNotice::CopyNotMade) => 49,
        }
    }

    /// Whether the message goes to a vendor or to a partner library, and so is no notice of a
    /// patron.
    #[must_use]
    pub const fn to_another(self) -> bool {
        matches!(
            self,
            Self::Claim | Self::Order | Self::OrderClaim | Self::PartnerRequest
        )
    }

    /// The kind with this name, if any.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }

    /// The placeholders a text of this kind may use: `address`, `phone`, `email` and `site` are
    /// those of the branch in `library`.
    #[must_use]
    pub const fn placeholders(self) -> &'static [&'static str] {
        match self {
            Self::Overdue(_)
            | Self::Advance
            | Self::Due
            | Self::AutoRenewal
            | Self::Checkout
            | Self::Renewed
            | Self::AskedBack
            | Self::Checkin => &[
                "name", "library", "address", "phone", "email", "site", "items",
            ],
            Self::Hold | Self::HoldReminder => &[
                "name", "library", "address", "phone", "email", "site", "items", "date",
            ],
            Self::Suggestion(SuggestionDecision::Ordered | SuggestionDecision::Available) => &[
                "name", "library", "address", "phone", "email", "site", "title", "author",
                "reason", "hold",
            ],
            Self::Suggestion(_) => &[
                "name", "library", "address", "phone", "email", "site", "title", "author", "reason",
            ],
            Self::Claim => &["vendor", "contact", "issues"],
            Self::SerialAlert => &[
                "name",
                "library",
                "address",
                "phone",
                "email",
                "site",
                "title",
                "issue",
                "published",
                "branch",
            ],
            Self::Order => &["vendor", "contact", "basket", "lines"],
            Self::OrderClaim => &["vendor", "contact", "lines"],
            Self::EnrolmentEnding | Self::EnrolmentRenewed => &[
                "name", "library", "address", "phone", "email", "site", "date",
            ],
            Self::HoldCancelled => &[
                "name", "library", "address", "phone", "email", "site", "title", "reason",
            ],
            Self::Booking(BookingNotice::Made | BookingNotice::Changed) => &[
                "name", "library", "address", "phone", "email", "site", "title", "first", "last",
            ],
            Self::Booking(BookingNotice::Cancelled) => &[
                "name", "library", "address", "phone", "email", "site", "title", "first", "last",
                "reason",
            ],
            Self::Welcome => &[
                "name", "library", "address", "phone", "email", "site", "card",
            ],
            Self::PasswordChange => &["name", "library", "address", "phone", "email", "site"],
            Self::Payment | Self::Writeoff => &[
                "name", "library", "address", "phone", "email", "site", "amount", "lines",
            ],
            Self::HoldPlaced | Self::Work(WorkNotice::Received | WorkNotice::Opened) => &[
                "name", "library", "address", "phone", "email", "site", "title",
            ],
            Self::HoldPlacedToLibrary => &[
                "name", "library", "address", "phone", "email", "site", "title", "pickup", "card",
            ],
            Self::LoanNote => &[
                "name", "library", "address", "phone", "email", "site", "title", "barcode", "note",
            ],
            Self::Request(notice) => of_a_request(notice),
            Self::Work(WorkNotice::ToCorrect | WorkNotice::Refused) => &[
                "name", "library", "address", "phone", "email", "site", "title", "message",
            ],
            Self::Work(WorkNotice::Approved) => &[
                "name", "library", "address", "phone", "email", "site", "title", "message", "date",
            ],
            // Never who asked (item 71).
            Self::PartnerRequest => &[
                "library", "address", "phone", "email", "site", "number", "kind", "work", "date",
            ],
        }
    }

    /// Whether the message goes to a branch of the library and not to the patron: a failure
    /// says nothing about the patron's own address.
    #[must_use]
    pub const fn to_library(self) -> bool {
        match self {
            Self::Request(notice) => notice.to_library(),
            _ => matches!(self, Self::HoldPlacedToLibrary | Self::LoanNote),
        }
    }

    /// Whether the message goes to a patron, who may read another language than the
    /// library's (docs/specs/circulation/notice-language.md, item 2), and not to a branch
    /// nor to a vendor.
    #[must_use]
    pub const fn to_patron(self) -> bool {
        !self.to_library() && !self.to_another()
    }

    /// Whether a branch may have a text of its own for it: what goes to a patron or to a
    /// branch, and not to a vendor (docs/specs/circulation/notices.md, item 56). What a branch
    /// asks of a partner library is signed by it.
    #[must_use]
    pub const fn of_a_branch(self) -> bool {
        self.to_patron() || self.to_library() || matches!(self, Self::PartnerRequest)
    }

    /// The placeholders of [`Self::placeholders`] that a notice of this kind may have no
    /// value for (docs/specs/circulation/notices.md, item 54): what a suggestion or an
    /// issue left out, and the contact's name of a vendor.
    #[must_use]
    pub const fn may_be_missing(self) -> &'static [&'static str] {
        match self {
            Self::Suggestion(SuggestionDecision::Ordered | SuggestionDecision::Available) => {
                &["author", "reason", "hold"]
            }
            Self::Suggestion(_) => &["author", "reason"],
            Self::SerialAlert => &["published"],
            Self::Request(RequestNotice::NoteChanged) => &["author", "note"],
            // A copy on paper is in no file.
            Self::Request(RequestNotice::CopyReady) => &["author", "files"],
            Self::Request(_) => &["author"],
            Self::Claim | Self::Order | Self::OrderClaim => &["contact"],
            Self::PartnerRequest => &["date"],
            Self::Booking(BookingNotice::Cancelled) => &["reason"],
            Self::Work(WorkNotice::Approved) => &["message", "date"],
            Self::Overdue(_)
            | Self::Hold
            | Self::HoldReminder
            | Self::EnrolmentEnding
            | Self::EnrolmentRenewed
            | Self::Welcome
            | Self::PasswordChange
            | Self::Payment
            | Self::Writeoff
            | Self::Advance
            | Self::Due
            | Self::AutoRenewal
            | Self::Checkout
            | Self::Checkin
            | Self::Renewed
            | Self::AskedBack
            | Self::HoldPlaced
            | Self::HoldPlacedToLibrary
            | Self::LoanNote
            | Self::HoldCancelled
            | Self::Booking(BookingNotice::Made | BookingNotice::Changed)
            | Self::Work(_) => &[],
        }
    }

    /// Whether the notice may also be printed, for a patron without an e-mail address or a
    /// level that asks for paper (docs/specs/circulation/notices.md, items 18 and 24;
    /// hold-reminder.md, item 6; expiry-notices.md, item 6; self-renewal.md, item 14).
    #[must_use]
    pub const fn may_be_printed(self) -> bool {
        matches!(
            self,
            Self::Overdue(_)
                | Self::Hold
                | Self::HoldReminder
                | Self::EnrolmentEnding
                | Self::EnrolmentRenewed
        )
    }

    /// Whether the notice also goes to patrons' phones, so it has a short text
    /// (docs/specs/circulation/message-preferences.md, item 23): claims and orders go to a
    /// vendor's e-mail only, as do a cancelled hold, a hold placed, as in Koha, the
    /// messages about the account (account-messages.md, item 2) and those to who sent a work.
    #[must_use]
    pub const fn has_short_text(self) -> bool {
        !matches!(
            self,
            Self::Claim
                | Self::Order
                | Self::OrderClaim
                | Self::PartnerRequest
                | Self::Welcome
                | Self::PasswordChange
                | Self::Payment
                | Self::Writeoff
                | Self::HoldPlaced
                | Self::HoldPlacedToLibrary
                | Self::LoanNote
                | Self::Request(RequestNotice::GivenUp | RequestNotice::NoteChanged)
                | Self::Work(_)
                | Self::HoldCancelled
                | Self::Booking(_)
        )
    }

    /// Whether the notice goes only once the library has saved its text, even one equal to
    /// the text offered: Koha ships no letter for a cancelled hold, and sends nothing until
    /// the library writes one (docs/specs/circulation/holds.md, item 24b).
    #[must_use]
    pub const fn waits_for_library_text(self) -> bool {
        matches!(self, Self::HoldCancelled)
    }
}

/// The placeholders of a text about a request between libraries or for a copy.
const fn of_a_request(notice: RequestNotice) -> &'static [&'static str] {
    match notice {
        RequestNotice::Arrived
        | RequestNotice::CopyAsked
        | RequestNotice::CopyApproved
        | RequestNotice::CopyBeingMade => &[
            "name", "library", "address", "phone", "email", "site", "number", "title", "author",
        ],
        RequestNotice::Unavailable | RequestNotice::CopyNotMade => &[
            "name", "library", "address", "phone", "email", "site", "number", "title", "author",
            "reason",
        ],
        RequestNotice::CopyReady => &[
            "name", "library", "address", "phone", "email", "site", "number", "title", "author",
            "files",
        ],
        RequestNotice::News => &[
            "name", "library", "address", "phone", "email", "site", "number", "title", "author",
            "message",
        ],
        // The library knows the patron by the card (item 65).
        RequestNotice::GivenUp => &[
            "library", "address", "phone", "email", "site", "number", "title", "author", "card",
        ],
        RequestNotice::NoteChanged => &[
            "library", "address", "phone", "email", "site", "number", "title", "author", "card",
            "note",
        ],
    }
}

/// A subject and a body, with placeholders such as `{name}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeText {
    /// The subject, one line.
    pub subject: String,
    /// The body.
    pub body: String,
}

/// Why a text is refused.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, thiserror::Error, Serialize, Deserialize,
)]
pub enum NoticeTextError {
    /// The subject or the body is empty.
    #[error("the subject and the body must not be empty")]
    Empty,
    /// The subject is longer than [`MAX_SUBJECT`] or the body than [`MAX_BODY`].
    #[error("the text is too long")]
    TooLong,
    /// The subject has more than one line.
    #[error("the subject is one line")]
    SubjectLines,
    /// The short text for the phone has more than one line.
    #[error("the text for the phone is one line")]
    ShortLines,
    /// A brace that does not hold a placeholder of the kind.
    #[error("unknown placeholder `{0}`")]
    UnknownPlaceholder(String),
}

/// The text with its ends trimmed, if every placeholder is one of the kind's.
///
/// # Errors
///
/// The first [`NoticeTextError`] found.
pub fn checked_text(
    kind: NoticeTextKind,
    text: &NoticeText,
) -> Result<NoticeText, NoticeTextError> {
    let text = checked_message(text)?;
    for part in [&text.subject, &text.body] {
        known_placeholders(kind, part)?;
    }
    Ok(text)
}

/// A message that goes as it is, with its ends trimmed: a brace in it is only a brace.
///
/// # Errors
///
/// The first [`NoticeTextError`] found.
pub fn checked_message(text: &NoticeText) -> Result<NoticeText, NoticeTextError> {
    let subject = text.subject.trim().to_owned();
    let body = text.body.trim().replace("\r\n", "\n");
    if subject.is_empty() || body.is_empty() {
        return Err(NoticeTextError::Empty);
    }
    if subject.chars().count() > MAX_SUBJECT || body.chars().count() > MAX_BODY {
        return Err(NoticeTextError::TooLong);
    }
    if subject.contains('\n') {
        return Err(NoticeTextError::SubjectLines);
    }
    Ok(NoticeText { subject, body })
}

/// The short text for the phone with its ends trimmed, if it is one line of at most
/// [`MAX_SHORT`] characters with the kind's placeholders
/// (docs/specs/circulation/message-preferences.md, item 23).
///
/// # Errors
///
/// The first [`NoticeTextError`] found.
pub fn checked_short_text(kind: NoticeTextKind, text: &str) -> Result<String, NoticeTextError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(NoticeTextError::Empty);
    }
    if text.chars().count() > MAX_SHORT {
        return Err(NoticeTextError::TooLong);
    }
    if text.contains(['\n', '\r']) {
        return Err(NoticeTextError::ShortLines);
    }
    known_placeholders(kind, text)?;
    Ok(text.to_owned())
}

/// Refuses the first brace in `part` that does not hold a placeholder of `kind`.
fn known_placeholders(kind: NoticeTextKind, part: &str) -> Result<(), NoticeTextError> {
    match pieces(part).find_map(|piece| match piece {
        Piece::Placeholder(name) if kind.placeholders().contains(&name) => None,
        Piece::Placeholder(name) => Some(format!("{{{name}}}")),
        Piece::Stray(rest) => Some(rest.chars().take(20).collect()),
        Piece::Text(_) => None,
    }) {
        Some(unknown) => Err(NoticeTextError::UnknownPlaceholder(unknown)),
        None => Ok(()),
    }
}

/// Whether `text` uses the placeholder `name`.
#[must_use]
pub fn uses(text: &str, name: &str) -> bool {
    pieces(text).any(|piece| matches!(piece, Piece::Placeholder(used) if used == name))
}

/// `text` with each `{name}` replaced by its value; anything else stays as written.
#[must_use]
pub fn fill(text: &str, values: &[(&str, &str)]) -> String {
    pieces(text)
        .map(|piece| match piece {
            Piece::Placeholder(name) => values
                .iter()
                .find(|(key, _)| *key == name)
                .map_or_else(|| format!("{{{name}}}"), |(_, value)| (*value).to_owned()),
            Piece::Text(text) | Piece::Stray(text) => text.to_owned(),
        })
        .collect()
}

/// `text` filled as by [`fill`], without the lines that are left with nothing to say: those
/// with placeholders, and none of them with a value.
#[must_use]
pub fn fill_lines(text: &str, values: &[(&str, &str)]) -> String {
    let says_nothing = |line: &str| {
        let mut used = pieces(line)
            .filter_map(|piece| match piece {
                Piece::Placeholder(name) => values.iter().find(|(key, _)| *key == name),
                Piece::Text(_) | Piece::Stray(_) => None,
            })
            .peekable();
        used.peek().is_some() && used.all(|(_, value)| value.trim().is_empty())
    };
    text.lines()
        .filter(|line| !says_nothing(line))
        .map(|line| fill(line, values))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A part of a text.
enum Piece<'a> {
    Text(&'a str),
    /// `{name}`, name in lowercase letters.
    Placeholder(&'a str),
    /// A brace that opens no placeholder, and what follows it.
    Stray(&'a str),
}

fn pieces(text: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let Some(open) = rest.find(['{', '}']) else {
            let piece = Piece::Text(rest);
            rest = "";
            return Some(piece);
        };
        if open > 0 {
            let (text, after) = rest.split_at(open);
            rest = after;
            return Some(Piece::Text(text));
        }
        let name = rest
            .strip_prefix('{')
            .and_then(|after| after.split_once('}'))
            .map(|(name, _)| name)
            .filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase()));
        if let Some(name) = name {
            rest = rest.get(name.len() + 2..).unwrap_or_default();
            Some(Piece::Placeholder(name))
        } else {
            let piece = Piece::Stray(rest);
            rest = "";
            Some(piece)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(subject: &str, body: &str) -> NoticeText {
        NoticeText {
            subject: subject.to_owned(),
            body: body.to_owned(),
        }
    }

    #[test]
    fn a_line_with_no_value_at_all_is_left_out() {
        let values = [
            ("library", "Central"),
            ("phone", ""),
            ("date", " "),
            ("site", "s"),
        ];
        for (text, filled) in [
            ("{library}\n{phone}\n\nEnd", "Central\n\nEnd"),
            ("Until {date}\n{phone} {site}", " s"),
            (
                "No placeholder\n{unknown}\n{",
                "No placeholder\n{unknown}\n{",
            ),
        ] {
            assert_eq!(fill_lines(text, &values), filled, "{text}");
        }
    }

    #[test]
    fn placeholders_are_filled_and_the_rest_stays() {
        assert_eq!(
            fill(
                "Dear {name},\n{items}\n{library}",
                &[
                    ("name", "Ana"),
                    ("items", "- A (1)"),
                    ("library", "Central")
                ]
            ),
            "Dear Ana,\n- A (1)\nCentral"
        );
        assert_eq!(fill("{date} ok", &[]), "{date} ok");
    }

    #[test]
    fn a_text_uses_only_the_placeholders_of_its_kind() {
        let overdue = NoticeTextKind::Overdue(NoticeLevel::First);
        assert_eq!(
            checked_text(
                overdue,
                &text(" Late at {library} ", "Dear {name},\r\n{items}")
            ),
            Ok(text("Late at {library}", "Dear {name},\n{items}"))
        );
        assert_eq!(
            checked_text(overdue, &text("Late", "until {date}")),
            Err(NoticeTextError::UnknownPlaceholder("{date}".to_owned()))
        );
        assert!(checked_text(NoticeTextKind::Hold, &text("Waiting", "until {date}")).is_ok());
        let rejected = NoticeTextKind::Suggestion(SuggestionDecision::Rejected);
        assert!(checked_text(rejected, &text("{title}", "{author}: {reason}")).is_ok());
        assert!(
            checked_text(
                NoticeTextKind::Claim,
                &text("{vendor}", "{contact}\n{issues}")
            )
            .is_ok()
        );
        assert_eq!(
            checked_text(NoticeTextKind::Claim, &text("Claim", "{name}")),
            Err(NoticeTextError::UnknownPlaceholder("{name}".to_owned()))
        );
        assert!(
            checked_text(
                NoticeTextKind::SerialAlert,
                &text(
                    "{title}",
                    "{name}, {issue} ({published}) at {branch}, {library}"
                )
            )
            .is_ok()
        );
        assert_eq!(
            checked_text(NoticeTextKind::SerialAlert, &text("New", "{items}")),
            Err(NoticeTextError::UnknownPlaceholder("{items}".to_owned()))
        );
        assert_eq!(
            checked_text(rejected, &text("No", "{items}")),
            Err(NoticeTextError::UnknownPlaceholder("{items}".to_owned()))
        );
        assert_eq!(
            checked_text(overdue, &text("Late", "Dear {Name}")),
            Err(NoticeTextError::UnknownPlaceholder("{Name}".to_owned()))
        );
        assert_eq!(
            checked_text(overdue, &text("Late", "a } b")),
            Err(NoticeTextError::UnknownPlaceholder("} b".to_owned()))
        );
        assert_eq!(
            checked_text(overdue, &text("  ", "body")),
            Err(NoticeTextError::Empty)
        );
        assert_eq!(
            checked_text(overdue, &text("a\nb", "body")),
            Err(NoticeTextError::SubjectLines)
        );
        assert_eq!(
            checked_text(overdue, &text("a", &"x".repeat(MAX_BODY + 1))),
            Err(NoticeTextError::TooLong)
        );
    }

    #[test]
    fn what_may_be_missing_is_a_placeholder_of_the_kind() {
        for kind in NoticeTextKind::ALL {
            for name in kind.may_be_missing() {
                assert!(kind.placeholders().contains(name), "{kind:?} {name}");
            }
        }
        assert!(NoticeTextKind::Hold.may_be_missing().is_empty());
        assert!(NoticeTextKind::Hold.may_be_printed() && !NoticeTextKind::Due.may_be_printed());
        assert!(uses("Dear {name},", "name") && !uses("Dear name, {names}", "name"));
    }

    #[test]
    fn kinds_have_stable_names() {
        for kind in NoticeTextKind::ALL {
            assert_eq!(NoticeTextKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(NoticeTextKind::from_name("ODUE"), None);
        assert_eq!(
            NoticeTextKind::from_name("CLAIM"),
            Some(NoticeTextKind::Claim)
        );
        assert!(!NoticeTextKind::Claim.has_short_text());
        assert!(!NoticeTextKind::Order.has_short_text());
        assert!(NoticeTextKind::Hold.has_short_text());
        assert_eq!(
            NoticeTextKind::from_name("SERIAL_ALERT"),
            Some(NoticeTextKind::SerialAlert)
        );
        assert!(NoticeTextKind::SerialAlert.has_short_text());
    }

    #[test]
    fn a_short_text_is_one_line_with_the_kinds_placeholders() {
        let kind = NoticeTextKind::Checkout;
        assert_eq!(
            checked_short_text(kind, "  {library}: {items}  "),
            Ok("{library}: {items}".to_owned())
        );
        assert_eq!(
            checked_short_text(kind, "a\nb"),
            Err(NoticeTextError::ShortLines)
        );
        assert_eq!(
            checked_short_text(kind, &"a".repeat(MAX_SHORT + 1)),
            Err(NoticeTextError::TooLong)
        );
        assert_eq!(
            checked_short_text(kind, "até {date}"),
            Err(NoticeTextError::UnknownPlaceholder("{date}".to_owned()))
        );
        assert!(checked_short_text(NoticeTextKind::Hold, "até {date}").is_ok());
        assert_eq!(checked_short_text(kind, " "), Err(NoticeTextError::Empty));
    }
}
