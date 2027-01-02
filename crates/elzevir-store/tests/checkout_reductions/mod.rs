// SPDX-License-Identifier: GPL-3.0-or-later
//! Discounts on a charge and refunds of what was paid of it
//! (docs/specs/circulation/account.md, items 45 to 49; evolution roadmap item W2-12).

use elzevir_app::accounts::{
    BadReason, ManualEntry, ReduceCharge, ReduceRefusal, Reduced, SendId, UseCredits,
};
use elzevir_domain::account::{ManualKind, Reduction, RefundTo};

use super::*;

mod given_back;
mod loss_money;
mod overpaid;
mod worth_nothing;

const AT: &str = "2026-12-22T10:00:00-03:00[America/Sao_Paulo]";
const HANDED: Reduction = Reduction::Refund(RefundTo::Patron);
const CREDITED: Reduction = Reduction::Refund(RefundTo::Credit);

/// Charges the patron `amount` cents by hand.
fn charge(library: &Library, amount: i64, form: u8) {
    let entry = ManualEntry {
        patron: library.patron,
        kind: ManualKind::Charge,
        amount: Money(amount),
        reason: "Capa molhada".to_owned(),
        barcode: None,
        desk: library.central,
        at: AT.parse().unwrap(),
        send: SendId::parse(&format!("{form:064x}")).unwrap(),
    };
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PostManual(entry)),
    )
    .unwrap();
}

/// A reduction of the line, from a form of its own named after `form`.
pub(super) fn asked(
    library: &Library,
    line: i64,
    reduction: Reduction,
    amount: i64,
    form: u8,
) -> ReduceCharge {
    ReduceCharge {
        patron: library.patron,
        line: AccountLineId(line),
        reduction,
        amount: Money(amount),
        reason: "Acordo com a pessoa".to_owned(),
        desk: library.central,
        at: AT.parse().unwrap(),
        send: SendId::parse(&format!("{form:064x}")).unwrap(),
        register: None,
        method: None,
    }
}

pub(super) fn reduce(library: &Library, asked: ReduceCharge) -> Result<Reduced, ReduceRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::ReduceCharge(asked));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::Reduced(reduced))) => Ok(reduced),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Reduce(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn lines(library: &Library) -> String {
    library.read(
        "SELECT group_concat(coalesce(debit_type, credit_type) || ' ' || amount || ' '
             || outstanding, ', ')
         FROM (SELECT * FROM account_lines ORDER BY id)",
    )
}

fn refundable(library: &Library, line: i64) -> i64 {
    let account = library.store.account(library.patron).unwrap();
    account
        .iter()
        .find(|found| found.id.0 == line)
        .unwrap()
        .refundable
        .0
}

/// The acceptance proof of the item: charge, discount, payment, refund (edge case 16).
#[test]
fn a_charge_discounted_paid_and_refunded_leaves_nothing_and_five_lines() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    let discount = reduce(&library, asked(&library, 1, Reduction::Discount, 200, 2)).unwrap();
    assert_eq!((discount.payout, discount.owed), (None, Money(800)));
    // Nothing was paid yet, so nothing is given back.
    assert_eq!(refundable(&library, 1), 0);
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    assert_eq!(refundable(&library, 1), 800);
    let refund = reduce(&library, asked(&library, 1, HANDED, 800, 3)).unwrap();
    assert_eq!(
        (refund.payout, refund.owed),
        (Some(AccountLineId(5)), Money(0))
    );
    assert_eq!(
        lines(&library),
        "MANUAL 1000 0, DISCOUNT -200 0, PAYMENT -800 0, REFUND -800 0, PAYOUT 800 0"
    );
    assert_eq!(
        library.read::<String>(
            "SELECT group_concat(kind || ' ' || coalesce(credit_id, '-') || '>'
                 || coalesce(debit_id, '-') || ' ' || amount, ', ')
             FROM (SELECT * FROM account_offsets WHERE coalesce(credit_id, 0) <> 3 ORDER BY id)"
        ),
        "CREATE ->1 1000, CREATE 2>- -200, APPLY 2>1 -200, CREATE 4>- -800, APPLY 4>1 0, \
         CREATE ->5 800, APPLY 4>5 -800"
    );
    assert_eq!(refundable(&library, 1), 0);
    assert_eq!(
        reduce(&library, asked(&library, 1, HANDED, 1, 4)),
        Err(ReduceRefusal::MoreThanGiven { most: Money(0) })
    );
}

