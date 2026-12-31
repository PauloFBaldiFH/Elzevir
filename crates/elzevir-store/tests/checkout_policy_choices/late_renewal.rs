// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal of a loan late by more than its period, the automatic renewal on the due day and
//! after days with the server off, and what a closing does to the due dates: EMP-7, EMP-8,
//! EMP-10 and EMP-15 of the audit of 2026-12, with the probes' assertions inverted
//! (docs/specs/circulation/renewal.md, item 5b; automatic-renewal.md, items 3a and 5;
//! calendar.md, items 21 to 24).

use elzevir_app::calendar::{CalendarAction, CalendarBook as _, PostponeDues};
use elzevir_app::tasks::{Task, TaskCommand, TaskEnd, TaskOutput};
use elzevir_domain::calendar::DatedEntry;
use jiff::ToSpan as _;

use super::closed_days::{close, closing};
use super::renewal_fines::{DUE, LENT, after};
use super::*;

/// Seven days, five renewals, one a day of fine, and loans that renew themselves.
const RULES: &[(&str, &str)] = &[
    ("maxissueqty", "999"),
    ("issuelength", "7"),
    ("renewalsallowed", "5"),
    ("renewalperiod", "7"),
    ("fine", "1.00"),
    ("chargeperiod", "1"),
    ("firstremind", "0"),
    ("auto_renew", "1"),
];

fn lent(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.rules(RULES);
    library.lend("0001", LENT, false).unwrap();
    library
}

fn run(library: &Library, at: &Zoned) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::AutoRenew { at: at.clone() }),
    )
    .unwrap();
    library.daily_run(at.clone());
}

/// The run of a day as the server makes it, which leaves its line in the history of `task`.
fn recorded(library: &Library, task: Task, at: &Zoned) {
    let begun = TaskCommand::Begin {
        task,
        day: at.date(),
        at: at.timestamp(),
    };
    let Ok(WriteOutput::Tasks(TaskOutput::Begun(begun))) =
        submit(&library.store, WriteCommand::Tasks(begun))
    else {
        panic!("the run did not begin");
    };
    if task == Task::AutoRenewals {
        run(library, at);
    }
    let finish = TaskCommand::Finish {
        run: begun,
        at: at.timestamp(),
        end: TaskEnd::done(0),
    };
    submit(&library.store, WriteCommand::Tasks(finish)).unwrap();
}

fn loan(library: &Library) -> String {
    library.read("SELECT substr(due, 1, 10) || ' ' || renewals FROM loans LIMIT 1")
}

#[test]
fn a_very_late_loan_pays_each_day_once_and_gets_a_whole_period() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    library.rules(&[("auto_renew", "0"), ("rental_fee_daily", "1.00")]);
    let due: Zoned = DUE.parse().unwrap();
    let at = after(&due, 19);
    let renewed = library.renew_at("0001", at.clone());
    // Seven days from the renewal, on 28 November, and not from 9 November.
    assert_eq!(renewed.due.date(), date(2026, 12, 5));
    library.daily_run(at.checked_add(1.hour()).unwrap());
    assert_eq!(library.fines(library.patron), "19.00/19.00/RENEWED");
    // The fee is of the new period, whose days nobody was fined for.
    assert_eq!(
        library
            .read::<i64>("SELECT amount FROM account_lines WHERE debit_type = 'RENT_DAILY_RENEW'"),
        700
    );
    // Late by less than the period, it still counts from the due date.
    let again = library.renew_at("0001", after(&renewed.due, 3));
    assert_eq!(again.due.date(), date(2026, 12, 12));
}

#[test]
fn a_loan_that_renews_itself_is_never_late() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    let due: Zoned = DUE.parse().unwrap();
    for day in -3..=15 {
        run(&library, &after(&due, day));
        if day == -1 {
            assert_eq!(loan(&library), "2026-11-09 0");
        }
        if day == 0 {
            assert_eq!(loan(&library), "2026-11-16 1");
        }
    }
    assert_eq!(loan(&library), "2026-11-30 3");
    assert_eq!(library.fines(library.patron), "-");
}

