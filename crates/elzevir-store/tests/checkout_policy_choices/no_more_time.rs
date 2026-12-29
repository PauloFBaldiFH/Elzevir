// SPDX-License-Identifier: GPL-3.0-or-later
//! A renewal gives more time or is refused (docs/specs/circulation/renewal.md, item 5a;
//! automatic-renewal.md, item 5b): EMP-3 and EMP-14 of the audit of 2026-12, with the probes'
//! assertions inverted.

use super::renewal_fines::{DUE, LENT, after};
use super::*;

/// Seven days, ten renewals, one a day of fine, and loans that renew themselves.
const RULES: &[(&str, &str)] = &[
    ("maxissueqty", "999"),
    ("issuelength", "7"),
    ("renewalsallowed", "10"),
    ("renewalperiod", "7"),
    ("fine", "1.00"),
    ("chargeperiod", "1"),
    ("firstremind", "0"),
    ("auto_renew", "1"),
];

/// The loan of `0001`: its due day, the renewals made and what the last run said of it.
fn loan(library: &Library) -> String {
    library.read(
        "SELECT substr(due, 1, 10) || ' ' || renewals || ' ' || coalesce(auto_renew_result, '-')
         FROM loans JOIN items ON items.id = loans.item_id WHERE barcode = '0001'",
    )
}

fn no_more_time(answer: Result<Renewed, RenewRefusal>) -> jiff::civil::Date {
    match answer {
        Err(RenewRefusal::Refused(RenewalRefusal::NoMoreTime { due })) => due.date(),
        other => panic!("{other:?}"),
    }
}

/// The nights of the ten days after the loan was due: the renewals and the fines, in the
/// order given.
fn nights(library: &Library) {
    let due: Zoned = DUE.parse().unwrap();
    for late in 1..=10 {
        let at = after(&due, late);
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::AutoRenew { at: at.clone() }),
        )
        .unwrap();
        library.daily_run(at);
    }
}

#[test]
fn a_loan_at_its_hard_due_date_is_not_renewed_and_charged_again_every_night() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(RULES);
    library.rules(&[("hardduedate", "2026-11-09"), ("hardduedatecompare", "-1")]);
    library.lend("0001", LENT, false).unwrap();
    nights(&library);
    assert_eq!(loan(&library), "2026-11-09 0 no_later_due_date");
    // Ten days late are worth 10.00; Koha charges 1 + 2 + ... + 10.
    assert_eq!(library.fines(library.patron), "10.00/10.00/UNRETURNED");
    // By hand the answer is the same, whoever overrides the limits.
    for overridden in [false, true] {
        let answer = library.renew("0001", "2026-11-20T10:00:00-03:00", overridden);
        assert_eq!(no_more_time(answer), date(2026, 11, 9));
    }
    assert_eq!(library.fines(library.patron), "10.00/10.00/UNRETURNED");
    // The term is extended: the next night renews it.
    library.rules(&[("hardduedate", "2026-12-18")]);
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::AutoRenew {
            at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        }),
    )
    .unwrap();
    assert!(loan(&library).ends_with(" 1 -"), "{}", loan(&library));
}

#[test]
fn a_loan_past_the_end_of_the_enrolment_is_not_renewed_every_night() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(RULES);
    save(&library, true, 1).unwrap();
    library.lend("0001", LENT, false).unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE patrons SET expires = '2026-11-09'", [])
        .unwrap();
    nights(&library);
    assert_eq!(loan(&library), "2026-11-09 0 no_later_due_date");
    assert_eq!(library.fines(library.patron), "10.00/10.00/UNRETURNED");
}

/// Renewing took days from a loan, or changed nothing, spent a renewal, and could charge for it.
#[test]
fn a_renewal_that_takes_days_or_changes_nothing_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library_with(
        &dir,
        CirculationFile {
            renewal_base: Some(RenewalBase::Now),
            ..CirculationFile::default()
        },
    );
    library.item("0001", ItemStatus::default());
    library.rules(RULES);
    library.rules(&[("rental_fee_daily", "1.00"), ("issuelength", "14")]);
    library.lend("0001", LENT, false).unwrap();
    let owed = || library.read::<i64>("SELECT coalesce(sum(outstanding), 0) FROM account_lines");
    let before = owed();
    // Seven days from the 3rd end on the 10th, and the loan has until the 16th.
    let sooner = library.renew("0001", "2026-11-03T10:00:00-03:00", false);
    assert_eq!(no_more_time(sooner), date(2026, 11, 16));
    assert_eq!(owed(), before);
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loan_renewals"), 0);
    // On the 10th they end on the 17th, a day more.
    let later = library
        .renew("0001", "2026-11-10T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(later.due.date(), date(2026, 11, 17));
}

#[test]
fn a_policy_without_a_renewal_period_renews_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "999"),
        ("issuelength", "7"),
        ("renewalsallowed", "5"),
    ]);
    library.lend("0001", LENT, false).unwrap();
    let answer = library.renew("0001", "2026-11-04T10:00:00-03:00", false);
    assert_eq!(no_more_time(answer), date(2026, 11, 9));
    // Left blank, it is the loan period.
    library.rules(&[("renewalperiod", "")]);
    let renewed = library
        .renew("0001", "2026-11-04T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(renewed.due.date(), date(2026, 11, 16));
}
