// SPDX-License-Identifier: GPL-3.0-or-later
//! The same payment form sent twice (docs/specs/circulation/account.md, item 37; evolution
//! roadmap item W2-07).

use super::*;

/// A library whose patron owes one fine of 2.00, line 1.
pub(super) fn owing_two(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
    ]);
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    library
}

pub(super) fn credits(library: &Library) -> i64 {
    library.read("SELECT count(*) FROM account_lines WHERE credit_type IS NOT NULL")
}

fn already(answer: Result<Paid, PayRefusal>) -> elzevir_app::accounts::AlreadyRecorded {
    match answer {
        Err(PayRefusal::AlreadyRecorded(recorded)) => *recorded,
        other => panic!("not recognized as sent before: {other:?}"),
    }
}

#[test]
fn a_payment_form_sent_twice_makes_one_credit() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing_two(&dir);
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let payment = PaymentKind::Payment;
    let paid = pay_from(&library, payment, 50, &[], Some(&first)).unwrap();
    assert_eq!(paid.owed, Money(150));

    let again = already(pay_from(&library, payment, 50, &[], Some(&first)));
    assert_eq!(
        (again.line, again.amount, again.same),
        (paid.credit, Money(50), true)
    );
    // The same form with another amount or another action is not the same request, and is
    // not recorded either.
    for (kind, amount) in [(payment, 60), (PaymentKind::Writeoff, 50)] {
        let other = already(pay_from(&library, kind, amount, &[], Some(&first)));
        assert_eq!((other.line, other.same), (paid.credit, false));
    }
    assert_eq!(credits(&library), 1);

    // Another form for the same amount is another payment, and a form without a name (the
    // replay of a day of Koha) is never taken for one.
    pay_from(&library, payment, 50, &[], Some(&second)).unwrap();
    pay_from(&library, payment, 50, &[], None).unwrap();
    pay_from(&library, payment, 50, &[], None).unwrap();
    assert_eq!(credits(&library), 4);

    // With nothing owed any more, the first form is still recognized, and not answered with
    // "more than what is owed".
    assert!(already(pay_from(&library, payment, 50, &[], Some(&first))).same);
    // A refused form keeps its name free: corrected, it is recorded.
    let third = "c".repeat(64);
    assert!(matches!(
        pay_from(&library, payment, 50, &[], Some(&third)),
        Err(PayRefusal::Amount(_))
    ));
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM account_lines WHERE send_id IS NOT NULL"),
        2
    );
}

#[test]
fn two_sendings_at_the_same_time_make_one_credit() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing_two(&dir);
    let send = "d".repeat(64);
    let answers: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| pay_from(&library, PaymentKind::Payment, 50, &[], Some(&send))))
            .collect();
        threads.into_iter().map(|one| one.join().unwrap()).collect()
    });
    assert_eq!(answers.iter().filter(|answer| answer.is_ok()).count(), 1);
    assert_eq!(credits(&library), 1);
    // The index refuses it even to who writes without asking first.
    let file = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let forced = file.execute(
        "INSERT INTO account_lines (patron_id, credit_type, amount, outstanding, created_at,
                                    updated_at, send_id)
         SELECT patron_id, credit_type, amount, outstanding, created_at, updated_at, send_id
         FROM account_lines WHERE send_id IS NOT NULL",
        [],
    );
    assert!(forced.is_err(), "{forced:?}");
}
