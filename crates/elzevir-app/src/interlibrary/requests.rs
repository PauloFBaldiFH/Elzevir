// SPDX-License-Identifier: GPL-3.0-or-later
//! Requests of books and copies between libraries
//! (docs/specs/circulation/interlibrary-loan.md, section 3).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::partners::PartnerId;
use crate::authority_duplicates::folded;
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
            Self::Edition => 100,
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
    },
    /// The partner will send it.
    PartnerAccepts {
        /// The number it gave the request; empty leaves the one there is.
        reference: String,
    },
    /// The partner cannot.
    PartnerRefuses {
        /// Why.
        reason: String,
    },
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
            Self::Deliver => Step::Deliver,
            Self::Cancel { .. } => Step::Cancel,
            Self::Reopen => Step::Reopen,
        }
    }

    /// Why, for the steps that say it.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Refuse { reason } | Self::PartnerRefuses { reason } | Self::Cancel { reason } => {
                Some(reason)
            }
            Self::Approve
            | Self::Ask { .. }
            | Self::PartnerAccepts { .. }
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
}

impl RequestCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "interlibrary.create_request",
            Self::Change { .. } => "interlibrary.change_request",
            Self::Act { .. } => "interlibrary.act_on_request",
            Self::Comment { .. } => "interlibrary.comment_request",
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
    /// The patron who asked is no longer there: only giving it up is left (item 28).
    #[error("the patron who asked is no longer there")]
    NoPatron,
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
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// It is of a branch where the account does not work (item 27).
    #[error("it is of a branch where the account does not work")]
    OtherBranch,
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
    /// Send what a partner asked for.
    Supply,
    /// Nothing: it has ended.
    Finished,
}

impl Next {
    /// Every one, in the order of the queue.
    pub const ALL: [Self; 6] = [
        Self::Decide,
        Self::Ask,
        Self::Answer,
        Self::Arrival,
        Self::Supply,
        Self::Finished,
    ];

    /// What a request of `direction` waits for in `state`.
    #[must_use]
    pub const fn of(direction: Direction, state: RequestState) -> Self {
        match (state, direction) {
            (RequestState::Asked, _) => Self::Decide,
            (RequestState::Approved, Direction::Ours) => Self::Ask,
            (RequestState::Approved, Direction::Theirs) => Self::Supply,
            (RequestState::Sent, _) => Self::Answer,
            (RequestState::Promised, _) => Self::Arrival,
            (RequestState::Delivered | RequestState::Refused | RequestState::Cancelled, _) => {
                Self::Finished
            }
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
    /// How many to skip.
    pub offset: usize,
}

/// A page of the queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    /// How many wait for each thing, in the order of [`Next::ALL`].
    pub counts: [u64; 6],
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
    /// The name of the partner.
    pub partner: String,
    /// The day it was asked.
    pub asked_on: Date,
    /// The day of its answer, and whether it will send it.
    pub answer: Option<(Date, bool)>,
    /// Why not.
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
}

/// A request with everything its page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// What the queue shows of it.
    pub row: RequestRow,
    /// What may change.
    pub details: RequestDetails,
    /// The number the partner gave it.
    pub reference: String,
    /// Why it was refused or given up.
    pub reason: String,
    /// The day it ended.
    pub finished_on: Option<Date>,
    /// The partners that were asked, the first one first.
    pub asks: Vec<AskMade>,
    /// The comments, the first one first.
    pub comments: Vec<CommentMade>,
    /// The version, for a change.
    pub row_version: i64,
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

    /// The partners in use, by name: those that supply `kind`, or all of them.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn partners_for(
        &self,
        kind: Option<RequestKind>,
    ) -> Result<Vec<(PartnerId, String)>, RequestError>;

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
            },
            Act::PartnerAccepts {
                reference: String::new(),
            },
            Act::PartnerRefuses { reason: reason() },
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
            counts: [1, 2, 3, 4, 5, 100],
            rows: Vec::new(),
        };
        assert_eq!(queue.total(None), 15);
        assert_eq!(queue.total(Some(Next::Arrival)), 4);
        assert_eq!(queue.total(Some(Next::Finished)), 100);
    }
}
