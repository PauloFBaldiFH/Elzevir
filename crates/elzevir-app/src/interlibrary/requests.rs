// SPDX-License-Identifier: GPL-3.0-or-later
//! Requests of books and copies between libraries
//! (docs/specs/circulation/interlibrary-loan.md, section 3).

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step};
use elzevir_domain::interlibrary_labels::Label;
use elzevir_domain::interlibrary_limits::{AskBar, LimitReached};
use elzevir_domain::interlibrary_notices::Reach;
use elzevir_domain::interlibrary_terms::{Accepted, Terms};
use elzevir_domain::notice_text::NoticeTextError;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::batches::BatchId;
use super::copies::CopyRefusal;
use super::partner_answers::{MessageId, MessageKept};
use super::partner_mail::PartnerMail;
use super::partner_told::Told;
use super::partners::PartnerId;
use crate::authority_duplicates::folded;
use crate::circulation_rules::CirculationRefusal;
use crate::desk_exceptions::DeskException;
use crate::listing::MAX_CODE_CHARS;
use crate::staff::StaffId;

/// Requests on one page of the queue.
pub const REQUESTS_PAGE_SIZE: usize = 50;

/// A request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RequestId(pub i64);

/// What is asked for, as somebody described it (item 17). A text that is not said is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkAsked {
    /// The title, of the article or chapter when it is a copy.
    pub title: String,
    /// The author.
    pub author: String,
    /// The publisher.
    pub publisher: String,
    /// The year.
    pub year: String,
    /// The edition.
    pub edition: String,
    /// The ISBN or ISSN.
    pub number: String,
    /// The journal or the book the article or chapter is in.
    pub container: String,
    /// The volume.
    pub volume: String,
    /// The number of the issue.
    pub issue: String,
    /// The pages.
    pub pages: String,
}

/// What may change in a request while it is open (item 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestDetails {
    /// What is asked for.
    pub work: WorkAsked,
    /// Where the patron picks it up, or which of ours answers the partner.
    pub branch: BranchId,
    /// Until which day it is of use.
    pub needed_by: Option<Date>,
    /// A note for the staff.
    pub note: String,
}

/// Who asks (item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Asker {
    /// A patron of ours; `None` in a log that forgot them (item 28).
    Patron(Option<PatronId>),
    /// A partner library.
    Partner(PartnerId),
}

impl Asker {
    /// Which way the request goes.
    #[must_use]
    pub const fn direction(self) -> Direction {
        match self {
            Self::Patron(_) => Direction::Ours,
            Self::Partner(_) => Direction::Theirs,
        }
    }
}

/// A text of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestField {
    /// The title.
    Title,
    /// The author.
    Author,
    /// The publisher.
    Publisher,
    /// The year.
    Year,
    /// The edition.
    Edition,
    /// The ISBN or ISSN.
    Number,
    /// The journal or book it is in.
    Container,
    /// The volume.
    Volume,
    /// The number of the issue.
    Issue,
    /// The pages.
    Pages,
    /// The chapters, of a copy from our shelves.
    Chapters,
    /// The note for the staff.
    Note,
    /// The number the partner gave the request.
    Reference,
    /// Why something was not done.
    Reason,
    /// A comment.
    Comment,
}

impl RequestField {
    /// The most characters it takes.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Title | Self::Container | Self::Reason => 500,
            Self::Author | Self::Publisher => 200,
            Self::Edition | Self::Chapters => 100,
            Self::Year | Self::Volume | Self::Issue | Self::Pages => 50,
            Self::Number | Self::Reference => 60,
            Self::Note | Self::Comment => 1_000,
        }
    }

    /// The text as stored: trimmed, with no control character but the line breaks of a note
    /// or comment.
    ///
    /// # Errors
    ///
    /// [`RequestRefusal::BadText`] when it is too long or has one.
    pub fn checked(self, text: &str) -> Result<String, RequestRefusal> {
        let text = text.trim().replace("\r\n", "\n");
        let lines = matches!(self, Self::Note | Self::Comment);
        let odd = |c: char| c.is_control() && !(lines && c == '\n');
        if text.chars().count() > self.most() || text.chars().any(odd) {
            return Err(RequestRefusal::BadText(self));
        }
        Ok(text)
    }

    /// The same for a text that must say something.
    ///
    /// # Errors
    ///
    /// [`RequestRefusal::Missing`] when it is empty, and those of [`Self::checked`].
    pub fn said(self, text: &str) -> Result<String, RequestRefusal> {
        let text = self.checked(text)?;
        if text.is_empty() {
            return Err(RequestRefusal::Missing(self));
        }
        Ok(text)
    }
}

