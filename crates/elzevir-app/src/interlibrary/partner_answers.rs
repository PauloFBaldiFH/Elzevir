// SPDX-License-Identifier: GPL-3.0-or-later
//! What a partner library says by its own system of what it was asked for
//! (docs/specs/circulation/interlibrary-loan.md, section 16), in the words of the library.
//! Those of the standard are in `elzevir_sources::iso18626` (ADR 0040, item 8).

use elzevir_domain::interlibrary::Step;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::partner_told::Told;
use super::partners::PartnerId;

/// Most characters kept of the note of a partner (item 126).
pub const MAX_PARTNER_NOTE_CHARS: usize = 1_000;
/// Most characters of the label the book has there.
pub const MAX_LABEL_CHARS: usize = 100;
/// Most bytes of a message (item 124).
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Wrong numbers from an address that start the wait of the sign-in.
pub const MOST_WRONG: u32 = 30;
/// Most messages kept of a request.
pub const MAX_MESSAGES: u32 = 200;

/// Why a partner cannot, or cannot as it was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyNot {
    /// It has the book, which does not leave.
    StaysInside,
    /// It has the book, and does not lend it to other libraries.
    NotForLibraries,
    /// It does not have the book.
    NotHeld,
    /// It has the book, which is not on its shelf.
    NotOnShelf,
    /// Its rules do not allow it.
    Rules,
    /// The book is in no condition to travel.
    PoorCondition,
    /// It is being bound.
    AtBinder,
    /// It costs more than was said to be the most.
    Cost,
    /// It does not send by the courier asked for.
    Courier,
    /// It is in several volumes, and which one was not said.
    SeveralVolumes,
    /// It lends it on a condition.
    Condition,
    /// It cannot be lent now.
    NotNow,
    /// Nothing is as it was described.
    NotAsDescribed,
    /// It is on loan.
    OnLoan,
    /// It was ordered, and did not come yet.
    OnOrder,
    /// It cannot be there on the day.
    Day,
    /// It does not send in the way asked for.
    Delivery,
    /// It does not have the edition.
    Edition,
    /// It does not have the format.
    Format,
    /// It does not take the payment.
    Payment,
    /// It does not have the level of service.
    ServiceLevel,
    /// It does not do what was asked for.
    Service,
}

impl WhyNot {
    /// Every one.
    pub const ALL: [Self; 22] = [
        Self::StaysInside,
        Self::NotForLibraries,
        Self::NotHeld,
        Self::NotOnShelf,
        Self::Rules,
        Self::PoorCondition,
        Self::AtBinder,
        Self::Cost,
        Self::Courier,
        Self::SeveralVolumes,
        Self::Condition,
        Self::NotNow,
        Self::NotAsDescribed,
        Self::OnLoan,
        Self::OnOrder,
        Self::Day,
        Self::Delivery,
        Self::Edition,
        Self::Format,
        Self::Payment,
        Self::ServiceLevel,
        Self::Service,
    ];

    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StaysInside => "stays_inside",
            Self::NotForLibraries => "not_for_libraries",
            Self::NotHeld => "not_held",
            Self::NotOnShelf => "not_on_shelf",
            Self::Rules => "rules",
            Self::PoorCondition => "poor_condition",
            Self::AtBinder => "at_binder",
            Self::Cost => "cost",
            Self::Courier => "courier",
            Self::SeveralVolumes => "several_volumes",
            Self::Condition => "condition",
            Self::NotNow => "not_now",
            Self::NotAsDescribed => "not_as_described",
            Self::OnLoan => "on_loan",
            Self::OnOrder => "on_order",
            Self::Day => "day",
            Self::Delivery => "delivery",
            Self::Edition => "edition",
            Self::Format => "format",
            Self::Payment => "payment",
            Self::ServiceLevel => "service_level",
            Self::Service => "service",
        }
    }

    /// The one stored as `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|why| why.as_str() == name)
    }
}

/// What a partner says of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum News {
    /// It has the request, and decided nothing.
    HasRequest,
    /// It will send it.
    WillSend,
    /// The book was lent to us.
    Lent,
    /// The copy was sent.
    CopySent,
    /// It cannot.
    Cannot,
    /// It could, if it were asked in another way or later.
    AskAgain,
    /// It is no longer asked for it, as we wanted.
    CancelAgreed,
    /// It goes on with it, though we did not want it any more.
    CancelRefused,
    /// It wants the book back sooner.
    WantsBack,
    /// The book is late.
    Late,
    /// The request ended there.
    Completed,
    /// Anything else.
    Other,
}

