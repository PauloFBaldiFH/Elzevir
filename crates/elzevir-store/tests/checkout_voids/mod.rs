// SPDX-License-Identifier: GPL-3.0-or-later
//! Voiding a credit (docs/specs/circulation/account.md), moved out of `checkout.rs` to keep
//! that file within the size limit.

use elzevir_app::accounts::LineKind;

use super::*;

/// Voids the credit `line` of the patron at the desk of the first branch.
pub(super) fn void(
    library: &Library,
    line: i64,
    note: Option<&str>,
) -> Result<Voided, VoidRefusal> {
    let at: Zoned = "2026-12-23T10:00:00-03:00[America/Sao_Paulo]"
        .parse()
        .unwrap();
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::VoidCredit(VoidRequest {
            patron: library.patron,
            line: AccountLineId(line),
            note: note.map(str::to_owned),
            desk: library.central,
            at,
            register: None,
            no_money_left: false,
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::Voided(done))) => Ok(done),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Void(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_void_credit_makes_its_debits_owe_again_and_is_not_voided_twice() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for barcode in ["0001", "0002"] {
        library.item(barcode, ItemStatus::default());
    }
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
    ]);
    // Two fines: 2.00 (line 1), then 6.00 (line 2).
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    library
        .lend("0002", "2026-12-01T10:00:00-03:00", true)
        .unwrap();
    library
        .give_back("0002", library.central, "2026-12-20T10:00:00-03:00")
        .unwrap();
    let lines = || {
        library.read::<String>(
            "SELECT group_concat(coalesce(debit_type, credit_type) || ' '
                 || coalesce(status, '-') || ' ' || amount || ' ' || outstanding, ', ')
             FROM (SELECT * FROM account_lines ORDER BY id)",
        )
    };
    // 3.00 pays line 1 and part of line 2; 1.00 written off line 2.
    let paid = pay(&library, PaymentKind::Payment, 300, &[]).unwrap();
    let written = pay(&library, PaymentKind::Writeoff, 100, &[2]).unwrap();
    assert_eq!(written.owed, Money(400));
    assert_eq!(void(&library, 1, None), Err(VoidRefusal::NotACredit));
    assert_eq!(void(&library, 99, None), Err(VoidRefusal::UnknownLine));
    let long = "x".repeat(1_001);
    assert_eq!(
        void(&library, paid.credit.0, Some(&long)),
        Err(VoidRefusal::NoteTooLong)
    );
    let voided = void(&library, paid.credit.0, Some("wrong patron")).unwrap();
    assert_eq!((voided.amount, voided.owed), (Money(300), Money(700)));
    assert_eq!(
        lines(),
        "OVERDUE RETURNED 200 200, OVERDUE RETURNED 600 500, PAYMENT VOID -300 0, \
         WRITEOFF - -100 0, VOID - 300 0"
    );
    assert_eq!(
        library.read::<String>(
            "SELECT group_concat(kind || ' ' || coalesce(credit_id, '-') || '>'
                 || coalesce(debit_id, '-') || ' ' || amount, ', ')
             FROM (SELECT * FROM account_offsets WHERE created_at LIKE '2026-12-23%' ORDER BY id)"
        ),
        format!(
            "CREATE ->{v} 300, APPLY {p}>{v} -300, VOID {p}>1 200, VOID {p}>2 100",
            v = voided.void.0,
            p = paid.credit.0
        )
    );
    assert_eq!(
        library.read::<String>("SELECT note FROM account_lines WHERE debit_type = 'VOID'"),
        "wrong patron"
    );
    assert_eq!(
        void(&library, paid.credit.0, None),
        Err(VoidRefusal::AlreadyVoid)
    );
    assert_eq!(
        void(&library, voided.void.0, None),
        Err(VoidRefusal::NotACredit)
    );
    // Receipt of the void payment, then its void (receipts.md, items 3 and 4, edge case 2).
    let receipt = library
        .store
        .receipt(library.patron, paid.credit)
        .unwrap()
        .unwrap();
    assert!(receipt.credit.void);
    assert_eq!(receipt.branch.as_deref(), Some("Central"));
    assert_eq!(
        receipt
            .paid
            .iter()
            .map(|debit| (debit.kind, debit.title.is_some(), debit.amount.0))
            .collect::<Vec<_>>(),
        [
            (LineKind::Debit(DebitType::Overdue), true, 200),
            (LineKind::Debit(DebitType::Overdue), true, 100),
            (LineKind::Debit(DebitType::Void), false, 300),
        ]
    );
    assert_eq!(receipt.owed, Money(700));
    // A debit, a line of no one and another patron's credit have no receipt.
    for (patron, line) in [
        (library.patron, AccountLineId(1)),
        (library.patron, AccountLineId(99)),
        (PatronId(library.patron.0 + 1), written.credit),
    ] {
        assert_eq!(library.store.receipt(patron, line).unwrap(), None);
    }
    // A write-off is voided the same way.
    let again = void(&library, written.credit.0, None).unwrap();
    assert_eq!(again.owed, Money(800));
}
