// SPDX-License-Identifier: GPL-3.0-or-later
//! The states of a request between libraries, and what leads from one to another
//! (docs/specs/circulation/interlibrary-loan.md, item 19).

use serde::{Deserialize, Serialize};

/// Who asks whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    /// We ask a partner, for a patron of ours.
    Ours,
    /// A partner asks us.
    Theirs,
}

/// What is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RequestKind {
    /// The loan of a book.
    Loan,
    /// A copy of an article or chapter.
    Copy,
}

/// Where a request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RequestState {
    /// Somebody asked, and nobody decided.
    Asked,
    /// It will be done.
    Approved,
    /// A partner was asked.
    Sent,
    /// The partner will send it.
    Promised,
    /// The book of the partner is here, or with the patron (item 34).
    Received,
    /// The book went back to the partner.
    SentBack,
    /// The copy was delivered.
    Delivered,
    /// It will not be done.
    Refused,
    /// It was given up.
    Cancelled,
}

impl RequestState {
    /// Every state.
    pub const ALL: [Self; 9] = [
        Self::Asked,
        Self::Approved,
        Self::Sent,
        Self::Promised,
        Self::Received,
        Self::SentBack,
        Self::Delivered,
        Self::Refused,
        Self::Cancelled,
    ];

    /// Its name where it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Asked => "asked",
            Self::Approved => "approved",
            Self::Sent => "sent",
            Self::Promised => "promised",
            Self::Received => "received",
            Self::SentBack => "sent_back",
            Self::Delivered => "delivered",
            Self::Refused => "refused",
            Self::Cancelled => "cancelled",
        }
    }

    /// The state stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == name)
    }

    /// Whether something is still to be done.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(
            self,
            Self::Asked | Self::Approved | Self::Sent | Self::Promised | Self::Received
        )
    }
}

/// What is done to a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Step {
    /// It will be done.
    Approve,
    /// It will not be done.
    Refuse,
    /// A partner is asked.
    Ask,
    /// The partner will send it.
    PartnerAccepts,
    /// The partner cannot.
    PartnerRefuses,
    /// The book of the partner arrived.
    Receive,
    /// The book goes back to the partner.
    SendBack,
    /// The copy was delivered.
    Deliver,
    /// It is given up.
    Cancel,
    /// One that had ended is taken up again.
    Reopen,
}

impl Step {
    /// Every step, in the order a page offers them.
    pub const ALL: [Self; 10] = [
        Self::Approve,
        Self::Ask,
        Self::Receive,
        Self::SendBack,
        Self::PartnerAccepts,
        Self::PartnerRefuses,
        Self::Deliver,
        Self::Reopen,
        Self::Refuse,
        Self::Cancel,
    ];

    /// Whether whoever takes it says why.
    #[must_use]
    pub const fn says_why(self) -> bool {
        matches!(self, Self::Refuse | Self::PartnerRefuses | Self::Cancel)
    }
}

/// The state a new request starts in: one a member of the staff writes for a patron is
/// decided already (item 20).
#[must_use]
pub const fn first_state(direction: Direction) -> RequestState {
    match direction {
        Direction::Ours => RequestState::Approved,
        Direction::Theirs => RequestState::Asked,
    }
}