impl News {
    /// Every one.
    pub const ALL: [Self; 12] = [
        Self::HasRequest,
        Self::WillSend,
        Self::Lent,
        Self::CopySent,
        Self::Cannot,
        Self::AskAgain,
        Self::CancelAgreed,
        Self::CancelRefused,
        Self::WantsBack,
        Self::Late,
        Self::Completed,
        Self::Other,
    ];

    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HasRequest => "has_request",
            Self::WillSend => "will_send",
            Self::Lent => "lent",
            Self::CopySent => "copy_sent",
            Self::Cannot => "cannot",
            Self::AskAgain => "ask_again",
            Self::CancelAgreed => "cancel_agreed",
            Self::CancelRefused => "cancel_refused",
            Self::WantsBack => "wants_back",
            Self::Late => "late",
            Self::Completed => "completed",
            Self::Other => "other",
        }
    }

    /// The one stored as `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|news| news.as_str() == name)
    }

    /// The step the staff would take on hearing it; `None` when nothing moves (item 125).
    #[must_use]
    pub const fn step(self) -> Option<Step> {
        match self {
            Self::WillSend | Self::Lent | Self::CopySent => Some(Step::PartnerAccepts),
            Self::Cannot | Self::AskAgain | Self::CancelAgreed => Some(Step::PartnerRefuses),
            Self::HasRequest
            | Self::CancelRefused
            | Self::WantsBack
            | Self::Late
            | Self::Completed
            | Self::Other => None,
        }
    }
}

/// A message of a partner about a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerSays {
    /// The number the request went by.
    pub number: String,
    /// The number the partner gave it; empty when it says none.
    pub reference: String,
    /// The moment of the message, as the partner wrote it: what tells one sent again.
    pub sent: String,
    /// What it says.
    pub news: News,
    /// Why, when it cannot.
    pub why: Option<WhyNot>,
    /// Its note.
    pub note: String,
    /// The day the book is due back.
    pub due: Option<Date>,
    /// The day it is expected here.
    pub expected: Option<Date>,
    /// The label the book has there.
    pub label: String,
}

/// A message as it is kept: with whom it is of, and the words of the library for its refusal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    /// The partner that was asked by the number of the message.
    pub partner: PartnerId,
    /// What it says.
    pub says: PartnerSays,
    /// Why it cannot, in the language of the library.
    pub reason: String,
    /// When it arrived.
    pub at: Zoned,
}

impl Heard {
    /// The kind recorded in `audit_log`.
    pub const KIND: &str = "interlibrary.partner_says";
}

/// Why a message is not kept, or not again. Nothing was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotKept {
    /// No request went by its number.
    #[error("no request went by this number")]
    Unknown,
    /// It had arrived before.
    #[error("it had arrived before")]
    Again,
    /// The request has as many as it keeps.
    #[error("the request has as many messages as it keeps")]
    Full,
}

/// What a message says, by who says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// The partner.
    Partner(News),
    /// This library (item 135).
    Us(Told),
}

/// A message of a partner, or to it, as the page of the request shows it (items 127 and 135).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageKept {
    /// Which one.
    pub id: MessageId,
    /// Which of the times a partner was asked it is about.
    pub position: i64,
    /// The name of the partner.
    pub partner: String,
    /// The day it arrived, or went.
    pub on: Date,
    /// What it says.
    pub said: Said,
    /// Why, when it cannot.
    pub why: Option<WhyNot>,
    /// Its note.
    pub note: String,
    /// The day the book is due back.
    pub due: Option<Date>,
    /// The day it is expected here.
    pub expected: Option<Date>,
    /// The label the book has there.
    pub label: String,
    /// Whether somebody of the staff said they saw it.
    pub seen: bool,
}

/// A message kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageId(pub i64);

/// Why a message could not be taken now; the partner may send it again.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the message could not be kept: {0}")]
pub struct NotTaken(pub String);

/// Port: what partners say by their systems.
pub trait PartnerAnswers: Send + Sync {
    /// Whether a partner has a system, so that an answer may arrive (item 123). Blocking.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    fn awaits_answers(&self) -> Result<bool, NotTaken>;

    /// Keeps what a partner `says` at `at`, and takes the step it is, all or nothing: the
    /// step taken, or why nothing was kept. `reason` is why it cannot, in the language of the
    /// library. Blocking.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    fn take(
        &self,
        says: PartnerSays,
        reason: String,
        at: Zoned,
    ) -> Result<Result<Option<Step>, NotKept>, NotTaken>;
}

/// What goes back to who sent a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The confirmation, as the standard writes it.
    pub document: String,
    /// Whether the message had the number of no request.
    pub wrong_number: bool,
}

/// Port: the address where the systems of the partners answer (item 123). The binary
/// implements it, over [`PartnerAnswers`] and the reader of the standard.
pub trait AnswerDoor: Send + Sync {
    /// Whether the address exists: a partner has a system. Blocking.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    fn is_open(&self) -> Result<bool, NotTaken>;

    /// Reads `message`, which arrived at `at`, and keeps what it says. `reason` puts in the
    /// words of the library why a partner cannot. Blocking.
    ///
    /// # Errors
    ///
    /// When it could not be kept, so that the partner sends it again.
    fn hear(
        &self,
        message: &[u8],
        at: &Zoned,
        reason: &dyn Fn(Option<WhyNot>) -> String,
    ) -> Result<Reply, NotTaken>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_read_back() {
        for news in News::ALL {
            assert_eq!(News::named(news.as_str()), Some(news));
        }
        for why in WhyNot::ALL {
            assert_eq!(WhyNot::named(why.as_str()), Some(why));
        }
        // Those of both sides are in one column.
        for told in Told::ALL {
            assert_eq!(Told::named(told.as_str()), Some(told));
            assert_eq!(News::named(told.as_str()), None);
        }
    }
}
