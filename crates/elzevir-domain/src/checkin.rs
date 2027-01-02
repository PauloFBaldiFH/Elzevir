// SPDX-License-Identifier: GPL-3.0-or-later
//! What a checkin does to an Item: whether its loan ends, whether it is found, and where
//! it must go next (docs/specs/circulation/check-in.md).
//!
//! Fines, suspensions and the hold an Item answers are worked out by their own modules; the
//! checkin only learns whether a hold keeps the Item here.

use jiff::Zoned;

use crate::catalog::BranchId;
use crate::rotation::MoveReason;
use crate::rule_branch::{ItemPlaces, ReturnAt};

/// Where an Item goes back to after a checkin (the `returnbranch` rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnPolicy {
    /// To its home branch (`homebranch`, the default).
    Home,
    /// To the branch that held it before the checkin (`holdingbranch`).
    Holding,
    /// It stays where it was returned (`noreturn`).
    Stays,
    /// To the branch of its stage on a rotation, whatever the rule says
    /// (docs/specs/circulation/rotation.md, item 12).
    Rotates(BranchId, MoveReason),
    /// To the branch with the fewest Items for its limit (item 21 there).
    Emptiest(BranchId),
}

impl ReturnPolicy {
    /// The policy for a stored `returnbranch` value; no rule means home.
    ///
    /// `share_returns` says whether the desk's branch and the home branch of the Item are in a
    /// group that shares returns: `returnbylibrarygroup` keeps the Item at the desk then, and
    /// sends it home otherwise.
    ///
    /// Koha: `C4::Circulation::AddReturn` (`validate_float_sibling`).
    #[must_use]
    pub fn from_rule(value: Option<&str>, share_returns: bool) -> Self {
        match value {
            Some("returnbylibrarygroup") if share_returns => Self::Stays,
            Some("holdingbranch") => Self::Holding,
            Some("noreturn") => Self::Stays,
            _ => Self::Home,
        }
    }
}

/// Why an Item must go to another branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferReason {
    /// Back to its home branch (Koha: `ReturnToHome`).
    ReturnToHome,
    /// Back to the branch that held it (Koha: `ReturnToHolding`).
    ReturnToHolding,
    /// On to the next stage of its rotation, or to the one it is at (Koha:
    /// `StockrotationAdvance` and `StockrotationRepatriation`).
    Rotation(MoveReason),
    /// To the branch with the fewest Items for its limit (Koha: `LibraryFloatLimit`).
    ItemLimit,
}

/// A transfer of the Item that has not arrived yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTransfer {
    /// Where it was sent from.
    pub from: BranchId,
    /// Where it must arrive.
    pub to: BranchId,
    /// Whether it travels for a hold to be picked up there (Koha: the reason `Reserve`).
    pub for_hold: bool,
}

/// The library's settings for checkins, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckinSettings {
    /// `BlockReturnOfWithdrawnItems` (Koha: on).
    pub block_withdrawn: bool,
    /// `BlockReturnOfLostItems` (Koha: off).
    pub block_lost: bool,
    /// `AllowReturnToBranch` (Koha: any): at which branches the Item may be returned.
    pub return_at: ReturnAt,
    /// `AutomaticItemReturn` (Koha: on): send the Item back at once instead of only saying
    /// it needs to go.
    pub automatic_return: bool,
}

impl CheckinSettings {
    /// The same settings for the return that a checkout to another patron makes: the Item
    /// stays at the desk, so nothing sends it away, and the loan that follows finds it, so
    /// a lost status does not hold its return. Whether this branch takes the return was
    /// asked by the checkout ([`crate::checkout::LoanHolder::AnotherPatronElsewhere`]).
    #[must_use]
    pub const fn at_checkout(self) -> Self {
        Self {
            block_lost: false,
            return_at: ReturnAt::Anywhere,
            automatic_return: false,
            ..self
        }
    }

    /// The same settings for an Item that already came back, at a desk without a server:
    /// nothing holds its return (docs/specs/circulation/offline.md, item 20).
    #[must_use]
    pub const fn of_the_past(self) -> Self {
        Self {
            block_withdrawn: false,
            block_lost: false,
            return_at: ReturnAt::Anywhere,
            ..self
        }
    }
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for CheckinSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().checkin()
    }
}

