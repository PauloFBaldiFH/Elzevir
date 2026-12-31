// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's situation: everything that stops or conditions serving them, in one list
//! (docs/specs/circulation/patrons.md, items 37 to 44).
//!
//! The list has no logic of its own. Each line is what the operation's own check answers
//! for the patron, asked without an Item: the checkout check with an Item that stops
//! nothing, the renewal blocks that hold for every loan, and the hold check of the patron.
//! So the list and the decision of the operation never disagree for the same situation.

use jiff::civil::Date;

use crate::catalog::Money;
use crate::checkout::{
    Alert, CheckoutFacts, CheckoutSettings, Confirm, FamilyDebt, Impossible, ItemFacts, TooMany,
    check_checkout,
};
use crate::hold::{HoldPatron, HoldRefusal, HoldSettings, check_patron};
use crate::policy::{CirculationPolicy, HoldPlacer};
use crate::renewal::{RenewalRefusal, RenewalSettings, patron_blocks};
use crate::suspension::SuspensionEnd;

/// What the situation reads of the patron, the same facts the operations read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SituationFacts {
    /// The patron's suspension, while it holds today.
    pub suspended: Option<SuspensionEnd>,
    /// The day the patron's registration expired, when it has expired today.
    pub expired_on: Option<Date>,
    /// What the patron owes: the outstanding debits.
    pub owed: Money,
    /// What the patron's family owes.
    pub family: FamilyDebt,
    /// The limit on every loan at the desk's branch the patron has reached, from
    /// [`crate::checkout::patron_limit`].
    pub limit: Option<TooMany>,
    /// Whether any loan of the patron is overdue now.
    pub overdue: usize,
    /// The patron's balance: debits less unused credits, as the renewal and the hold read
    /// it.
    pub balance: Money,
    /// The patron as the hold check sees them.
    pub hold: HoldPatron,
    /// How many holds the patron has.
    pub holds: usize,
}

/// The settings each operation decides with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SituationSettings {
    /// The checkout's.
    pub checkout: CheckoutSettings,
    /// The renewal's.
    pub renewal: RenewalSettings,
    /// The hold's, for a hold the staff place.
    pub hold: HoldSettings,
}

impl SituationSettings {
    /// The settings of `policy`, as the desk's operations take them.
    #[must_use]
    pub const fn of(policy: &CirculationPolicy) -> Self {
        Self {
            checkout: policy.checkout(),
            renewal: policy.renewal(),
            hold: policy.hold(HoldPlacer::Staff),
        }
    }
}

/// What the checkout check answers for the patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutLine {
    /// Nothing is lent.
    Impossible(Impossible),
    /// A checkout asks to confirm, or for a desk exception when
    /// [`Confirm::needs_exception`].
    Confirm(Confirm),
    /// A checkout goes through with a warning.
    Alert(Alert),
}

/// One line of the patron's situation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SituationLine {
    /// What stops or conditions a checkout.
    Checkout(CheckoutLine),
    /// What stops every renewal.
    Renewal(RenewalRefusal),
    /// What stops every hold the staff place.
    Hold(HoldRefusal),
}

/// The patron's situation: the checkout's lines, then the renewal's, then the hold's, each
/// in Koha's order. An empty list says the patron is in good standing.
#[must_use]
pub fn situation(facts: &SituationFacts, settings: &SituationSettings) -> Vec<SituationLine> {
    // An Item that stops nothing: on the shelf, for loan, held for no one.
    let check = check_checkout(
        &CheckoutFacts {
            suspended: facts.suspended,
            overdue: facts.overdue,
            expired_on: facts.expired_on,
            owed: facts.owed,
            family: facts.family,
            item: ItemFacts::default(),
            too_many: facts.limit.clone(),
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            pieces_missing: None,
            apart: None,
        },
        &settings.checkout,
    );
    let checkout = check
        .impossible
        .into_iter()
        .map(CheckoutLine::Impossible)
        .chain(check.confirm.into_iter().map(CheckoutLine::Confirm))
        .chain(check.alerts.into_iter().map(CheckoutLine::Alert))
        .map(SituationLine::Checkout);
    let renewal = patron_blocks(
        &settings.renewal,
        facts.suspended.is_some(),
        false,
        facts.overdue > 0,
        settings.renewal.debt(facts.balance, facts.owed),
    )
    .err()
    .map(SituationLine::Renewal);
    let hold = check_patron(&facts.hold, facts.holds, &settings.hold)
        .err()
        .map(SituationLine::Hold);
    checkout.chain(renewal).chain(hold).collect()
}

impl SituationLine {
    /// Whether the line stops the operation, rather than asking to confirm or warning.
    #[must_use]
    pub const fn stops(&self) -> bool {
        matches!(
            self,
            Self::Checkout(CheckoutLine::Impossible(_)) | Self::Renewal(_) | Self::Hold(_)
        )
    }
}

#[cfg(test)]
#[path = "situation_tests.rs"]
mod tests;