/// The state `step` leads to from `state`; `None` when it does not fit there (item 19).
#[must_use]
pub const fn after(
    (direction, kind): (Direction, RequestKind),
    state: RequestState,
    step: Step,
) -> Option<RequestState> {
    use {Direction as D, RequestKind as K, RequestState as S};
    match (step, direction, state) {
        (Step::Approve, _, S::Asked)
        | (Step::PartnerRefuses, D::Ours, S::Sent | S::Promised)
        | (Step::Reopen, D::Ours, S::Refused | S::Cancelled) => Some(S::Approved),
        (Step::Refuse, _, S::Asked) | (Step::Refuse, D::Theirs, S::Approved) => Some(S::Refused),
        (Step::Ask, D::Ours, S::Approved) => Some(S::Sent),
        (Step::PartnerAccepts, D::Ours, S::Sent) => Some(S::Promised),
        (Step::Deliver, D::Ours, S::Sent | S::Promised)
        | (Step::Deliver, D::Theirs, S::Approved) => match kind {
            K::Copy => Some(S::Delivered),
            K::Loan => None,
        },
        (Step::Receive, D::Ours, S::Sent | S::Promised) => match kind {
            K::Loan => Some(S::Received),
            K::Copy => None,
        },
        (Step::SendBack, D::Ours, S::Received) => Some(S::SentBack),
        (Step::Cancel, _, open) if open.is_open() => Some(S::Cancelled),
        (Step::Reopen, D::Theirs, S::Refused | S::Cancelled) => Some(S::Asked),
        _ => None,
    }
}

/// The steps that fit a request, in the order a page offers them.
pub fn steps(what: (Direction, RequestKind), state: RequestState) -> impl Iterator<Item = Step> {
    Step::ALL
        .into_iter()
        .filter(move |step| after(what, state, *step).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [(Direction, RequestKind); 4] = [
        (Direction::Ours, RequestKind::Loan),
        (Direction::Ours, RequestKind::Copy),
        (Direction::Theirs, RequestKind::Loan),
        (Direction::Theirs, RequestKind::Copy),
    ];

    fn fit(what: (Direction, RequestKind), state: RequestState) -> Vec<Step> {
        steps(what, state).collect()
    }

    #[test]
    fn each_state_offers_only_the_steps_that_fit() {
        use Direction::{Ours, Theirs};
        use RequestKind::{Copy, Loan};
        use RequestState as S;
        use Step as T;
        assert_eq!(
            fit((Ours, Loan), S::Asked),
            [T::Approve, T::Refuse, T::Cancel]
        );
        assert_eq!(fit((Ours, Loan), S::Approved), [T::Ask, T::Cancel]);
        assert_eq!(
            fit((Ours, Loan), S::Sent),
            [T::Receive, T::PartnerAccepts, T::PartnerRefuses, T::Cancel]
        );
        assert_eq!(
            fit((Ours, Copy), S::Promised),
            [T::PartnerRefuses, T::Deliver, T::Cancel]
        );
        assert_eq!(fit((Ours, Loan), S::Received), [T::SendBack, T::Cancel]);
        assert_eq!(fit((Theirs, Loan), S::Approved), [T::Refuse, T::Cancel]);
        assert_eq!(
            fit((Theirs, Copy), S::Approved),
            [T::Deliver, T::Refuse, T::Cancel]
        );
        for what in EVERY {
            assert_eq!(fit(what, S::Delivered), []);
            assert_eq!(fit(what, S::SentBack), []);
            assert_eq!(fit(what, S::Refused), [T::Reopen]);
            assert_eq!(fit(what, S::Cancelled), [T::Reopen]);
        }
    }

    #[test]
    fn every_open_request_can_be_given_up_and_every_state_is_read_back() {
        for state in RequestState::ALL {
            assert_eq!(RequestState::from_name(state.as_str()), Some(state));
            for what in EVERY {
                let given_up = after(what, state, Step::Cancel);
                assert_eq!(given_up.is_some(), state.is_open(), "{state:?}");
            }
        }
        assert_eq!(RequestState::from_name("lent"), None);
    }

    #[test]
    fn a_partner_that_asks_us_is_never_asked() {
        for state in RequestState::ALL {
            for kind in [RequestKind::Loan, RequestKind::Copy] {
                for step in [
                    Step::Ask,
                    Step::PartnerAccepts,
                    Step::PartnerRefuses,
                    Step::Receive,
                    Step::SendBack,
                ] {
                    assert_eq!(after((Direction::Theirs, kind), state, step), None);
                }
            }
        }
    }
}