impl WorkAsked {
    /// The description as stored. What says where an article is stays only on a copy.
    fn checked(&self, kind: RequestKind) -> Result<Self, RequestRefusal> {
        let within = |field: RequestField, text: &str| match kind {
            RequestKind::Copy => field.checked(text),
            RequestKind::Loan => Ok(String::new()),
        };
        Ok(Self {
            title: RequestField::Title.said(&self.title)?,
            author: RequestField::Author.checked(&self.author)?,
            publisher: RequestField::Publisher.checked(&self.publisher)?,
            year: RequestField::Year.checked(&self.year)?,
            edition: RequestField::Edition.checked(&self.edition)?,
            number: RequestField::Number.checked(&self.number)?,
            container: within(RequestField::Container, &self.container)?,
            volume: RequestField::Volume.checked(&self.volume)?,
            issue: within(RequestField::Issue, &self.issue)?,
            pages: within(RequestField::Pages, &self.pages)?,
        })
    }

    /// The words the queue finds it by (item 25).
    #[must_use]
    pub fn searched(&self) -> String {
        [&self.title, &self.author, &self.container, &self.number]
            .map(|text| folded(text))
            .join(" ")
    }
}

impl RequestDetails {
    /// The details as stored, for a request of `kind`.
    ///
    /// # Errors
    ///
    /// Why they are not taken.
    pub fn checked(&self, kind: RequestKind) -> Result<Self, RequestRefusal> {
        Ok(Self {
            work: self.work.checked(kind)?,
            note: RequestField::Note.checked(&self.note)?,
            ..*self
        })
    }
}

/// What the desk says of the book that arrived (item 31).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrival {
    /// The barcode it is lent by.
    pub barcode: String,
    /// The circulation policy it is lent under.
    pub policy: PolicyId,
    /// The day the partner wants it back, when it said one.
    pub wanted_back: Option<Date>,
    /// The number the partner gave the request; empty leaves the one there is.
    pub reference: String,
}

impl Arrival {
    /// The barcode the desk is offered for `request`.
    ///
    /// Koha: `C4::Circulation::add_illrequest_biblio`, `ILL-` and the number.
    #[must_use]
    pub fn proposed_barcode(request: RequestId) -> String {
        format!("ILL-{}", request.0)
    }

    /// The barcode as stored.
    ///
    /// # Errors
    ///
    /// [`RequestRefusal::BadBarcode`] when no Item takes it.
    pub fn checked_barcode(&self) -> Result<String, RequestRefusal> {
        let code = self.barcode.trim();
        let odd = |c: char| c.is_whitespace() || c.is_control();
        if code.is_empty() || code.chars().count() > MAX_CODE_CHARS || code.chars().any(odd) {
            return Err(RequestRefusal::BadBarcode);
        }
        Ok(code.to_owned())
    }
}

/// What the desk says of our book that goes to a partner (items 41 and 42).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sending {
    /// The barcode of the Item.
    pub barcode: String,
    /// The day we want it back.
    pub until: Option<Date>,
    /// Whether the desk confirmed what the rules ask it to.
    #[serde(default)]
    pub confirmed: bool,
    /// The desk exception that goes past an Item not for loan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<DeskException>,
}