/// What the checkin reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckinFacts {
    /// The branch of the desk.
    pub desk: BranchId,
    /// The Item's home branch.
    pub home: BranchId,
    /// The branch that holds the Item before the checkin.
    pub holding: BranchId,
    /// The Item's `withdrawn` status.
    pub withdrawn: i64,
    /// The Item's `lost` status.
    pub lost: i64,
    /// When the current loan is due, if the Item is on loan.
    pub due: Option<Zoned>,
    /// The Item's transfer that has not arrived, if any.
    pub transfer: Option<OpenTransfer>,
    /// The `returnbranch` rule.
    pub policy: ReturnPolicy,
    /// The Item answers a hold, so it is not sent back (Koha: `ResFound`).
    pub held: bool,
    /// A branch transfer limit forbids the Item to go from the desk's branch to the branch
    /// it returns to, [`return_branch`] (docs/specs/circulation/transfers.md, item 12).
    pub return_blocked: bool,
    /// When.
    pub at: Zoned,
}

/// Where the Item goes after the checkin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// It stays at the desk's branch.
    Stays,
    /// It is sent to `to` now (`AutomaticItemReturn`).
    Sent {
        /// Where.
        to: BranchId,
        /// Why.
        reason: TransferReason,
    },
    /// It must go to `to`, and the staff decide when (Koha: `NeedsTransfer`).
    Needs {
        /// Where.
        to: BranchId,
        /// Why.
        reason: TransferReason,
    },
    /// Its open transfer arrived here (Koha: `TransferArrived`).
    Arrived {
        /// Where it came from.
        from: BranchId,
    },
    /// It is in transit to another branch and was returned here (Koha: `WrongTransfer`).
    WrongBranch {
        /// Where it should be.
        to: BranchId,
    },
}

/// What happens to the Item's loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanOutcome {
    /// There was no loan (Koha: `NotIssued`).
    NotOnLoan,
    /// The loan ends.
    Ended {
        /// It was due before the checkin.
        overdue: bool,
    },
    /// The Item is lost and `BlockReturnOfLostItems` keeps its loan.
    KeptLost,
}

/// What happens to a lost Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostOutcome {
    /// It was not lost.
    NotLost,
    /// It was lost and is found (Koha: `WasLost`).
    Found,
    /// It was lost and stays lost (`BlockReturnOfLostItems`).
    StaysLost,
}

/// What a checkin does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkin {
    /// The loan.
    pub loan: LoanOutcome,
    /// The lost status.
    pub lost: LostOutcome,
    /// Where the Item goes next.
    pub destination: Destination,
}

/// Why a checkin did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CheckinRefusal {
    /// The Item is withdrawn and `BlockReturnOfWithdrawnItems` is on.
    #[error("the item is withdrawn")]
    Withdrawn,
    /// The network does not take the Item back at the desk's branch (Koha: `Wrongbranch`
    /// under `AllowReturnToBranch`).
    #[error("the item is returned at {return_to:?}, not here")]
    ReturnElsewhere {
        /// Where it should be returned.
        return_to: BranchId,
    },
    /// A branch transfer limit forbids the Item to go back from here (Koha: `Wrongbranch`).
    #[error("the item may not travel from this branch to {return_to:?}")]
    TransferLimit {
        /// Where it should be returned.
        return_to: BranchId,
    },
}

/// The branch the Item returns to after a checkin at `desk`, by its `returnbranch` rule.
///
/// Koha: `Koha::CirculationRules::get_return_branch_policy`, in `AddReturn`.
#[must_use]
pub const fn return_branch(
    policy: ReturnPolicy,
    desk: BranchId,
    home: BranchId,
    holding: BranchId,
) -> BranchId {
    match policy {
        ReturnPolicy::Home => home,
        ReturnPolicy::Holding => holding,
        ReturnPolicy::Stays => desk,
        ReturnPolicy::Rotates(to, _) | ReturnPolicy::Emptiest(to) => to,
    }
}

