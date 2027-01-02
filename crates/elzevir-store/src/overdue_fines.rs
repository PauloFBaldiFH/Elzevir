// SPDX-License-Identifier: GPL-3.0-or-later
//! Overdue fines of loans still out and of late returns (docs/specs/circulation/account.md).

use elzevir_app::circulation_rules::{CirculationOutput, OverduesCharged};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::tasks::Unread;
use elzevir_domain::account::fine_rule;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::fine::{FineContext, calc_fine};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rule_branch::LoanBranches;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, Row};

use crate::accounts::{FineNow, OverdueLoan, charge_overdue};
use crate::calendar::read_calendar;
use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::left_unread::LeftUnread;
use crate::loan_branch::places;
use crate::loans::{USE_DAYS_MODE, find_patron};
use crate::renewals::zoned;
use crate::{CommandFailed, StoreError};

/// A loan whose fine is worked out.
pub(crate) struct LateLoan {
    /// `loans.id`.
    pub(crate) loan: i64,
    /// Who borrowed.
    pub(crate) patron: PatronId,
    /// The Item.
    pub(crate) item: i64,
    /// The branch whose rules and calendar count (docs/specs/circulation/branch-rules.md,
    /// item 4).
    pub(crate) branch: BranchId,
    /// The Item's circulation policy.
    pub(crate) policy: PolicyId,
    /// The Item's replacement price, in cents.
    pub(crate) replacement_price: Option<i64>,
    /// When it was due.
    pub(crate) due: Zoned,
}

/// When the fine is worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FineMoment {
    /// At a return: always charged, and a fine the daily run had grown is brought to it even
    /// when it is nothing. Koha: `_CalculateAndUpdateFine` with the `return_date` that
    /// `AddReturn` always gives.
    Return,
    /// At the renewal of a loan: always charged, and brought to nothing only while the loan is
    /// late (DEV-0057).
    Renewal,
    /// By the daily run: not on a day the branch is closed, unless
    /// `ChargeFinesOnClosedDays`. It leaves a fine now worth nothing to the return.
    DailyRun,
}

impl FineMoment {
    /// Whether a growing fine of a loan due at `due` stays as it was when the delay is worth
    /// nothing at `at` (docs/specs/circulation/account.md, item 5b).
    fn keeps_a_fine_worth_nothing(self, due: &Zoned, at: &Zoned) -> bool {
        match self {
            Self::Return => false,
            Self::Renewal => due >= at,
            Self::DailyRun => true,
        }
    }
}

/// Works out the loan's fine at `at` and charges it, or brings its growing fine to it; returns
/// the fine as it stands, or `None` when nothing was charged.
///
/// The rules, the calendar and the branch of the fine are those of `late.branch`. While the
/// date of the computer is in doubt nothing is worked out, at the desk too
/// (docs/specs/operations/clock.md, item 5).
///
/// Koha: `C4::Circulation::_CalculateAndUpdateFine`, `misc/cronjobs/fines.pl`.
pub(crate) fn update_overdue_fine(
    connection: &Connection,
    rules: &[CirculationRule],
    late: &LateLoan,
    at: &Zoned,
    (moment, policy): (FineMoment, &CirculationPolicy),
) -> rusqlite::Result<Option<FineNow>> {
    if crate::clock_hold::is_held(connection)? {
        return Ok(None);
    }
    let policy = &crate::policy_exceptions::at(connection, policy, Some(late.branch), None)?;
    let settings = policy.fine();
    if moment == FineMoment::DailyRun
        && !settings
            .daily_run_charges(read_calendar(connection, late.branch.0)?.is_closed(at.date()))
    {
        return Ok(None);
    }
    let Some(amount) = overdue_fine(connection, rules, late, (at, policy))? else {
        return Ok(None);
    };
    if amount.0 <= 0 && moment.keeps_a_fine_worth_nothing(&late.due, at) {
        return Ok(None);
    }
    let amount = Money(amount.0.max(0));
    let overdue = OverdueLoan {
        loan: late.loan,
        patron: late.patron,
        item: late.item,
        branch: Some(late.branch),
    };
    charge_overdue(
        connection,
        &overdue,
        amount,
        policy.debt().max_fine,
        &at.to_string(),
    )
}