/// What is done to a request, with what each step says (item 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    /// It will be done.
    Approve,
    /// It will not be done.
    Refuse {
        /// Why.
        reason: String,
    },
    /// A partner is asked.
    Ask {
        /// Which one.
        partner: PartnerId,
        /// The number it gave the request, when it is known.
        reference: String,
        /// Whether a message to its address asked for it (item 69).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_mail: bool,
        /// The number by which its system was asked for it (item 118); empty when it was asked
        /// in another way.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        system_number: String,
    },
    /// The partner will send it.
    PartnerAccepts {
        /// The number it gave the request; empty leaves the one there is.
        reference: String,
        /// Which one; `None` for the only one that waits (item 72).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        partner: Option<PartnerId>,
    },
    /// The partner cannot.
    PartnerRefuses {
        /// Which one; `None` for the one that promised it, or the only one that waits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        partner: Option<PartnerId>,
        /// Why.
        reason: String,
    },
    /// The book of the partner arrived.
    Receive(Arrival),
    /// The book goes back to the partner.
    SendBack,
    /// The copy was delivered.
    Deliver,
    /// It is given up.
    Cancel {
        /// Why.
        reason: String,
    },
    /// One that had ended is taken up again.
    Reopen,
}

impl Act {
    /// The step it is.
    #[must_use]
    pub const fn step(&self) -> Step {
        match self {
            Self::Approve => Step::Approve,
            Self::Refuse { .. } => Step::Refuse,
            Self::Ask { .. } => Step::Ask,
            Self::PartnerAccepts { .. } => Step::PartnerAccepts,
            Self::PartnerRefuses { .. } => Step::PartnerRefuses,
            Self::Receive(_) => Step::Receive,
            Self::SendBack => Step::SendBack,
            Self::Deliver => Step::Deliver,
            Self::Cancel { .. } => Step::Cancel,
            Self::Reopen => Step::Reopen,
        }
    }

    /// Why, for the steps that say it.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Refuse { reason }
            | Self::PartnerRefuses { reason, .. }
            | Self::Cancel { reason } => Some(reason),
            Self::Approve
            | Self::Ask { .. }
            | Self::PartnerAccepts { .. }
            | Self::Receive(_)
            | Self::SendBack
            | Self::Deliver
            | Self::Reopen => None,
        }
    }
}

/// A change of the requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestCommand {
    /// A new request.
    Create {
        /// Who asks.
        asker: Asker,
        /// What for.
        kind: RequestKind,
        /// The rest.
        details: RequestDetails,
        /// The day.
        on: Date,
        /// Whether whoever writes it goes past the limit of the patron or branch (item 56).
        #[serde(default)]
        past_limit: bool,
        /// The terms the patron accepted, when the library has them (item 77).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terms: Option<Accepted>,
    },
    /// Changes what was described.
    Change {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: RequestDetails,
    },
    /// Takes a step.
    Act {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// What is done.
        act: Act,
        /// The day.
        on: Date,
        /// The moment the patron is told of it; `None` when they are not (item 59).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tell: Option<Zoned>,
    },
    /// Our book goes to the partner that asked for it (item 41).
    Send {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// Which book, and until when.
        sending: Sending,
        /// When.
        at: Zoned,
    },
    /// The partner will not give our book back (item 47).
    Lose {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// Why.
        reason: String,
        /// When.
        at: Zoned,
    },
    /// Whose the book is wants it back on another day (items 37 and 46).
    WantBack {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// The day; `None` when it says none.
        day: Option<Date>,
    },
    /// What it costs, and what was paid (item 80).
    Price {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// What the partner charges us, or we charge it.
        cost: Option<Money>,
        /// What was paid of it.
        paid: Option<Money>,
    },
    /// Gives where it is one of the library's own names, or takes it off (item 97).
    Name {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// The name for the staff; empty for none.
        name: String,
    },
    /// Puts it in a batch, or takes it out of the one it is in (item 101).
    Place {
        /// Which request.
        request: RequestId,
        /// The version the person read.
        row_version: i64,
        /// The batch; `None` for none.
        batch: Option<BatchId>,
    },
    /// Adds a comment.
    Comment {
        /// On which request.
        request: RequestId,
        /// What it says.
        text: String,
        /// The day.
        on: Date,
    },
    /// Says that what a partner said by its system was seen (item 127).
    SeeNews {
        /// Of which request.
        request: RequestId,
        /// The last message the person had on the page.
        last: MessageId,
    },
    /// Keeps what a partner was told by its system, and confirmed (item 135).
    TellPartner {
        /// Of which request.
        request: RequestId,
        /// Which of the times a partner was asked.
        position: i64,
        /// The partner.
        partner: PartnerId,
        /// What it was told.
        what: Told,
        /// The day.
        on: Date,
    },
    /// Writes to the patron, and keeps it as a comment (item 63).
    Tell {
        /// Of which request.
        request: RequestId,
        /// What it says.
        text: String,
        /// When.
        at: Zoned,
    },
}

