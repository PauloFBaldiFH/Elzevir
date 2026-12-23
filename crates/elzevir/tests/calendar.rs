// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's due date and fine tests hold with each calendar saved by the store and read back
//! (docs/specs/circulation/calendar.md; doc 03, task 3.3).

use std::path::{Path, PathBuf};

use elzevir_app::calendar::{CalendarAction, CalendarBook, CalendarChange, DayHours, HolidayText};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_domain::calendar::{Calendar, DatedEntry};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_date::{
    ConsiderLibraryHours, DaysMode, DueDateContext, LengthUnit, LoanRule, calc_date_due,
};
use elzevir_scenarios::{find_koha_tests, load_koha_test, run_koha_test_through};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{DateTime, Weekday, date, time};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> Result<WriteOutput, String> {
    store
        .submit(command)
        .map_err(|error| error.to_string())?
        .wait()
        .map_err(|error| error.to_string())
}

/// The only branch of the store.
fn store_branch(store: &ElzevirStore) -> Result<BranchId, String> {
    let codes = store.codes().map_err(|error| error.to_string())?;
    match codes.branches.as_slice() {
        [branch] => Ok(branch.id),
        branches => Err(format!("{} branches, not one", branches.len())),
    }
}

/// Saves `calendar` as a new branch's, entry by entry, and reads it back.
fn saved(store: &ElzevirStore, calendar: &Calendar, number: usize) -> Result<Calendar, String> {
    let Ok(WriteOutput::Catalog(CatalogOutput::Branch(branch))) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: format!("Unidade {number}"),
        }),
    ) else {
        return Err("no branch".to_owned());
    };
    let text = || HolidayText {
        title: "Fechado".to_owned(),
        description: None,
    };
    let mut actions = Vec::new();
    for weekday in calendar.closed_weekdays() {
        actions.push(CalendarAction::CloseWeekday {
            weekday: weekday.to_sunday_zero_offset().unsigned_abs(),
            text: text(),
        });
    }
    for holiday in calendar.annual_holidays() {
        actions.push(CalendarAction::CloseAnnually {
            holiday,
            text: text(),
        });
    }
    for (day, entry) in calendar.dated_entries() {
        actions.push(CalendarAction::SetDates {
            first: day,
            last: day,
            entry,
            text: text(),
        });
    }
    for action in actions {
        submit(
            store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch,
                action,
            })),
        )?;
    }
    store
        .calendar(BranchId(branch.0))
        .map_err(|error| error.to_string())
}

#[test]
fn koha_due_date_and_fine_tests_hold_with_stored_calendars() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let files = find_koha_tests(&repository().join("scenarios")).unwrap();
    assert!(files.len() >= 2, "expected CalcDateDue.t and CalcFine.t");
    let mut failures = Vec::new();
    let mut routed = 0;
    let branches = std::cell::Cell::new(0);
    for path in files {
        let scenario = load_koha_test(&path).unwrap();
        let route = |calendar: Calendar| {
            branches.set(branches.get() + 1);
            let read = saved(&store, &calendar, branches.get())?;
            if read != calendar {
                return Err(format!("{read:?} came back for {calendar:?}"));
            }
            Ok(read)
        };
        for (name, error) in run_koha_test_through(&scenario, &route) {
            failures.push(format!("{} / {name}: {error}", path.display()));
        }
        routed += scenario.cases.len();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(routed > 30, "{routed} cases");
}

/// The hours `tools/koha-parity/library_hours_due.pl` gave the fictional branch: none on
/// Sunday, and no closing time on Thursday.
fn recorded_hours() -> [Option<DayHours>; 7] {
    let day = |opens: (i8, i8), closes: Option<(i8, i8)>| {
        Some(DayHours {
            opens: Some(time(opens.0, opens.1, 0, 0)),
            closes: closes.map(|(hour, minute)| time(hour, minute, 0, 0)),
        })
    };
    [
        None,
        day((8, 0), Some((18, 0))),
        day((8, 0), Some((18, 0))),
        day((8, 0), Some((18, 0))),
        day((8, 0), None),
        day((8, 30), Some((17, 45))),
        day((9, 0), Some((12, 0))),
    ]
}

/// Every hourly due date recorded on the oracle, with the hours and the closed days saved
/// by the command and read back (docs/specs/circulation/calendar.md, item 19).
#[test]
fn hourly_loans_are_due_as_in_koha_with_the_stored_hours() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let closed = Calendar::always_open()
        .closed_every(Weekday::Sunday)
        .on(date(2027, 3, 10), DatedEntry::Closed);
    let calendar = saved(&store, &closed, 1).unwrap();
    let branch = store_branch(&store).unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
            branch,
            action: CalendarAction::SetHours(recorded_hours()),
        })),
    )
    .unwrap();
    let hours = store.hours(branch).unwrap();

    let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
    let moment = |text: &str| {
        DateTime::strptime("%Y-%m-%d %H:%M", text)
            .unwrap()
            .to_zoned(zone.clone())
            .unwrap()
    };
    let mut checked = 0;
    for line in include_str!("data/koha-library-hours-oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        let [consider, mode, length, start, due] = cells.as_slice() else {
            panic!("{line}");
        };
        let rule = LoanRule {
            issue_length: length.parse().unwrap(),
            renewal_period: None,
            unit: LengthUnit::Hours,
            days_mode: match *mode {
                "Days" => DaysMode::Days,
                "Calendar" => DaysMode::Calendar,
                "Datedue" => DaysMode::Datedue,
                "Dayweek" => DaysMode::Dayweek,
                other => panic!("{other}"),
            },
            hard_due_date: None,
        };
        let context = DueDateContext {
            rule: &rule,
            calendar: &calendar,
            hours: &hours,
            consider_hours: match *consider {
                "ignore" => ConsiderLibraryHours::Ignore,
                "close" => ConsiderLibraryHours::Close,
                "open" => ConsiderLibraryHours::Open,
                other => panic!("{other}"),
            },
            return_before_expiry: false,
            patron_expiry: None,
        };
        let ours = calc_date_due(&moment(start), false, &context).unwrap();
        assert_eq!(ours, moment(due), "{line}");
        checked += 1;
    }
    assert_eq!(checked, 264);
}
