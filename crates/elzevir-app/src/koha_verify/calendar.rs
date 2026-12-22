// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's calendar against each branch's calendar in the Elzevir
//! (docs/specs/migration/koha-verification.md, items 19 and 19a).

use std::collections::BTreeSet;

use crate::calendar::HolidayWhen;
use crate::koha_migration::{HolidayTable, KohaPlan, holiday_name, hours_name};

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};

/// Whether an entry of the Elzevir is of the kind the Koha table holds.
const fn of_table(when: HolidayWhen, table: HolidayTable) -> bool {
    matches!(
        (when, table),
        (
            HolidayWhen::Weekly(_) | HolidayWhen::Annual(_),
            HolidayTable::Repeatable
        ) | (HolidayWhen::Dated(..), HolidayTable::Special)
    )
}

pub(super) fn holidays(plan: &KohaPlan, found: &Footprint, table: HolidayTable) -> TableCheck {
    let mut check = TableCheck::new(match table {
        HolidayTable::Repeatable => Table::RepeatableHolidays,
        HolidayTable::Special => Table::SpecialHolidays,
    });
    for (_, id, why) in plan.holidays_left.iter().filter(|left| left.0 == table) {
        check.in_dump += 1;
        check.explain(Cause::Holiday(*why), &id.to_string());
    }
    let mut seen = BTreeSet::new();
    for holiday in plan
        .holidays
        .iter()
        .filter(|holiday| holiday.table == table)
    {
        check.in_dump += 1;
        let number = holiday.id.to_string();
        let (Some(when), Some(text)) = (holiday.when(), holiday.text()) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        let name = holiday_name(&when);
        let stored = found.holidays.get(&holiday.branch).and_then(|entries| {
            entries
                .iter()
                .find(|entry| holiday_name(&entry.when) == name)
        });
        seen.insert((holiday.branch.clone(), name));
        let Some(stored) = stored else {
            if found.branches.contains_key(&holiday.branch) {
                check.differ(&number, Unexplained::Missing);
            } else {
                check.explain(Cause::UnknownBranch(holiday.branch.clone()), &number);
            }
            continue;
        };
        check.arrived += 1;
        if stored.when != when {
            check.differ(&number, Unexplained::Field("isexception"));
        }
        if stored.text.title != text.title {
            check.differ(&number, Unexplained::Field("title"));
        }
        if stored.text.description != text.description {
            check.differ(&number, Unexplained::Field("description"));
        }
    }
    for (branch, entries) in &found.holidays {
        for entry in entries.iter().filter(|entry| of_table(entry.when, table)) {
            let name = holiday_name(&entry.when);
            if !seen.contains(&(branch.clone(), name.clone())) {
                check.differ(&format!("{branch} {name}"), Unexplained::ExtraBy("entry"));
            }
        }
    }
    sorted(check)
}

/// The opening hours of each weekday, by branch and weekday; a weekday without either time
/// is not counted.
pub(super) fn hours(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::LibraryHours);
    for (name, why) in &plan.hours_left {
        check.in_dump += 1;
        check.explain(Cause::Hours(*why), name);
    }
    let mut seen = BTreeSet::new();
    for day in &plan.hours {
        check.in_dump += 1;
        let name = hours_name(&day.branch, day.weekday);
        let stored = found
            .hours
            .get(&day.branch)
            .and_then(|week| week.0.get(usize::from(day.weekday)).copied().flatten());
        if let Some(stored) = stored {
            check.arrived += 1;
            if stored.open != day.hours.opens {
                check.differ(&name, Unexplained::Field("open_time"));
            }
            if stored.close != day.hours.closes {
                check.differ(&name, Unexplained::Field("close_time"));
            }
        } else if found.branches.contains_key(&day.branch) {
            check.differ(&name, Unexplained::Missing);
        } else {
            check.explain(Cause::UnknownBranch(day.branch.clone()), &name);
        }
        seen.insert(name);
    }
    for (branch, week) in &found.hours {
        for (weekday, _) in (0_u8..).zip(week.0).filter(|(_, day)| day.is_some()) {
            let name = hours_name(branch, weekday);
            if !seen.contains(&name) {
                check.differ(&name, Unexplained::ExtraBy("weekday"));
            }
        }
    }
    sorted(check)
}

#[cfg(test)]
mod tests {
    use elzevir_domain::due_date::{LibraryHours, OpeningHours};
    use jiff::civil::time;

    use super::*;
    use crate::calendar::DayHours;
    use crate::koha_migration::{HoursLeftover, KohaHours};

    #[test]
    fn the_hours_of_each_weekday_are_compared_in_their_branch() {
        let day = |branch: &str, weekday, closes| KohaHours {
            branch: branch.to_owned(),
            weekday,
            hours: DayHours {
                opens: Some(time(8, 0, 0, 0)),
                closes: Some(time(closes, 0, 0, 0)),
            },
        };
        let plan = KohaPlan {
            hours: vec![
                day("CTR", 1, 18),
                day("CTR", 2, 18),
                day("CTR", 3, 18),
                day("LUA", 1, 18),
            ],
            hours_left: vec![("CTR weekday 5".to_owned(), HoursLeftover::ClosesFirst)],
            ..KohaPlan::default()
        };
        let stored = |closes| {
            Some(OpeningHours {
                open: Some(time(8, 0, 0, 0)),
                close: Some(time(closes, 0, 0, 0)),
            })
        };
        let mut week = LibraryHours::default();
        week.0[1] = stored(18);
        week.0[2] = stored(17);
        week.0[6] = stored(12);
        let found = Footprint {
            branches: [("CTR".to_owned(), "Central".to_owned())].into(),
            hours: [("CTR".to_owned(), week)].into(),
            ..Footprint::default()
        };
        let check = hours(&plan, &found);
        assert_eq!((check.in_dump, check.arrived, check.left_out()), (5, 2, 2));
        assert_eq!(
            check.unexplained,
            [
                ("CTR weekday 2".to_owned(), Unexplained::Field("close_time")),
                ("CTR weekday 3".to_owned(), Unexplained::Missing),
                ("CTR weekday 6".to_owned(), Unexplained::ExtraBy("weekday")),
            ]
        );
    }
}