#[test]
fn a_refund_left_on_the_account_goes_to_the_charge_that_owes_it_or_waits() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    // Paid 4.00 of 10.00: the charge still owes 6.00, and takes the refund as Koha does.
    charge(&library, 1_000, 1);
    pay(&library, PaymentKind::Payment, 400, &[1]).unwrap();
    let kept = reduce(&library, asked(&library, 1, CREDITED, 400, 2)).unwrap();
    assert_eq!(kept.owed, Money(200));
    assert_eq!(
        lines(&library),
        "MANUAL 1000 200, PAYMENT -400 0, REFUND -400 0"
    );

    // Paid whole: the refund waits as a credit, in two parts.
    charge(&library, 500, 3);
    pay(&library, PaymentKind::Payment, 500, &[4]).unwrap();
    reduce(&library, asked(&library, 4, CREDITED, 300, 4)).unwrap();
    assert_eq!(refundable(&library, 4), 200);
    assert_eq!(
        reduce(&library, asked(&library, 4, CREDITED, 201, 5)),
        Err(ReduceRefusal::MoreThanGiven { most: Money(200) })
    );
    assert_eq!(
        library.read::<i64>("SELECT outstanding FROM account_lines WHERE id = 6"),
        -300
    );
}

/// Edge case 18: Koha fails here, and the patron leaves with nothing recorded.
#[test]
fn a_refund_handed_of_a_charge_partly_paid_leaves_what_it_owes() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    pay(&library, PaymentKind::Payment, 400, &[1]).unwrap();
    let handed = reduce(&library, asked(&library, 1, HANDED, 400, 2)).unwrap();
    assert_eq!(handed.owed, Money(600));
    assert_eq!(
        lines(&library),
        "MANUAL 1000 600, PAYMENT -400 0, REFUND -400 0, PAYOUT 400 0"
    );
    // The patron keeps the money and the refund is voided: the payout is owed again.
    let voided = void(&library, handed.credit.0, None).unwrap();
    assert_eq!(voided.owed, Money(1_000));
    assert_eq!(refundable(&library, 1), 400);
}

#[test]
fn what_the_library_let_go_is_not_given_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    pay(&library, PaymentKind::Writeoff, 700, &[1]).unwrap();
    assert_eq!(
        reduce(&library, asked(&library, 1, HANDED, 700, 2)),
        Err(ReduceRefusal::MoreThanGiven { most: Money(0) })
    );
    // A voided payment gave nothing either.
    let paid = pay(&library, PaymentKind::Payment, 300, &[1]).unwrap();
    assert_eq!(refundable(&library, 1), 300);
    void(&library, paid.credit.0, None).unwrap();
    assert_eq!(refundable(&library, 1), 0);
}

/// The credit a refund leaves is the patron's money, whatever charge it pays next.
#[test]
fn a_refund_that_pays_another_charge_was_given_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    charge(&library, 600, 2);
    pay(&library, PaymentKind::Payment, 1_000, &[1]).unwrap();
    reduce(&library, asked(&library, 1, CREDITED, 1_000, 3)).unwrap();
    let command = CirculationCommand::UseCredits(UseCredits {
        patron: library.patron,
        desk: library.central,
        at: AT.parse().unwrap(),
    });
    submit(&library.store, WriteCommand::Circulation(command)).unwrap();
    assert_eq!((refundable(&library, 1), refundable(&library, 2)), (0, 600));
}

