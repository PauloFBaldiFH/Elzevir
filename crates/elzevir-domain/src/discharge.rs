// SPDX-License-Identifier: GPL-3.0-or-later
//! When the library may state that a patron owes nothing
//! (docs/specs/circulation/discharge.md).

use crate::catalog::Money;

/// What the statement asks of the patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DischargeFacts {
    /// How many loans are in progress, consultations in the library included.
    pub loans: usize,
    /// What the outstanding debits add up to; unused credits are not taken from it.
    pub owed: Money,
}

/// What stops the statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DischargeObstacle {
    /// This many loans are in progress.
    Loans(usize),
    /// The patron owes this much.
    Debt(Money),
}

/// Everything that stops the statement, the loans first; empty when it may be issued.
///
/// Koha: `Koha::Patron::Discharge::can_be_discharged`.
#[must_use]
pub fn discharge_obstacles(facts: &DischargeFacts) -> Vec<DischargeObstacle> {
    let loans = (facts.loans > 0).then_some(DischargeObstacle::Loans(facts.loans));
    let debt = (facts.owed > Money(0)).then_some(DischargeObstacle::Debt(facts.owed));
    loans.into_iter().chain(debt).collect()
}

#[cfg(test)]
#[path = "discharge_oracle.rs"]
mod oracle;