impl RequestCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "interlibrary.create_request",
            Self::Change { .. } => "interlibrary.change_request",
            Self::Act { .. } => "interlibrary.act_on_request",
            Self::Send { .. } => "interlibrary.send_ours",
            Self::Lose { .. } => "interlibrary.lose_ours",
            Self::WantBack { .. } => "interlibrary.partner_wants_back",
            Self::Price { .. } => "interlibrary.price_request",
            Self::Name { .. } => "interlibrary.name_state",
            Self::Place { .. } => "interlibrary.place_request",
            Self::Comment { .. } => "interlibrary.comment_request",
            Self::SeeNews { .. } => "interlibrary.see_news",
            Self::TellPartner { .. } => "interlibrary.tell_partner",
            Self::Tell { .. } => "interlibrary.tell_patron",
        }
    }
}

/// Why a request was not written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestRefusal {
    /// No request has this number.
    #[error("no such request")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// The step does not fit the state it is in.
    #[error("{step:?} does not fit a request that is {state:?}")]
    NotNow {
        /// What was asked.
        step: Step,
        /// Where it is.
        state: RequestState,
    },
    /// It has ended, and what it says does not change.
    #[error("a request that is {0:?} is not changed")]
    Ended(RequestState),
    /// A text that is needed was not said.
    #[error("the {0:?} is missing")]
    Missing(RequestField),
    /// A text is too long, or has a character that is not text.
    #[error("the {0:?} is too long or has a control character")]
    BadText(RequestField),
    /// The day until which it is of use has passed.
    #[error("{0} has passed")]
    PastDay(Date),
    /// No patron has this number, or the account does not see them.
    #[error("no such patron")]
    UnknownPatron,
    /// The patron does not ask on their own (item 48).
    #[error("the patron does not ask on their own: {0:?}")]
    MayNotAsk(AskBar),
    /// There is no room under a limit (item 51).
    #[error("no room under the limit {0:?}")]
    OverLimit(LimitReached),
    /// The library has terms, and they were not accepted as they are now (item 77).
    #[error("the terms were not accepted")]
    TermsToAccept(Terms),
    /// The library has no such name of its own (item 97).
    #[error("no name {0:?}")]
    UnknownName(String),
    /// No batch has this number, or it is of a branch where the account does not work.
    #[error("no such batch")]
    UnknownBatch,
    /// An amount is less than nothing.
    #[error("an amount is less than nothing")]
    BadAmount,
    /// The patron who asked is no longer there: only giving it up is left (item 28).
    #[error("the patron who asked is no longer there")]
    NoPatron,
    /// The message would not reach the patron (item 63).
    #[error("the patron is not reached: {0:?}")]
    NotReached(Reach),
    /// No partner has this number.
    #[error("no such partner")]
    UnknownPartner,
    /// The partner is out of use.
    #[error("the partner {0:?} is out of use")]
    PartnerOutOfUse(String),
    /// The partner does not supply this kind.
    #[error("the partner {name:?} does not supply a {kind:?}")]
    PartnerDoesNot {
        /// Its name.
        name: String,
        /// What was asked.
        kind: RequestKind,
    },
    /// The partner was asked, and has not answered (item 72).
    #[error("the partner {0:?} has not answered yet")]
    StillWaits(String),
    /// Several partners were asked, and nobody said which one it is (item 72).
    #[error("several partners were asked")]
    WhichPartner,
    /// The partner is not one whose answer is awaited (item 72).
    #[error("no answer of this partner is awaited")]
    NotAsked,
    /// No partner was chosen to be asked by e-mail (item 68).
    #[error("no partner was chosen")]
    NobodyChosen,
    /// The partner has no e-mail address (item 67).
    #[error("the partner {0:?} has no e-mail address")]
    NoPartnerMail(String),
    /// The security code of the partner's system is missing (item 117).
    #[error("the code of the system of the partner {0:?} is missing")]
    NoPartnerCode(String),
    /// The note to the partners is not taken (item 117).
    #[error("the note is too long or has a control character")]
    SystemNote,
    /// What the message to the partners says is not taken.
    #[error(transparent)]
    MailText(NoticeTextError),
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// It is of a branch where the account does not work (item 27).
    #[error("it is of a branch where the account does not work")]
    OtherBranch,
    /// The barcode is empty or too long, or has a space.
    #[error("the barcode is empty or too long, or has a space")]
    BadBarcode,
    /// Another Item has the barcode.
    #[error("the barcode is of {title:?}")]
    BarcodeTaken {
        /// The title that has it.
        title: String,
    },
    /// No circulation policy has this number.
    #[error("no such circulation policy")]
    UnknownPolicy,
    /// There is no book of the partner here.
    #[error("no book of the partner is here")]
    NoBook,
    /// The book of the partner is with the patron (items 39 and 40).
    #[error("the book is lent")]
    BookLent,
    /// The book of the partner is on the way between our branches (item 39).
    #[error("the book is on the way between branches")]
    BookOnTheWay,
    /// The book cannot leave the catalog, for a reason of the catalog.
    #[error("the book cannot be taken off the catalog")]
    BookStays,
    /// Nobody said until when our book may stay with the partner (item 41).
    #[error("the day our book comes back is missing")]
    NoReturnDay,
    /// The book is of another partner (item 42).
    #[error("the book is of another partner")]
    NotOurs,
    /// The rules of the desk do not let our book go, or ask first (item 42).
    #[error(transparent)]
    NotLent(Box<CirculationRefusal>),
    /// A copy from our own shelves is not asked for or delivered.
    #[error(transparent)]
    Copy(#[from] CopyRefusal),
}

