// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of loans and renewals, charged to the patron's account
//! (docs/specs/circulation/rental-fees.md).

use elzevir_data::RuleKind;
use elzevir_domain::account::DebitType;
use elzevir_domain::calendar::Calendar;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rental_fee::{RentalFees, RentalPeriod, rental_fees};
use jiff::Zoned;
use rusqlite::Connection;

use crate::accounts::{Fee, add_fee};

/// The types of the debits of a loan, the fixed fee first.
const LOAN: [DebitType; 2] = [DebitType::Rent, DebitType::RentDaily];
/// The types of the debits of a renewal.
const RENEWAL: [DebitType; 2] = [DebitType::RentRenew, DebitType::RentDailyRenew];

/// Where a loan is made: the rules that lend the Item, and the branch of the desk when there
/// is one.
#[derive(Clone, Copy)]
pub(crate) struct LentBy<'a> {
    pub(crate) rules: &'a [CirculationRule],
    pub(crate) at: RuleScopeKey,
    pub(crate) desk: Option<BranchId>,
    /// The calendar of the branch whose rules lend the Item.
    pub(crate) calendar: &'a Calendar,
}

impl LentBy<'_> {
    /// What a loan from one moment to the other costs, or a renewal that moves the due date.
    pub(crate) fn fees(
        &self,
        (from, to): (&Zoned, &Zoned),
        policy: &CirculationPolicy,
    ) -> RentalFees {
        let open_days = policy
            .rental_skips_closed_days()
            .value
            .then_some(self.calendar);
        let period = RentalPeriod {
            from,
            to,
            open_days,
        };
        rental_fees(self.rules, &self.at, self.desk, period)
    }
}

/// Whether any rule charges for loans, so that a reading of many loans costs nothing in a
/// library that charges none.
pub(crate) fn any(rules: &[CirculationRule]) -> bool {
    rules.iter().any(|rule| {
        matches!(
            rule.kind,
            RuleKind::RentalFee | RuleKind::RentalFeeDaily | RuleKind::RentalFeeHourly
        )
    })
}

/// Charges the fees of a loan.
///
/// Koha: `C4::Circulation::AddIssuingCharge`, in `AddIssue`.
pub(crate) fn charge_loan(
    connection: &Connection,
    fees: RentalFees,
    whose: (PatronId, i64, Option<BranchId>),
    at: &str,
) -> rusqlite::Result<()> {
    charge(connection, fees, LOAN, whose, at)
}

/// Charges the fees of a renewal.
///
/// Koha: `C4::Circulation::AddIssuingCharge`, in `AddRenewal`.
pub(crate) fn charge_renewal(
    connection: &Connection,
    fees: RentalFees,
    whose: (PatronId, i64, Option<BranchId>),
    at: &str,
) -> rusqlite::Result<()> {
    charge(connection, fees, RENEWAL, whose, at)
}

fn charge(
    connection: &Connection,
    fees: RentalFees,
    kinds: [DebitType; 2],
    (patron, item, branch): (PatronId, i64, Option<BranchId>),
    at: &str,
) -> rusqlite::Result<()> {
    for (kind, amount) in kinds.into_iter().zip([fees.fixed, fees.by_time]) {
        let Some(amount) = amount else {
            continue;
        };
        let fee = Fee {
            patron,
            kind,
            amount,
            item: Some(item),
            branch,
            note: None,
        };
        add_fee(connection, &fee, at)?;
    }
    Ok(())
}
