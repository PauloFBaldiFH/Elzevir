// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's situation as the desk reads it, through the pool, from the same facts the
//! checkout, the renewal and the hold read in the writer
//! (docs/specs/circulation/patrons.md, items 37 to 44).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkout::{LimitQuery, patron_limit};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::{ItemPlaces, Places};
use elzevir_domain::situation::{SituationFacts, SituationLine, SituationSettings, situation};
use jiff::Zoned;
use rusqlite::Connection;

use crate::accounts::owed_for_loans;
use crate::circulation_rules::read_rules;
use crate::guarantors::family_debt;
use crate::holds::{current_holds, hold_patron};
use crate::loans::{current_loans, find_patron};
use crate::renewals::{balance, zoned};
use crate::restrictions::restricted;

/// How many loans of the patron were due before `now`, as the renewal compares them.
///
/// Koha: `Koha::Patron::has_overdues`.
pub(crate) fn overdue_loans(
    connection: &Connection,
    patron: PatronId,
    now: &Zoned,
) -> rusqlite::Result<usize> {
    let mut statement = connection.prepare_cached("SELECT due FROM loans WHERE patron_id = ?1")?;
    let dues = statement.query_map([patron.0], |row| zoned(&row.get::<_, String>(0)?, 0))?;
    let mut overdue = 0;
    for due in dues {
        overdue += usize::from(&due? < now);
    }
    Ok(overdue)
}

/// The situation of `patron` at the desk's `branch` at `now`, by `policy`; `None` for an
/// unknown patron.
///
/// The loan limit is the one a checkout at `branch` passes whatever the Item's policy, as
/// the checkout counts it for an Item of that branch, held there.
pub(crate) fn read(
    connection: &Connection,
    patron: PatronId,
    branch: BranchId,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<Vec<SituationLine>>> {
    let Some((category, expires)) = find_patron(connection, patron)? else {
        return Ok(None);
    };
    let today = now.date();
    let Some(hold) = hold_patron(connection, patron, (today, policy))? else {
        return Ok(None);
    };
    let policy = &crate::policy_exceptions::for_patron(connection, policy, patron, Some(branch))?;
    let rules = read_rules(connection)?;
    let loans = current_loans(connection, patron, (policy.loan_branches(), today))?;
    let there = Places {
        item: ItemPlaces {
            home: branch,
            holding: branch,
        },
        patron: crate::loan_branch::of_patron(connection, patron)?,
        desk: Some(branch),
    };
    let query = LimitQuery {
        branch: policy.loan_branches().now(&there),
        category,
        // Not read by the patron's limit.
        policy: elzevir_domain::catalog::PolicyId(0),
        on_site: false,
        switching_on_site: false,
        on_site_counts_as_normal: policy.on_site_counts_in_limit().value,
    };
    let spared = policy.debts_not_counted().value;
    let facts = SituationFacts {
        suspended: restricted(connection, patron, today)?,
        expired_on: (expires < today).then_some(expires),
        owed: owed_for_loans(connection, patron, spared)?,
        family: family_debt(connection, patron, spared)?,
        limit: patron_limit(&rules, &query, &loans),
        overdue: overdue_loans(connection, patron, now)?,
        balance: balance(connection, patron)?,
        hold,
        holds: current_holds(connection, patron, today)?.len(),
    };
    Ok(Some(situation(&facts, &SituationSettings::of(policy))))
}
