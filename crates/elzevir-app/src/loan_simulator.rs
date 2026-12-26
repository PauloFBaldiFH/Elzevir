// SPDX-License-Identifier: GPL-3.0-or-later
//! Saying what a checkout would give, by the same resolution and the same functions as the
//! checkout itself and without writing anything (docs/specs/circulation/loan-simulator.md).

use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use jiff::Zoned;

use crate::circulation_rules::CirculationRefusal;
use crate::staff::StaffId;

/// Who would borrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Borrower {
    /// This patron, with their loans, debts and restrictions.
    Patron(PatronId),
    /// Anyone of this category.
    Category(PatronCategoryId),
}

/// What would be lent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lent {
    /// The Item with this barcode, where it is now.
    Item(String),
    /// Any Item of this circulation policy, held by the branch of the desk.
    Policy(PolicyId),
}

/// The checkout to simulate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulatedLoan {
    /// Who would borrow.
    pub borrower: Borrower,
    /// What would be lent.
    pub lent: Lent,
    /// The branch of the desk.
    pub desk: BranchId,
    /// The account that would lend, whose reach counts where the branches are kept apart; none
    /// for a loan nobody in particular makes.
    pub by: Option<StaffId>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What the checkout would answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It would lend.
    Lends,
    /// It would refuse, or ask the desk to confirm first, for these reasons.
    Stops(CirculationRefusal),
    /// The rule lets nothing be lent in this case, whoever the patron is.
    NoLoans,
    /// The rules lend, and the rest depends on the patron and the Item.
    ByTheRules,
}

/// What a simulation found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulated {
    /// Whose rules apply: the branch that holds the Item, the patron's category and the
    /// Item's policy.
    pub scope: RuleScopeKey,
    /// What the checkout would answer.
    pub answer: Answer,
    /// When the loan would be due; `None` when the rules and the calendar give no date.
    pub due: Option<Zoned>,
    /// When it would be due if the branch never closed, where that is another moment.
    pub without_closed_days: Option<Zoned>,
}

/// Why there is nothing to simulate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NothingToSimulate {
    /// No patron with that number.
    UnknownPatron,
    /// No Item with that barcode.
    UnknownBarcode,
}
