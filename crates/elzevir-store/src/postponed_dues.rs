// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.postpone_dues`: the loans due on a day the library closed after lending them
//! (docs/specs/circulation/calendar.md, items 21 to 24).

use elzevir_app::calendar::{DuesOnClosedDays, PostponeDues};
use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_domain::calendar::Calendar;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::due_date::DaysMode;
use elzevir_domain::policy::CirculationPolicy;
use jiff::civil::Date;
use jiff::{ToSpan as _, Zoned};
use rusqlite::{Connection, params};

use crate::calendar::read_calendar;
use crate::circulation_rules::read_rules;
use crate::loans::{USE_DAYS_MODE, find_patron};
use crate::renewals::loan_of_item;
use crate::{CommandFailed, StoreError};

/// Most days looked ahead for an open one: a branch closed for longer has no day to give.
const LOOKED_AHEAD: i32 = 366;

/// A loan due on a closed day, and the same time of the next open day.
struct Late {
    loan: i64,
    item: ItemId,
    due: Zoned,
    postponed: Zoned,
}

/// The same time of the first day after `due` that `calendar` has open.
fn next_open(calendar: &Calendar, due: &Zoned) -> Option<Zoned> {
    let day = due
        .date()
        .series(1.day())
        .skip(1)
        .take(usize::try_from(LOOKED_AHEAD).ok()?)
        .find(|day| !calendar.is_closed(*day))?;
    due.with().date(day).build().ok()
}

/// The loans the calendar of `branch` decides, due from `now` on a day it is closed, in the
/// order of their due dates. Left out: loans whose rule counts every day, on which a closed day
/// is a due date like any other; on-site loans; and a book that a partner library wants back
/// before the next open day.
fn on_closed_days(
    connection: &Connection,
    branch: BranchId,
    (now, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Vec<Late>> {
    let calendar = read_calendar(connection, branch.0)?;
    let days: Vec<String> = connection
        .prepare(
            "SELECT DISTINCT substr(due, 1, 10) FROM loans
             WHERE on_site = 0 AND substr(due, 1, 10) >= ?1 ORDER BY 1",
        )?
        .query_map([now.date().to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let closed = days
        .into_iter()
        .filter(|day| day.parse::<Date>().is_ok_and(|day| calendar.is_closed(day)));
    let mut found = Vec::new();
    let mut rules = None;
    for day in closed {
        let rules = match &mut rules {
            Some(rules) => rules,
            none => none.insert(read_rules(connection)?),
        };
        let items: Vec<i64> = connection
            .prepare_cached(
                "SELECT item_id FROM loans
                 WHERE on_site = 0 AND substr(due, 1, 10) = ?1 ORDER BY due, id",
            )?
            .query_map([day], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for item in items {
            let Some(loan) = loan_of_item(connection, item, now.date())? else {
                continue;
            };
            if loan.rules_branch(None, policy) != branch || loan.due < *now {
                continue;
            }
            let Some((category, _)) = find_patron(connection, loan.patron)? else {
                continue;
            };
            let at = loan.rules_at(category, None, policy);
            if loan_rule(rules, &at, USE_DAYS_MODE).days_mode == DaysMode::Days {
                continue;
            }
            let Some(postponed) = next_open(&calendar, &loan.due) else {
                continue;
            };
            let wanted = crate::interlibrary::wanted_back(connection, loan.item, now)?;
            if wanted.is_some_and(|wanted| wanted < postponed) {
                continue;
            }
            found.push(Late {
                loan: loan.id,
                item: loan.item,
                due: loan.due,
                postponed,
            });
        }
    }
    Ok(found)
}

/// How many loans [`apply`] would postpone, and the first day.
pub(crate) fn count(
    connection: &Connection,
    branch: BranchId,
    at: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<Option<DuesOnClosedDays>> {
    let found = on_closed_days(connection, branch, at)?;
    Ok(found.first().map(|first| DuesOnClosedDays {
        loans: found.len(),
        first: first.due.date(),
    }))
}

/// Applies `circ.postpone_dues` inside the writer's transaction. It charges nothing and spends
/// no renewal.
///
/// Koha: `tools/batch_extend_due_dates.pl`, where the staff choose the loans and the date.
pub(crate) fn apply(
    connection: &Connection,
    asked: &PostponeDues,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let late = on_closed_days(connection, asked.branch, (&asked.at, policy)).map_err(storage)?;
    for loan in &late {
        connection
            .prepare_cached("UPDATE loans SET due = ?2 WHERE id = ?1")
            .and_then(|mut update| update.execute(params![loan.loan, loan.postponed.to_string()]))
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::DuesPostponed(
        late.into_iter().map(|loan| loan.item).collect(),
    )))
}
