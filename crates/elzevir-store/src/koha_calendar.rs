// SPDX-License-Identifier: GPL-3.0-or-later
//! `patrons.migrate_koha_calendar`: each row of Koha's calendar and opening hours set in
//! the same branch's calendar as `circ.change_calendar` sets it
//! (docs/specs/migration/koha-cutover.md, items 7b and 7b.1).

use std::collections::BTreeMap;

use elzevir_app::calendar::CalendarChange;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{
    HolidayLeftover, HoursLeftover, KohaCalendarBatch, KohaCalendarMigrated, hours_name,
};
use elzevir_app::patrons::PatronOutput;
use elzevir_domain::catalog::BranchId;
use rusqlite::Connection;

use crate::CommandFailed;
use crate::places::{Coded, by_code};

/// Sets every entry whose branch the Elzevir has; an entry it cannot take is left out alone.
pub(crate) fn apply(
    connection: &Connection,
    batch: &KohaCalendarBatch,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaCalendarMigrated::default();
    let codes = (batch.holidays.iter().map(|holiday| &holiday.branch))
        .chain(batch.hours.iter().map(|day| &day.branch));
    let mut branches: BTreeMap<&str, Option<i64>> = BTreeMap::new();
    for code in codes {
        if !branches.contains_key(code.as_str()) {
            branches.insert(code, by_code(connection, Coded::Branch, code)?);
        }
    }
    let branch_of = |code: &str| branches.get(code).copied().flatten();
    for day in &batch.hours {
        if let Some(branch) = branch_of(&day.branch) {
            crate::calendar::set_day(connection, branch, day.weekday, Some(day.hours))?;
            done.hours += 1;
        } else {
            done.hours_left.push((
                hours_name(&day.branch, day.weekday),
                HoursLeftover::UnknownBranch,
            ));
        }
    }
    for holiday in &batch.holidays {
        let Some(branch) = branch_of(&holiday.branch) else {
            done.left
                .push((holiday.table, holiday.id, HolidayLeftover::UnknownBranch));
            continue;
        };
        let change = CalendarChange {
            branch: BranchId(branch),
            action: holiday.action.clone(),
        };
        match crate::calendar::change(connection, &change) {
            Ok(_) => done.holidays += 1,
            // The plan already checked the entry; a refusal here is the writer's own.
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(_))) => {
                done.left
                    .push((holiday.table, holiday.id, HolidayLeftover::BadDate));
            }
            Err(other) => return Err(other),
        }
    }
    Ok(PatronOutput::KohaCalendarMigrated(done))
}