/// The loan's fine at `at`, before `MaxFine`, by the rules and the calendar of
/// `late.branch`; `None` when the patron is gone.
///
/// Koha: `C4::Overdues::CalcFine`
pub(crate) fn overdue_fine(
    connection: &Connection,
    rules: &[CirculationRule],
    late: &LateLoan,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<Money>> {
    let Some((category, _)) = find_patron(connection, late.patron)? else {
        return Ok(None);
    };
    let policy = &crate::policy_exceptions::at(connection, policy, Some(late.branch), None)?;
    let settings = policy.fine();
    let scope = RuleScopeKey {
        branch: Some(late.branch),
        category: Some(category),
        policy: Some(late.policy),
    };
    let calendar = read_calendar(connection, late.branch.0)?;
    let rule = fine_rule(rules, &scope, loan_rule(rules, &scope, USE_DAYS_MODE).unit);
    // Only a fine that stops at the price of the Item asks what the policy says.
    let default_replacement_cost = if rule.cap_to_replacement_price {
        crate::loss_charges::price_of_item(connection, late.item)?
    } else {
        None
    };
    let computed = calc_fine(
        &late.due,
        at,
        &FineContext {
            rule: &rule,
            calendar: &calendar,
            fines_calendar: settings.calendar,
            include_grace: settings.include_grace,
            replacement_price: late.replacement_price.map(Money),
            default_replacement_cost,
            overdue_recall: crate::recalls::asked_back(connection, late.loan)?,
        },
    );
    Ok(Some(computed.amount))
}

/// The loans out whose Item is not lost, by patron and then in the order they were made.
fn loans_out(
    connection: &Connection,
    (branches, today): (LoanBranches, Date),
    left: &mut LeftUnread,
) -> rusqlite::Result<Vec<LateLoan>> {
    let mut statement = connection.prepare(
        "SELECT l.id, l.patron_id, l.item_id, i.policy_id, i.replacement_price_cents, l.due,
                i.home_branch, i.holding_branch, p.branch_id, l.branch_id
         FROM loans l JOIN items i ON i.id = l.item_id JOIN patrons p ON p.id = l.patron_id
         WHERE i.lost = 0
         ORDER BY l.patron_id, l.id",
    )?;
    let read = |row: &Row<'_>| {
        Ok(LateLoan {
            loan: row.get(0)?,
            patron: PatronId(row.get(1)?),
            item: row.get(2)?,
            branch: branches.of_loan(&places(row, 6)?),
            policy: current_policy(
                connection,
                ItemId(row.get(2)?),
                PolicyId(row.get(3)?),
                today,
            )?,
            replacement_price: row.get(4)?,
            due: zoned(&row.get::<_, String>(5)?, 5)?,
        })
    };
    let mut rows = statement.query([])?;
    let mut loans = Vec::new();
    while let Some(row) = rows.next()? {
        loans.extend(left.skip(Unread::Loan(row.get(0)?), read(row))?);
    }
    Ok(loans)
}

/// Applies `circ.charge_overdues`: brings the fine of every loan overdue at `at` to what
/// it is worth then. A loan that cannot be read is left (docs/specs/operations/tasks.md, item 6a).
///
/// Koha: `misc/cronjobs/fines.pl` (`Getoverdues`, `CalcFine`, `UpdateFine`), with the
/// patrons in order as `Getoverdues` sorts them, which matters under `MaxFine`.
pub(crate) fn charge_overdues(
    connection: &Connection,
    at: &Zoned,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let rules = read_rules(connection).map_err(storage)?;
    let mut charged = OverduesCharged::default();
    let of = (policy.loan_branches(), at.date());
    let mut left = LeftUnread::default();
    for late in loans_out(connection, of, &mut left).map_err(storage)? {
        if late.due >= *at {
            continue;
        }
        let run = (FineMoment::DailyRun, policy);
        let fine = left
            .alone(connection, Unread::Loan(late.loan), || {
                update_overdue_fine(connection, &rules, &late, at, run)
            })
            .map_err(storage)?;
        let Some(fine) = fine else { continue };
        charged.overdue += 1;
        charged.charged += usize::from(fine.is_some());
    }
    charged.unread = left.into_vec();
    Ok(WriteOutput::Circulation(
        CirculationOutput::OverduesCharged(charged),
    ))
}
