// SPDX-License-Identifier: GPL-3.0-or-later
//! Recall: a hold that asks for a loan to be returned sooner
//! (docs/specs/circulation/recall.md; ADR 0042; evolution card H-01a).

use elzevir_data::RuleKind;
use jiff::{Span, Zoned};

use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};

/// The days a recalled loan still has when no rule says, or says 0.
///
/// Koha: `Koha::Recalls::add_recall` (`$due_interval`).
pub const DEFAULT_INTERVAL: u32 = 5;

/// Whether the hold of a recall must be the first of its queue
/// (`circulation.recalls.recall_goes_first`; recall.md, items 8 and 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecallOrder {
    /// Only the first of the queue recalls, and the queue does not change.
    FirstRecalls,
    /// Any hold recalls, and the one that does goes to the front, as in Koha.
    RecallGoesFirst,
}

/// How the hold stands when the recall is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldStands {
    /// Suspended, or for a later day: its patron does not want the book now.
    NotNow,
    /// In the queue, after so many holds that want the book now.
    Behind(u32),
}

/// What the check reads of the record and of who holds.
#[derive(Debug, Clone)]
pub struct RecallFacts<'a> {
    /// The circulation rules.
    pub rules: &'a [CirculationRule],
    /// The branch whose rules decide the hold, the category of who holds, and the policy of
    /// the Item on loan.
    pub at: RuleScopeKey,
    /// How the hold stands.
    pub hold: HoldStands,
    /// The open recalls of the patron.
    pub open: u32,
    /// The open recalls of the patron on this record.
    pub open_on_record: u32,
    /// Whether the hold could take an Item that is not on loan.
    pub on_shelf: bool,
    /// Whether an Item the hold could take is on loan to somebody else.
    pub on_loan: bool,
    /// Whether this hold already recalled that loan.
    pub recalled: bool,
}

/// Why a loan may not be recalled; the first reason in the order of recall.md, item 7.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecallRefusal {
    /// The hold was set aside, filled or cancelled.
    #[error("the hold is not in the queue")]
    NotInQueue,
    /// The hold is suspended or for a later day.
    #[error("the hold does not want the book now")]
    NotNow,
    /// `recalls_allowed` has no value, or is 0.
    #[error("the rules allow no recall")]
    NotAllowed {
        /// The rule that says 0, with its scope; `None` when no rule says anything. Boxed so
        /// that the refusal stays small.
        rule: Option<Box<CirculationRule>>,
    },
    /// The patron has as many open recalls as the rule allows.
    #[error("the patron already has {open} open recalls")]
    TooMany {
        /// The open recalls of the patron.
        open: u32,
        /// The `recalls_allowed` rule.
        rule: Box<CirculationRule>,
    },
    /// The patron has as many open recalls on the record as the rule allows.
    #[error("the patron already has {open} open recalls on this title")]
    TooManyOnRecord {
        /// The open recalls of the patron on the record.
        open: u32,
        /// The `recalls_per_record` rule; `None` when no rule says anything, which is 0.
        rule: Option<Box<CirculationRule>>,
    },
    /// `on_shelf_recalls` is "all" and the hold could take an Item that is not on loan.
    #[error("a copy is on the shelf")]
    OnShelf {
        /// The rule.
        rule: Box<CirculationRule>,
    },
    /// No Item the hold could take is on loan to somebody else.
    #[error("nothing is on loan")]
    NothingOnLoan,
    /// This hold already recalled that loan.
    #[error("this hold already asked for the loan to be returned")]
    AlreadyRecalled,
    /// Other holds come first, and a recall does not pass them.
    #[error("{ahead} holds come first")]
    NotFirst {
        /// How many holds that want the book now come first.
        ahead: u32,
    },
}

/// Whether the hold in `facts` may recall the loan.
///
/// # Errors
///
/// [`RecallRefusal`] with the first reason.
///
/// Koha: `Koha::Item::can_be_recalled` and `Koha::Biblio::can_be_recalled`, which know no
/// queue: the order of the holds is the Elzevir's (ADR 0042, item 3).
pub fn can_recall(facts: &RecallFacts<'_>, order: RecallOrder) -> Result<(), RecallRefusal> {
    let HoldStands::Behind(ahead) = facts.hold else {
        return Err(RecallRefusal::NotNow);
    };
    let rule = |kind| effective_rule(facts.rules, kind, &facts.at);
    let number = |rule: Option<&CirculationRule>| rule.map_or(0, |rule| perl_whole(&rule.value));
    let allowed = rule(RuleKind::RecallsAllowed);
    let Some(allows) = allowed.filter(|rule| number(Some(*rule)) > 0) else {
        return Err(RecallRefusal::NotAllowed {
            rule: allowed.cloned().map(Box::new),
        });
    };
    if facts.open >= number(Some(allows)) {
        return Err(RecallRefusal::TooMany {
            open: facts.open,
            rule: Box::new(allows.clone()),
        });
    }
    let on_record = rule(RuleKind::RecallsPerRecord);
    if facts.open_on_record >= number(on_record) {
        return Err(RecallRefusal::TooManyOnRecord {
            open: facts.open_on_record,
            rule: on_record.cloned().map(Box::new),
        });
    }
    if let Some(all) = rule(RuleKind::OnShelfRecalls).filter(|rule| rule.value.as_str() == "all")
        && facts.on_shelf
    {
        return Err(RecallRefusal::OnShelf {
            rule: Box::new(all.clone()),
        });
    }
    if !facts.on_loan {
        return Err(RecallRefusal::NothingOnLoan);
    }
    if facts.recalled {
        return Err(RecallRefusal::AlreadyRecalled);
    }
    if ahead > 0 && order == RecallOrder::FirstRecalls {
        return Err(RecallRefusal::NotFirst { ahead });
    }
    Ok(())
}

/// The days a recalled loan still has, by the rule at `at`: the branch where the hold is picked
/// up, the category of the borrower and the policy of the Item.
///
/// Koha: `Koha::Recalls::add_recall` (`recall_due_date_interval`).
#[must_use]
pub fn interval(rules: &[CirculationRule], at: &RuleScopeKey) -> u32 {
    effective_rule(rules, RuleKind::RecallDueDateInterval, at)
        .map(|rule| perl_whole(&rule.value))
        .filter(|days| *days > 0)
        .unwrap_or(DEFAULT_INTERVAL)
}

/// The sooner due date of a loan due at `due`, recalled at `now`: the same hour, `days` days
/// from today. `None` when the loan is already due by then, and keeps its date.
///
/// Koha: `Koha::Recalls::add_recall`, which counts plain days and skips no closed day.
#[must_use]
pub fn sooner_due(now: &Zoned, due: &Zoned, days: u32) -> Option<Zoned> {
    // A day past the calendar is later than any due date, so the loan keeps its own.
    let ahead = Span::new().try_days(days).ok()?;
    let day = now.date().checked_add(ahead).ok()?;
    let sooner = day
        .to_datetime(due.time())
        .to_zoned(due.time_zone().clone());
    sooner.ok().filter(|sooner| sooner < due)
}

#[cfg(test)]
mod tests;