#[test]
fn a_reduction_is_refused_with_nothing_posted() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    pay(&library, PaymentKind::Payment, 300, &[1]).unwrap();
    let discount = || asked(&library, 1, Reduction::Discount, 100, 2);
    let another = library.another_patron("000997", library.central);
    for (request, refusal) in [
        (
            ReduceCharge {
                amount: Money(0),
                ..discount()
            },
            ReduceRefusal::NotPositive,
        ),
        (
            ReduceCharge {
                reason: " ".to_owned(),
                ..discount()
            },
            ReduceRefusal::Reason(BadReason::Missing),
        ),
        (
            ReduceCharge {
                amount: Money(701),
                ..discount()
            },
            ReduceRefusal::MoreThanOwed { most: Money(700) },
        ),
        // A credit, no line at all, and the line of somebody else.
        (
            ReduceCharge {
                line: AccountLineId(2),
                ..discount()
            },
            ReduceRefusal::UnknownCharge,
        ),
        (
            ReduceCharge {
                line: AccountLineId(99),
                ..discount()
            },
            ReduceRefusal::UnknownCharge,
        ),
        (
            ReduceCharge {
                patron: another,
                ..discount()
            },
            ReduceRefusal::UnknownCharge,
        ),
        (
            ReduceCharge {
                patron: PatronId(9_999),
                ..discount()
            },
            ReduceRefusal::UnknownPatron,
        ),
    ] {
        assert_eq!(reduce(&library, request), Err(refusal));
    }
    assert_eq!(lines(&library), "MANUAL 1000 700, PAYMENT -300 0");

    // The same form posts once, and as a refund it asks for something else.
    let first = reduce(&library, discount()).unwrap();
    let Err(ReduceRefusal::AlreadyRecorded(again)) = reduce(&library, discount()) else {
        panic!("posted twice");
    };
    assert_eq!((again.line, again.same), (first.credit, true));
    let Err(ReduceRefusal::AlreadyRecorded(other)) =
        reduce(&library, asked(&library, 1, CREDITED, 100, 2))
    else {
        panic!("posted twice");
    };
    assert!(!other.same);

    // A payout and a void take neither (item 48).
    reduce(&library, asked(&library, 1, HANDED, 300, 3)).unwrap();
    let payout = library.read::<i64>("SELECT id FROM account_lines WHERE debit_type = 'PAYOUT'");
    assert_eq!(
        reduce(&library, asked(&library, payout, CREDITED, 1, 4)),
        Err(ReduceRefusal::UnknownCharge)
    );
}

/// DEV-0021: Koha forgets the growing fine after a discount, and charges it whole again.
#[test]
fn a_discount_on_a_growing_fine_stays_while_it_grows() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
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
    let run = |at: &str| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ChargeOverdues {
                at: at.parse().unwrap(),
            }),
        )
        .unwrap();
    };
    run("2026-11-30T10:00:00-03:00[America/Sao_Paulo]");
    let fine = library.read::<i64>("SELECT outstanding FROM account_lines WHERE id = 1");
    assert!(fine > 100, "{fine}");
    reduce(&library, asked(&library, 1, Reduction::Discount, 100, 1)).unwrap();
    run("2026-12-02T10:00:00-03:00[America/Sao_Paulo]");
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM account_lines WHERE debit_type = 'OVERDUE'"),
        1
    );
    let (amount, outstanding) = (
        library.read::<i64>("SELECT amount FROM account_lines WHERE id = 1"),
        library.read::<i64>("SELECT outstanding FROM account_lines WHERE id = 1"),
    );
    assert!(amount > fine, "{amount}");
    assert_eq!(outstanding, amount - 100);
}

