// SPDX-License-Identifier: GPL-3.0-or-later
//! The report of payments received by method (docs/specs/operations/reports.md, items 9a to
//! 9d; evolution roadmap item W2-13): its totals are the sums of the account entries.

use elzevir_app::reports::{MoneyLine, PaymentsLine, Period, ReportReader};
use elzevir_domain::account::{Reduction, RefundTo};

use super::checkout_payment_methods::{add, named, received};
use super::checkout_reductions::{asked, reduce};
use super::*;

fn report(library: &Library, from: &str, to: &str) -> Vec<PaymentsLine> {
    let period = Period::new(from.parse().unwrap(), to.parse().unwrap()).unwrap();
    library.store.payments(period).unwrap()
}

fn line(what: MoneyLine, entries: u64, amount: i64) -> PaymentsLine {
    PaymentsLine {
        branch: Some("Central".to_owned()),
        what,
        entries,
        amount: Money(amount),
    }
}

#[test]
fn the_payments_of_a_period_close_with_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let library = checkout_payments::owing_two(&dir);
    for name in ["Pix", "dinheiro"] {
        add(&library, name).unwrap();
    }
    let (pix, cash) = (named(&library, "Pix"), named(&library, "dinheiro"));
    // Four payments of 0.50, one of them voided, on 2026-12-22.
    let payment = PaymentKind::Payment;
    received(&library, payment, Some(pix)).unwrap();
    let mistaken = received(&library, payment, Some(pix)).unwrap();
    received(&library, payment, Some(cash)).unwrap();
    received(&library, payment, None).unwrap();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::VoidCredit(VoidRequest {
            patron: library.patron,
            line: mistaken.credit,
            note: None,
            desk: library.central,
            at: "2026-12-22T11:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            register: None,
            no_money_left: false,
        })),
    )
    .unwrap();
    // A write-off is not money, and a refund left as credit stays in the library.
    received(&library, PaymentKind::Writeoff, None).unwrap();
    let kept = Reduction::Refund(RefundTo::Credit);
    let handed = Reduction::Refund(RefundTo::Patron);
    reduce(&library, asked(&library, 1, kept, 20, 1)).unwrap();
    let back = reduce(&library, asked(&library, 1, handed, 30, 2)).unwrap();

    let lines = report(&library, "2026-12-22", "2026-12-22");
    assert_eq!(
        lines,
        [
            line(MoneyLine::Received("dinheiro".to_owned()), 1, 50),
            line(MoneyLine::Received("Pix".to_owned()), 1, 50),
            line(MoneyLine::NotStated, 1, 50),
            line(MoneyLine::HandedBack, 1, 30),
        ]
    );
    let sum = |handed: bool| -> i64 {
        lines
            .iter()
            .filter(|line| (line.what == MoneyLine::HandedBack) == handed)
            .map(|line| line.amount.0)
            .sum()
    };
    assert_eq!(
        sum(false),
        library.read::<i64>(
            "SELECT -sum(amount) FROM account_lines
             WHERE credit_type = 'PAYMENT' AND status IS NOT 'VOID'"
        )
    );
    assert_eq!(
        sum(true),
        library.read::<i64>("SELECT sum(amount) FROM account_lines WHERE debit_type = 'PAYOUT'")
    );
    // Both ends are included, and other days are not.
    assert_eq!(report(&library, "2026-12-01", "2026-12-22"), lines);
    assert!(report(&library, "2026-12-23", "2026-12-31").is_empty());
    assert!(report(&library, "2026-12-01", "2026-12-21").is_empty());

    // The refund was a mistake and no money left (account.md, item 48a): none was given back.
    let void = VoidRequest {
        patron: library.patron,
        line: back.credit,
        note: None,
        desk: library.central,
        at: "2026-12-22T12:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        register: None,
        no_money_left: true,
    };
    let command = WriteCommand::Circulation(CirculationCommand::VoidCredit(void));
    submit(&library.store, command).unwrap();
    let received = lines.get(..3).unwrap();
    assert_eq!(report(&library, "2026-12-22", "2026-12-22"), received);
}
