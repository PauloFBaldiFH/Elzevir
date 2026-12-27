// SPDX-License-Identifier: GPL-3.0-or-later
//! What a patron asks of another library on the OPAC
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use elzevir_domain::catalog::{BranchId, Money, isbn13};
use elzevir_domain::interlibrary::{RequestKind, RequestState};
use elzevir_domain::interlibrary_limits::{AskBar, LimitReached};
use elzevir_domain::interlibrary_terms::Accepted;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::requests::{Place, RequestDetails, RequestError, RequestId, WorkAsked};
use crate::authority_duplicates::folded;

/// What a patron does with their own requests. The patron is `None` in a log that forgot
/// them (item 28).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnCommand {
    /// Asks for a book or a copy (item 49). The note is what they tell the library.
    Ask {
        /// Who asks.
        patron: Option<PatronId>,
        /// What for.
        kind: RequestKind,
        /// The rest.
        details: Box<RequestDetails>,
        /// The day.
        on: Date,
        /// The terms they accepted, when the library has them (item 77).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terms: Option<Accepted>,
    },
    /// Wants it no more (item 54).
    GiveUp {
        /// Who asked.
        patron: Option<PatronId>,
        /// Which request.
        request: RequestId,
        /// The day.
        on: Date,
        /// The moment, for the message to the library (item 64); a log from before it has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Zoned>,
    },
    /// Changes what they tell the library (item 55).
    Say {
        /// Who asked.
        patron: Option<PatronId>,
        /// Which request.
        request: RequestId,
        /// What it says from now on.
        note: String,
        /// The moment, for the message to the library (item 64); a log from before it has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Zoned>,
    },
}

impl OwnCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Ask { .. } => "interlibrary.patron_asks",
            Self::GiveUp { .. } => "interlibrary.patron_gives_up",
            Self::Say { .. } => "interlibrary.patron_says",
        }
    }
}

/// Where a patron stands before asking (items 48 and 51).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskStanding {
    /// Their own branch.
    pub branch: BranchId,
    /// Why they do not ask on their own.
    pub bar: Option<AskBar>,
    /// The limit one more has no room under, picked up at their own branch.
    pub reached: Option<LimitReached>,
    /// Whether one past a limit waits for the library, and is not refused.
    pub past_limit_waits: bool,
}

/// A request, as the one who asked sees it (item 53).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnRequest {
    /// Its number.
    pub id: RequestId,
    /// Loan or copy.
    pub kind: RequestKind,
    /// Where it is.
    pub state: RequestState,
    /// What the library says of it in its own words; empty when it says nothing.
    pub label: String,
    /// Where the book is, once it arrived.
    pub place: Option<Place>,
    /// What was asked for.
    pub work: WorkAsked,
    /// Where they pick it up.
    pub branch: String,
    /// The day it was asked.
    pub asked_on: Date,
    /// Until which day it is of use.
    pub needed_by: Option<Date>,
    /// What they told the library.
    pub note: String,
    /// Why it was refused or given up.
    pub reason: String,
    /// Whether it waits because it was over a limit.
    pub over_limit: bool,
    /// The day they wanted it no more.
    pub given_up_on: Option<Date>,
    /// The day they accepted the terms, and what they answered (item 78).
    pub terms: Option<(Date, String)>,
    /// What was charged to them for it, and what is left to pay (item 81).
    pub charged: Option<(Money, Money)>,
}

impl OwnRequest {
    /// Whether they may still say they want it no more: not once the book is here, and not
    /// twice.
    #[must_use]
    pub const fn may_give_up(&self) -> bool {
        self.given_up_on.is_none() && gives_up(self.state)
    }
}

/// Whether a patron gives up a request in `state` (item 54).
#[must_use]
pub const fn gives_up(state: RequestState) -> bool {
    matches!(
        state,
        RequestState::Asked | RequestState::Approved | RequestState::Sent | RequestState::Promised
    )
}

/// The open one of `own` that asks for the same as `work`: the same number, or, when either
/// has none, the same title and author (item 50).
///
/// Koha: `Koha::ILL::Request::Workflow::HistoryCheck::_find_matching_requests`, by number
/// alone.
#[must_use]
pub fn asked_already<'a>(own: &'a [OwnRequest], work: &WorkAsked) -> Option<&'a OwnRequest> {
    let number = |text: &str| isbn13(text).unwrap_or_else(|| folded(text));
    own.iter().filter(|one| one.state.is_open()).find(|one| {
        match (&*one.work.number, &*work.number) {
            ("", _) | (_, "") => {
                folded(&one.work.title) == folded(&work.title)
                    && folded(&one.work.author) == folded(&work.author)
            }
            // Two articles of one journal have its number and not the same title.
            (old, new) => {
                number(old) == number(new)
                    && (work.container.is_empty() || folded(&one.work.title) == folded(&work.title))
            }
        }
    })
}

/// Port: the requests of who is signed in on the OPAC. The store implements it.
pub trait OwnRequests: Send + Sync {
    /// Where `patron` stands on `today`; `None` when they are not there.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn may_ask(&self, patron: PatronId, today: Date) -> Result<Option<AskStanding>, RequestError>;

    /// Their requests: the open ones first, then the latest.
    ///
    /// # Errors
    ///
    /// [`RequestError::Unavailable`] when storage fails.
    fn own_requests(&self, patron: PatronId) -> Result<Vec<OwnRequest>, RequestError>;

    /// Applies `command`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn write_own(&self, command: OwnCommand) -> Result<RequestId, RequestError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(title: &str, number: &str) -> WorkAsked {
        WorkAsked {
            title: title.to_owned(),
            author: "Autora Fictícia".to_owned(),
            number: number.to_owned(),
            ..WorkAsked::default()
        }
    }

    fn request(state: RequestState, asked: WorkAsked) -> OwnRequest {
        OwnRequest {
            id: RequestId(1),
            kind: RequestKind::Loan,
            state,
            label: String::new(),
            place: None,
            work: asked,
            branch: String::new(),
            asked_on: jiff::civil::date(2026, 12, 1),
            needed_by: None,
            note: String::new(),
            reason: String::new(),
            over_limit: false,
            given_up_on: None,
            terms: None,
            charged: None,
        }
    }

    #[test]
    fn the_same_title_is_told_by_its_number_or_by_its_words() {
        let own = [request(
            RequestState::Sent,
            work("Árvores da serra", "978-85-359-0277-8"),
        )];
        let found = |asked: &WorkAsked| asked_already(&own, asked).is_some();
        assert!(found(&work("Outro título", "8535902775")));
        assert!(found(&work("arvores da serra", "")));
        assert!(!found(&work("Árvores da serra", "9788535914849")));
        assert!(!found(&work("Árvores do mar", "")));
        let ended = [request(RequestState::Refused, work("Árvores da serra", ""))];
        assert!(asked_already(&ended, &work("Árvores da serra", "")).is_none());
    }

    #[test]
    fn two_articles_of_one_journal_are_not_the_same() {
        let article = |title: &str| WorkAsked {
            container: "Revista Fictícia".to_owned(),
            ..work(title, "0100-0000")
        };
        let own = [request(RequestState::Asked, article("Um"))];
        assert!(asked_already(&own, &article("Dois")).is_none());
        assert!(asked_already(&own, &article("um")).is_some());
    }
}