/// What a checkin does to the Item described by `facts`.
///
/// # Errors
///
/// [`CheckinRefusal::Withdrawn`] for a withdrawn Item when the settings block its return;
/// [`CheckinRefusal::ReturnElsewhere`] when the network takes it back only at other branches;
/// [`CheckinRefusal::TransferLimit`] when the Item may not go back from the desk's branch.
///
/// Koha: `C4::Circulation::AddReturn`, with `AllowReturnToBranch` and branch transfer limits
/// as `CanBookBeReturned` reads them (its last refusal is the one said); without recalls. Holds, fines and suspensions are decided elsewhere.
pub fn checkin(
    facts: &CheckinFacts,
    settings: &CheckinSettings,
) -> Result<Checkin, CheckinRefusal> {
    if facts.withdrawn != 0 && settings.block_withdrawn {
        return Err(CheckinRefusal::Withdrawn);
    }
    let places = ItemPlaces {
        home: facts.home,
        holding: facts.holding,
    };
    let elsewhere = settings.return_at.refused(places, facts.desk);
    let return_to = return_branch(facts.policy, facts.desk, facts.home, facts.holding);
    if facts.return_blocked && return_to != facts.desk {
        return Err(CheckinRefusal::TransferLimit { return_to });
    }
    if let Some(return_to) = elsewhere {
        return Err(CheckinRefusal::ReturnElsewhere { return_to });
    }
    let lost = match (facts.lost != 0, settings.block_lost) {
        (false, _) => LostOutcome::NotLost,
        (true, false) => LostOutcome::Found,
        (true, true) => LostOutcome::StaysLost,
    };
    let loan = match &facts.due {
        None => LoanOutcome::NotOnLoan,
        Some(_) if lost == LostOutcome::StaysLost => LoanOutcome::KeptLost,
        Some(due) => LoanOutcome::Ended {
            overdue: *due < facts.at,
        },
    };
    let reason = match facts.policy {
        ReturnPolicy::Home => Some(TransferReason::ReturnToHome),
        ReturnPolicy::Holding => Some(TransferReason::ReturnToHolding),
        ReturnPolicy::Stays => None,
        ReturnPolicy::Rotates(_, why) => Some(TransferReason::Rotation(why)),
        ReturnPolicy::Emptiest(_) => Some(TransferReason::ItemLimit),
    };
    // An Item that arrives for a hold no longer there goes back in the same reading: the
    // return rules decide, as if it had not travelled (check-in.md, item 8a).
    // Koha: `AddReturn` (`$validTransfer`).
    let travels = (facts.transfer)
        .filter(|transfer| !(transfer.to == facts.desk && transfer.for_hold && !facts.held));
    let arrived = facts.transfer.filter(|transfer| transfer.to == facts.desk);
    let destination = match (travels, reason) {
        (Some(transfer), _) if transfer.to == facts.desk => Destination::Arrived {
            from: transfer.from,
        },
        (Some(transfer), _) => Destination::WrongBranch { to: transfer.to },
        (None, Some(reason))
            if return_to != facts.desk
                && !facts.held
                && loan != LoanOutcome::KeptLost
                && lost != LostOutcome::StaysLost =>
        {
            // The plan of a rotation is the library's order to send it.
            if settings.automatic_return || matches!(reason, TransferReason::Rotation(_)) {
                Destination::Sent {
                    to: return_to,
                    reason,
                }
            } else {
                Destination::Needs {
                    to: return_to,
                    reason,
                }
            }
        }
        (None, _) => arrived.map_or(Destination::Stays, |transfer| Destination::Arrived {
            from: transfer.from,
        }),
    };
    Ok(Checkin {
        loan,
        lost,
        destination,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: BranchId = BranchId(1);
    const DESK: BranchId = BranchId(2);
    const OTHER: BranchId = BranchId(3);

    fn at(day: i8) -> Zoned {
        jiff::civil::date(2026, 11, day)
            .at(10, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap()
    }

    fn facts() -> CheckinFacts {
        CheckinFacts {
            desk: DESK,
            home: HOME,
            holding: OTHER,
            withdrawn: 0,
            lost: 0,
            due: Some(at(20)),
            transfer: None,
            policy: ReturnPolicy::Home,
            held: false,
            return_blocked: false,
            at: at(19),
        }
    }

    fn run(facts: &CheckinFacts) -> Checkin {
        checkin(facts, &CheckinSettings::default()).unwrap()
    }

    #[test]
    fn a_transfer_limit_refuses_the_return_unless_the_item_stays() {
        let blocked = CheckinFacts {
            return_blocked: true,
            ..facts()
        };
        assert_eq!(
            checkin(&blocked, &CheckinSettings::default()),
            Err(CheckinRefusal::TransferLimit { return_to: HOME })
        );
        // Even an Item a hold wants is refused, as in Koha.
        let held = CheckinFacts {
            held: true,
            ..blocked.clone()
        };
        assert!(checkin(&held, &CheckinSettings::default()).is_err());
        let stays = CheckinFacts {
            policy: ReturnPolicy::Stays,
            ..blocked
        };
        assert!(checkin(&stays, &CheckinSettings::default()).is_ok());
    }

    #[test]
    fn an_item_that_answers_a_hold_stays() {
        let held = run(&CheckinFacts {
            held: true,
            ..facts()
        });
        assert_eq!(held.destination, Destination::Stays);
    }

    #[test]
    fn a_loan_ends_and_the_item_goes_home() {
        let done = run(&facts());
        assert_eq!(done.loan, LoanOutcome::Ended { overdue: false });
        assert_eq!(
            done.destination,
            Destination::Sent {
                to: HOME,
                reason: TransferReason::ReturnToHome
            }
        );
        let late = run(&CheckinFacts {
            at: at(21),
            ..facts()
        });
        assert_eq!(late.loan, LoanOutcome::Ended { overdue: true });
        let manual = checkin(
            &facts(),
            &CheckinSettings {
                automatic_return: false,
                ..CheckinSettings::default()
            },
        )
        .unwrap();
        assert_eq!(
            manual.destination,
            Destination::Needs {
                to: HOME,
                reason: TransferReason::ReturnToHome
            }
        );
    }

    #[test]
    fn the_return_rule_chooses_where_the_item_goes() {
        let holding = run(&CheckinFacts {
            policy: ReturnPolicy::Holding,
            ..facts()
        });
        assert_eq!(
            holding.destination,
            Destination::Sent {
                to: OTHER,
                reason: TransferReason::ReturnToHolding
            }
        );
        let stays = run(&CheckinFacts {
            policy: ReturnPolicy::Stays,
            ..facts()
        });
        assert_eq!(stays.destination, Destination::Stays);
        let at_home = run(&CheckinFacts {
            desk: HOME,
            ..facts()
        });
        assert_eq!(at_home.destination, Destination::Stays);
        assert_eq!(ReturnPolicy::from_rule(None, false), ReturnPolicy::Home);
        assert_eq!(
            ReturnPolicy::from_rule(Some("returnbylibrarygroup"), false),
            ReturnPolicy::Home
        );
    }

    #[test]
    fn an_item_not_on_loan_is_still_checked_in() {
        let done = run(&CheckinFacts {
            due: None,
            ..facts()
        });
        assert_eq!(done.loan, LoanOutcome::NotOnLoan);
        assert!(matches!(done.destination, Destination::Sent { .. }));
    }

    #[test]
    fn open_transfers_arrive_or_stay_on_their_way() {
        let arrived = run(&CheckinFacts {
            due: None,
            transfer: Some(OpenTransfer {
                from: OTHER,
                to: DESK,
                for_hold: false,
            }),
            ..facts()
        });
        assert_eq!(arrived.destination, Destination::Arrived { from: OTHER });
        let wrong = run(&CheckinFacts {
            due: None,
            transfer: Some(OpenTransfer {
                from: OTHER,
                to: HOME,
                for_hold: false,
            }),
            ..facts()
        });
        assert_eq!(wrong.destination, Destination::WrongBranch { to: HOME });
    }

    #[test]
    fn withdrawn_and_lost_items_follow_the_settings() {
        let withdrawn = CheckinFacts {
            withdrawn: 1,
            ..facts()
        };
        assert_eq!(
            checkin(&withdrawn, &CheckinSettings::default()),
            Err(CheckinRefusal::Withdrawn)
        );
        let allowed = CheckinSettings {
            block_withdrawn: false,
            ..CheckinSettings::default()
        };
        assert!(matches!(
            checkin(&withdrawn, &allowed).unwrap().loan,
            LoanOutcome::Ended { .. }
        ));
        let lost = CheckinFacts { lost: 2, ..facts() };
        let found = run(&lost);
        assert_eq!(found.lost, LostOutcome::Found);
        assert!(matches!(found.loan, LoanOutcome::Ended { .. }));
        let blocked = checkin(
            &lost,
            &CheckinSettings {
                block_lost: true,
                ..CheckinSettings::default()
            },
        )
        .unwrap();
        assert_eq!(
            (blocked.loan, blocked.lost),
            (LoanOutcome::KeptLost, LostOutcome::StaysLost)
        );
        assert_eq!(blocked.destination, Destination::Stays);
    }
}