/// Where the book of a partner is, as its loans say (item 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// In the library, for the patron.
    Waits,
    /// With the patron.
    Lent,
    /// Back in the library, or with nobody left to take it.
    Back,
}

/// A book of a partner that the desk has in its hands (item 38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartnerBook {
    /// The request it came for.
    pub request: RequestId,
    /// The name of the partner it goes back to.
    pub partner: String,
    /// Where it is, once the desk read it.
    pub place: Place,
}

/// A book of ours the desk has in its hands, which was with a partner (item 45).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameBack {
    /// The request it had gone for.
    pub request: RequestId,
    /// The name of the partner.
    pub partner: String,
    /// The day it was due, when it came after it.
    pub late_since: Option<Date>,
}

/// Our book that went to a partner, as the page of the request shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// Its barcode.
    pub barcode: String,
    /// The title it has in the catalog, while the Item is there.
    pub title: Option<String>,
    /// The day it went.
    pub sent_on: Date,
    /// The day we want it back.
    pub due_on: Date,
    /// Whether it is still there.
    pub away: bool,
}

/// The book of a partner that arrived, as the page of the request shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrived {
    /// Its barcode.
    pub barcode: String,
    /// The Item, while it is in the catalog.
    pub item: Option<ItemId>,
    /// Its record, while it is there.
    pub instance: Option<InstanceId>,
    /// The day it arrived.
    pub received_on: Date,
    /// The day the partner wants it back.
    pub wanted_back: Option<Date>,
    /// The day the patron's loan is due, while it lasts.
    pub due_on: Option<Date>,
}

/// What the staff has to do next with a request (item 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Next {
    /// Decide whether it will be done.
    Decide,
    /// Ask a partner.
    Ask,
    /// Wait for the answer of the partner.
    Answer,
    /// Wait for what the partner sends.
    Arrival,
    /// Hand the book that arrived to the patron.
    HandOver,
    /// Wait for the patron to return the book.
    Return,
    /// Send the book back to the partner.
    SendBack,
    /// Send what a partner asked for.
    Supply,
    /// Wait for the partner to give our book back.
    ComeBack,
    /// Nothing: it has ended.
    Finished,
}

impl Next {
    /// Every one, in the order of the queue.
    pub const ALL: [Self; 10] = [
        Self::Decide,
        Self::Ask,
        Self::Answer,
        Self::Arrival,
        Self::HandOver,
        Self::Return,
        Self::SendBack,
        Self::Supply,
        Self::ComeBack,
        Self::Finished,
    ];

