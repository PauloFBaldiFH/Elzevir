// SPDX-License-Identifier: GPL-3.0-or-later
//! A law that changes the clock between a loan and its due date stops nothing: EMP-1 of the
//! audit of 2026-12 (docs/specs/circulation/due-date.md, item 13).
//!
//! The loans are written with an offset the zone does not have on that day, which is what a
//! new table of time zones makes of the old ones.

use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};

use super::*;

fn now(at: &str) -> Zoned {
    format!("{at}[America/Sao_Paulo]").parse().unwrap()
}

/// Three loans due on 2 December, written when the zone would have had another offset then.
fn before_the_law(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    library.rules(&[("fine", "1.00"), ("chargeperiod", "1"), ("auto_renew", "1")]);
    for barcode in ["0001", "0002"] {
        library
            .lend(barcode, "2026-11-11T10:00:00-03:00", false)
            .unwrap();
    }
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE loans SET due = replace(due, '-03:00[', '-02:00['),
                              issued_at = replace(issued_at, '-03:00[', '-02:00[')",
        )
        .unwrap();
    assert!(
        library
            .read::<String>("SELECT min(due) FROM loans")
            .contains("-02:00[")
    );
    library
}

#[test]
fn the_desk_goes_on_when_the_law_of_the_zone_changes() {
    let dir = tempfile::tempdir().unwrap();
    let library = before_the_law(&dir);
    let due = date(2026, 12, 2);
    let at = now("2026-12-01T10:00:00-03:00");
    let loans = library
        .store
        .loans(library.patron, Some(library.annex), at.date())
        .unwrap();
    assert_eq!(loans.len(), 2);
    assert!(loans.iter().all(|loan| loan.due.date() == due), "{loans:?}");
    (library.store)
        .situation(library.patron, library.annex, &at)
        .unwrap()
        .unwrap();
    // Another loan, a renewal and a return go through; the time of the day is kept.
    library
        .lend("0003", "2026-12-01T10:00:00-03:00", false)
        .unwrap();
    let renewed = library
        .renew("0002", "2026-12-01T10:05:00-03:00", false)
        .unwrap();
    assert_eq!(renewed.due.date(), date(2026, 12, 23));
    assert_eq!(renewed.due.time(), jiff::civil::time(23, 59, 0, 0));
    library
        .give_back("0001", library.annex, "2026-12-01T10:10:00-03:00")
        .unwrap();
    assert_eq!(library.fines(library.patron), "-");
}

#[test]
fn the_runs_of_the_night_go_on_when_the_law_of_the_zone_changes() {
    let dir = tempfile::tempdir().unwrap();
    let library = before_the_law(&dir);
    let category = PatronCategoryId(library.read("SELECT category_id FROM patrons LIMIT 1"));
    let run = |command: CirculationCommand| {
        submit(&library.store, WriteCommand::Circulation(command)).unwrap()
    };
    run(CirculationCommand::SetOverdueNoticeRule(
        elzevir_app::circulation_rules::OverdueNoticeRule {
            branch: None,
            category,
            levels: vec![OverdueLevel {
                level: NoticeLevel::First,
                delay: 2,
                transports: Transports {
                    email: true,
                    print: false,
                },
                restrict: false,
            }],
            read: None,
        },
    ));
    let at = now("2026-12-04T10:00:00-03:00");
    run(CirculationCommand::ChargeOverdues { at: at.clone() });
    // Two days late, counted from the local time the patron was told.
    assert_eq!(
        library.fines(library.patron),
        "2.00/2.00/UNRETURNED;2.00/2.00/UNRETURNED"
    );
    run(CirculationCommand::QueueOverdueNotices { at: at.clone() });
    assert_eq!(library.read::<i64>("SELECT count(*) FROM notice_items"), 2);
    run(CirculationCommand::QueueDueNotices { at: at.clone() });
    run(CirculationCommand::AutoRenew { at });
    assert_eq!(library.read::<i64>("SELECT min(renewals) FROM loans"), 1);
}