/// Does one step of the recording, `what line amount`; `None` when it is refused.
fn step(library: &Library, text: &str, form: u8) -> Option<()> {
    let mut parts = text.split(' ');
    let (what, line, amount) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap().parse::<i64>().unwrap(),
    );
    // The recording counts the lines of the case; here every case has a library of its own.
    let line = line.parse::<i64>().unwrap_or_default();
    let reduced = |reduction| {
        reduce(library, asked(library, line, reduction, amount, form))
            .ok()
            .map(|_| ())
    };
    let circulate = |command| {
        submit(&library.store, WriteCommand::Circulation(command)).unwrap();
        Some(())
    };
    let at: Zoned = AT.parse().unwrap();
    match what {
        "charge" => {
            charge(library, amount, form);
            Some(())
        }
        "credit" => circulate(CirculationCommand::PostManual(ManualEntry {
            patron: library.patron,
            kind: ManualKind::Credit,
            amount: Money(amount),
            reason: "Engano".to_owned(),
            barcode: None,
            desk: library.central,
            at,
            send: SendId::parse(&format!("{form:064x}")).unwrap(),
        })),
        "use" => circulate(CirculationCommand::UseCredits(UseCredits {
            patron: library.patron,
            desk: library.central,
            at,
        })),
        "pay" => pay(library, PaymentKind::Payment, amount, &[line])
            .ok()
            .map(|_| ()),
        "writeoff" => pay(library, PaymentKind::Writeoff, amount, &[line])
            .ok()
            .map(|_| ()),
        "void" => void(library, line, None).ok().map(|_| ()),
        "discount" => reduced(Reduction::Discount),
        "kept" => reduced(CREDITED),
        "handed" => reduced(HANDED),
        other => panic!("unknown step {other}"),
    }
}

/// The account after every step of `tools/koha-parity/manual_account.pl`, against what Koha
/// left (evolution roadmap item W2-12). Three steps differ on purpose, and are named here.
#[test]
fn the_account_ends_as_koha_leaves_it() {
    let recorded = include_str!("../data/koha-manual-account-oracle.tsv");
    let mut cases: Vec<(&str, Vec<[&str; 4]>)> = Vec::new();
    for row in recorded.lines().filter(|row| !row.starts_with('#')) {
        let [case, text, owed, waiting, lines] =
            <[&str; 5]>::try_from(row.split('\t').collect::<Vec<_>>()).unwrap();
        if cases.last().is_none_or(|(name, _)| *name != case) {
            cases.push((case, Vec::new()));
        }
        cases
            .last_mut()
            .unwrap()
            .1
            .push([text, owed, waiting, lines]);
    }
    assert_eq!(cases.len(), 12);
    let mut compared = 0;
    for (case, steps) in cases {
        if case == "discount on a growing fine" {
            // DEV-0021: two growing fines for one loan, 4.00 owed for a fine of 3.00.
            // `a_discount_on_a_growing_fine_stays_while_it_grows` is ours.
            assert_eq!(steps[2][1], "400");
            assert_eq!(steps[2][3].matches("OVERDUE").count(), 2);
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        for (form, [text, owed, waiting, expected]) in (1..).zip(steps) {
            let done = step(&library, text, form);
            match (case, text) {
                // Edge case 18: Koha dies; the charge keeps what it owes.
                ("refund handed, charge owing", "handed 1 400") => {
                    assert_eq!(owed, "error");
                    assert_eq!(
                        lines(&library),
                        "MANUAL 1000 600, PAYMENT -400 0, REFUND -400 0, PAYOUT 400 0"
                    );
                }
                // Edge case 17: Koha hands out what nobody gave.
                ("refund of a write-off", "handed 1 1000") => {
                    assert!(expected.ends_with("PAYOUT 1000 0"), "{expected}");
                    assert_eq!(done, None);
                }
                _ => {
                    assert_eq!(done, Some(()), "{case}: {text}");
                    let ours = |sign: &str| {
                        library.read::<i64>(&format!(
                            "SELECT coalesce(sum(abs(outstanding)), 0) FROM account_lines
                             WHERE outstanding {sign} 0"
                        ))
                    };
                    assert_eq!(
                        (
                            ours(">").to_string().as_str(),
                            ours("<").to_string().as_str(),
                            lines(&library).replace(", ", "; ").as_str(),
                        ),
                        (owed, waiting, expected),
                        "{case}: {text}"
                    );
                    compared += 1;
                }
            }
        }
    }
    assert_eq!(compared, 40);
}