    /// What a request of `direction` waits for in `state`, with its book, when one arrived,
    /// in `place`.
    #[must_use]
    pub const fn of(direction: Direction, state: RequestState, place: Option<Place>) -> Self {
        match (state, direction) {
            (RequestState::Asked, _) => Self::Decide,
            (RequestState::Approved, Direction::Ours) => Self::Ask,
            // A copy from our own shelves has a queue of its own.
            (RequestState::Approved, Direction::Theirs | Direction::Shelf) => Self::Supply,
            (RequestState::Sent, _) => Self::Answer,
            (RequestState::Promised, _) => Self::Arrival,
            (RequestState::Received, _) => match place {
                Some(Place::Waits) => Self::HandOver,
                Some(Place::Lent) => Self::Return,
                Some(Place::Back) | None => Self::SendBack,
            },
            (RequestState::AtPartner, _) => Self::ComeBack,
            (
                RequestState::SentBack
                | RequestState::CameBack
                | RequestState::Delivered
                | RequestState::Refused
                | RequestState::Cancelled,
                _,
            ) => Self::Finished,
        }
    }
}

/// Who asked, as the pages may show it (items 27 and 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskerSeen {
    /// A patron.
    Patron {
        /// Which one.
        id: PatronId,
        /// Their name.
        name: String,
        /// Their card number.
        card: String,
    },
    /// A patron the account does not see.
    Elsewhere,
    /// A patron who is no longer there.
    Forgotten,
    /// A partner library.
    Partner {
        /// Which one.
        id: PartnerId,
        /// Its name.
        name: String,
    },
}

/// A request in the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRow {
    /// Which request.
    pub id: RequestId,
    /// Loan or copy.
    pub kind: RequestKind,
    /// Which way it goes.
    pub direction: Direction,
    /// Where it is.
    pub state: RequestState,
    /// The library's own name for it, when somebody gave it one.
    pub label: Label,
    /// Where the book of the partner is, while it is here.
    pub place: Option<Place>,
    /// The day our book is due back, while it is with the partner.
    pub due: Option<Date>,
    /// What is asked for.
    pub title: String,
    /// Its author.
    pub author: String,
    /// Who asked.
    pub asker: AskerSeen,
    /// The partner that was asked, when we ask.
    pub partner: Option<String>,
    /// The name of the branch.
    pub branch: String,
    /// The day it was asked.
    pub asked_on: Date,
    /// Until which day it is of use.
    pub needed_by: Option<Date>,
    /// What came of it on the OPAC.
    pub portal: Portal,
    /// The batch it is in, and its name.
    pub batch: Option<(BatchId, String)>,
    /// Whether a partner said something by its system that nobody saw (item 127).
    pub news: bool,
}

/// What a request has of the patron who asked for it on the OPAC (item 56).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Portal {
    /// Whether it was asked there.
    pub asked: bool,
    /// Whether it waits because it was over a limit.
    pub over_limit: bool,
    /// The day the patron wanted it no more.
    pub given_up_on: Option<Date>,
}

/// What the page of the queue asks for (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueQuery {
    /// Who asks, for what they may see (item 27).
    pub asked_by: StaffId,
    /// Only these; `None` for every open one.
    pub next: Option<Next>,
    /// The words, the number of a request, or a card number.
    pub words: String,
    /// Only those of this branch.
    pub branch: Option<BranchId>,
    /// Only those of this batch.
    pub batch: Option<BatchId>,
    /// Only those with news of a partner nobody saw.
    pub news: bool,
    /// How many to skip.
    pub offset: usize,
}

/// A page of the queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    /// How many wait for each thing, in the order of [`Next::ALL`].
    pub counts: [u64; Next::ALL.len()],
    /// Those of the page.
    pub rows: Vec<RequestRow>,
}

impl Queue {
    /// How many there are of `next`; `None` for every open one.
    #[must_use]
    pub fn total(&self, next: Option<Next>) -> u64 {
        Next::ALL
            .into_iter()
            .zip(self.counts)
            .filter(|(of, _)| next.map_or(*of != Next::Finished, |next| next == *of))
            .map(|(_, count)| count)
            .sum()
    }
}