#[test]
fn the_days_the_server_was_off_are_made_up_for() {
    let due: Zoned = DUE.parse().unwrap();
    for off in [1, 7, 21] {
        let dir = tempfile::tempdir().unwrap();
        let library = lent(&dir);
        recorded(&library, Task::AutoRenewals, &after(&due, -1));
        recorded(&library, Task::AutoRenewals, &after(&due, off));
        assert_eq!(library.fines(library.patron), "-", "{off} days");
        let renewals = off / 7 + 1;
        assert_eq!(
            library.read::<i64>("SELECT renewals FROM loans"),
            renewals,
            "{off} days"
        );
        // Each renewal is kept with its day.
        assert_eq!(
            library.read::<String>("SELECT substr(min(renewed_at), 1, 10) FROM loan_renewals"),
            "2026-11-09"
        );
    }
}

/// With the server on and the automatic renewal off, the library chose not to renew.
#[test]
fn a_day_with_another_task_is_not_a_day_off() {
    let due: Zoned = DUE.parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    recorded(&library, Task::AutoRenewals, &after(&due, -1));
    for day in 0..7 {
        recorded(&library, Task::Fines, &after(&due, day));
    }
    recorded(&library, Task::AutoRenewals, &after(&due, 7));
    assert_eq!(library.fines(library.patron), "7.00/7.00/RENEWED");
    assert_eq!(library.read::<i64>("SELECT renewals FROM loans"), 1);
}

#[test]
fn closing_days_offers_to_postpone_what_is_due_on_them() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    let due: Zoned = DUE.parse().unwrap();
    let now = after(&due, -3);
    // Due a day later, outside the closing, and used inside the library.
    library.item("0009", ItemStatus::default());
    library
        .lend("0009", "2026-11-05T10:00:00-03:00", true)
        .unwrap();
    let branch = library.annex;
    let told = |at: &Zoned| {
        library
            .store
            .dues_on_closed_days(branch, at)
            .unwrap()
            .map(|dues| (dues.loans, dues.first))
    };
    assert_eq!(told(&now), None);
    close(
        &library,
        CalendarAction::SetDates {
            first: date(2026, 11, 8),
            last: date(2026, 11, 10),
            entry: DatedEntry::Closed,
            text: closing("Enchente"),
        },
    );
    assert_eq!(loan(&library), "2026-11-09 0");
    assert_eq!(told(&now), Some((1, date(2026, 11, 9))));
    // Another branch's calendar decides nothing of it, and what is late stays late.
    assert_eq!(
        library
            .store
            .dues_on_closed_days(library.central, &now)
            .unwrap(),
        None
    );
    assert_eq!(told(&after(&due, 1)), None);
    // Under a rule that counts every day, a closed day is a due date like any other.
    library.rules(&[("daysmode", "Days")]);
    assert_eq!(told(&now), None);
    library.rules(&[("daysmode", "Calendar")]);
    let postpone = || {
        let asked = PostponeDues {
            branch,
            at: now.clone(),
        };
        let command = WriteCommand::Circulation(CirculationCommand::PostponeDues(asked));
        match submit(&library.store, command) {
            Ok(WriteOutput::Circulation(CirculationOutput::DuesPostponed(items))) => items.len(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!((postpone(), postpone()), (1, 0));
    // The same time of the next open day, with no renewal spent and nothing charged.
    assert_eq!(
        library.read::<String>("SELECT due FROM loans ORDER BY id LIMIT 1"),
        "2026-11-11T23:59:00-03:00[America/Sao_Paulo]"
    );
    assert_eq!(loan(&library), "2026-11-11 0");
    assert_eq!(told(&now), None);
    assert_eq!(library.read::<i64>("SELECT count(*) FROM account_lines"), 0);
    // In the History of the branch and of the Item, and of no patron.
    assert_eq!(
        library.read::<String>(
            "SELECT group_concat(e.entity_kind, ',') FROM (
                 SELECT entity_kind, audit_seq FROM audit_entities ORDER BY entity_kind) e
             JOIN audit_log a ON a.seq = e.audit_seq
             WHERE a.kind = 'circ.postpone_dues' AND a.seq =
                   (SELECT min(seq) FROM audit_log WHERE kind = 'circ.postpone_dues')"
        ),
        {
            use elzevir_app::audit_entities::AuditEntity as E;
            let mut kinds = [E::Branch.number(), E::Item.number()];
            kinds.sort_unstable();
            format!("{},{}", kinds[0], kinds[1])
        }
    );
}