/// A time a partner was asked (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskMade {
    /// Its place among the times a partner was asked.
    pub position: i64,
    /// Which partner.
    pub id: PartnerId,
    /// The name of the partner.
    pub partner: String,
    /// The number it gave the request.
    pub reference: String,
    /// The address a message asked it at; empty when it was asked in another way.
    pub mailed_to: String,
    /// The number its system was asked by; empty when it was asked in another way.
    pub system_number: String,
    /// The day it was asked.
    pub asked_on: Date,
    /// The day of its answer, and whether it will send it.
    pub answer: Option<(Date, bool)>,
    /// Why not; empty when the request ended before it answered.
    pub reason: String,
}

/// A comment of the staff (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentMade {
    /// The day.
    pub on: Date,
    /// The login of who wrote it.
    pub by: Option<String>,
    /// What it says.
    pub text: String,
    /// Whether it was sent to the patron (item 63).
    pub told: bool,
}

/// The terms somebody accepted for a request (item 78).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermsKept {
    /// The day.
    pub on: Date,
    /// What they said, as it was that day.
    pub text: String,
    /// The answer chosen; empty when there was none to choose.
    pub answer: String,
}

/// A manual charge of the patron about a request (item 81).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeMade {
    /// The day.
    pub on: Date,
    /// How much.
    pub amount: Money,
    /// What is left of it to pay.
    pub owed: Money,
}

/// A request with everything its page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// What the queue shows of it.
    pub row: RequestRow,
    /// What may change.
    pub details: RequestDetails,
    /// What the patron told the library on the OPAC (item 55).
    pub patron_note: String,
    /// The number the partner gave it.
    pub reference: String,
    /// Why it was refused or given up.
    pub reason: String,
    /// The day it ended.
    pub finished_on: Option<Date>,
    /// The book that arrived.
    pub arrived: Option<Arrived>,
    /// Our book that went.
    pub sent: Option<Sent>,
    /// The partners that were asked, the first one first.
    pub asks: Vec<AskMade>,
    /// What the partners said by their systems and were told, the last one first.
    pub messages: Vec<MessageKept>,
    /// The comments, the first one first.
    pub comments: Vec<CommentMade>,
    /// The terms that were accepted for it.
    pub terms: Option<TermsKept>,
    /// What the partner charges us, or we charge it.
    pub cost: Option<Money>,
    /// What was paid of it.
    pub paid: Option<Money>,
    /// What was charged to the patron for it, for who sees them.
    pub charges: Vec<ChargeMade>,
    /// The names of the library that may be given to where it is.
    pub names: Vec<String>,
    /// The batches it may be put in, by name.
    pub batches: Vec<(BatchId, String)>,
    /// Whether the patron who asked can be told; `None` when no patron is there.
    pub reach: Option<Reach>,
    /// The version, for a change.
    pub row_version: i64,
}

impl Request {
    /// The partners whose answer is awaited, the first one asked first (item 72).
    pub fn waiting(&self) -> impl Iterator<Item = &AskMade> {
        self.asks.iter().filter(|ask| ask.answer.is_none())
    }

    /// Whether the answer of `partner` is awaited.
    #[must_use]
    pub fn waits_for(&self, partner: PartnerId) -> bool {
        self.waiting().any(|ask| ask.id == partner)
    }
}

/// The requests could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] RequestRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("requests unavailable: {0}")]
    Unavailable(String),
}

/// Port: the requests. The store implements it.
pub trait Requests: Send + Sync {
    /// A page of the queue.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn queue(&self, query: &QueueQuery) -> Result<Queue, RequestError>;

    /// A request; `None` when there is none, or it is of a branch where `actor` does not
    /// work.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn request(&self, actor: StaffId, request: RequestId) -> Result<Option<Request>, RequestError>;

    /// The patron with this card number, when `actor` sees them.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn patron_of_card(&self, actor: StaffId, card: &str) -> Result<Option<PatronId>, RequestError>;

    /// The partner the record `instance` is of, when the library only borrowed it.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn lender(&self, instance: InstanceId) -> Result<Option<PartnerBook>, RequestError>;

    /// The circulation policies a book can be lent under, by name.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn policies(&self) -> Result<Vec<(PolicyId, String)>, RequestError>;

    /// The number of days the partner of `request` lends for, or we lend to it when it asks,
    /// and the policy the last book arrived under: what the form of the arrival, or of our
    /// book that goes, proposes.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn proposed(&self, request: RequestId)
    -> Result<(Option<u16>, Option<PolicyId>), RequestError>;

    /// The partners in use, by name: those that supply `kind`, or all of them.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn partners_for(
        &self,
        kind: Option<RequestKind>,
    ) -> Result<Vec<(PartnerId, String)>, RequestError>;

    /// What a message to the partners about `request` is written from; `None` as in
    /// [`Self::request`].
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn partner_mail(
        &self,
        actor: StaffId,
        request: RequestId,
    ) -> Result<Option<PartnerMail>, RequestError>;

    /// Sends our book to the partner that asked for it, by a [`RequestCommand::Send`], and
    /// says what the desk is told of it. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn send_ours(
        &self,
        actor: StaffId,
        command: RequestCommand,
    ) -> Result<Vec<elzevir_domain::checkout::Alert>, RequestError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn write_request(
        &self,
        actor: StaffId,
        command: RequestCommand,
    ) -> Result<RequestId, RequestError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(title: &str) -> RequestDetails {
        RequestDetails {
            work: WorkAsked {
                title: title.to_owned(),
                container: " Revista Fictícia ".to_owned(),
                pages: "1-9".to_owned(),
                ..WorkAsked::default()
            },
            branch: BranchId(1),
            needed_by: None,
            note: "a\r\nb ".to_owned(),
        }
    }

    #[test]
    fn a_title_is_needed_and_only_a_copy_says_where_it_is() {
        let copy = asked(" Artigo ").checked(RequestKind::Copy).unwrap();
        assert_eq!(copy.work.title, "Artigo");
        assert_eq!(copy.work.container, "Revista Fictícia");
        assert_eq!(copy.note, "a\nb");
        assert_eq!(copy.work.searched().trim(), "artigo  revista ficticia");
        let loan = asked("Livro").checked(RequestKind::Loan).unwrap();
        assert_eq!((loan.work.container, loan.work.pages), Default::default());
        assert_eq!(
            asked(" ").checked(RequestKind::Loan),
            Err(RequestRefusal::Missing(RequestField::Title))
        );
        assert_eq!(
            asked("a\nb").checked(RequestKind::Loan),
            Err(RequestRefusal::BadText(RequestField::Title))
        );
        assert_eq!(
            asked(&"x".repeat(501)).checked(RequestKind::Loan),
            Err(RequestRefusal::BadText(RequestField::Title))
        );
    }

    #[test]
    fn the_acts_that_say_why_are_the_steps_that_do() {
        let reason = String::new;
        let acts = [
            Act::Approve,
            Act::Refuse { reason: reason() },
            Act::Ask {
                partner: PartnerId(1),
                reference: String::new(),
                by_mail: false,
                system_number: String::new(),
            },
            Act::PartnerAccepts {
                reference: String::new(),
                partner: None,
            },
            Act::PartnerRefuses {
                partner: None,
                reason: reason(),
            },
            Act::Receive(Arrival {
                barcode: String::new(),
                policy: PolicyId(1),
                wanted_back: None,
                reference: String::new(),
            }),
            Act::SendBack,
            Act::Deliver,
            Act::Cancel { reason: reason() },
            Act::Reopen,
        ];
        for act in acts {
            assert_eq!(act.reason().is_some(), act.step().says_why(), "{act:?}");
        }
    }

    #[test]
    fn the_total_of_the_queue_leaves_out_what_ended() {
        let queue = Queue {
            counts: [1, 2, 3, 4, 5, 6, 7, 8, 9, 100],
            rows: Vec::new(),
        };
        assert_eq!(queue.total(None), 45);
        assert_eq!(queue.total(Some(Next::Arrival)), 4);
        assert_eq!(queue.total(Some(Next::Finished)), 100);
    }
}
