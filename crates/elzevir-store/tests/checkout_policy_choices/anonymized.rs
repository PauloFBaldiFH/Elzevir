// SPDX-License-Identifier: GPL-3.0-or-later
//! An anonymized patron gets nothing more, whatever an old page still shows
//! (docs/specs/circulation/lgpd.md, item 7): no loan, no hold, no charge and no credit. What ends
//! something of theirs still goes on.

use elzevir_app::accounts::{ManualEntry, ManualEntryRefusal, PayRefusal, SendId};
use elzevir_domain::account::ManualKind;

use super::*;

/// The entry by hand that the old page sends.
fn by_hand(library: &Library, kind: ManualKind, form: u8) -> Result<(), ManualEntryRefusal> {
    let entry = ManualEntry {
        patron: library.patron,
        kind,
        amount: Money(2500),
        reason: "Capa molhada".to_owned(),
        barcode: None,
        desk: library.central,
        at: "2026-12-22T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        send: SendId::parse(&format!("{form:064x}")).unwrap(),
    };
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PostManual(entry)),
    ) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Manual(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_anonymized_patron_gets_no_loan_hold_charge_or_credit() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("reservesallowed", "5"),
    ]);
    library.item("0001", ItemStatus::default());
    by_hand(&library, ManualKind::Charge, 1).unwrap();
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.patron)),
    )
    .unwrap();

    assert_eq!(
        library.lend("0001", "2026-12-22T10:00:00-03:00", true),
        Err(CheckoutRefusal::UnknownPatron)
    );
    for (level, by_patron) in [
        (HoldLevel::Record, false),
        (HoldLevel::Item, false),
        (HoldLevel::Record, true),
    ] {
        assert_eq!(
            library.hold_asked(library.patron, "0001", (level, library.central), by_patron),
            Err(HoldRefused::UnknownPatron),
            "{level:?} {by_patron}"
        );
    }
    for (kind, form) in [(ManualKind::Charge, 2), (ManualKind::Credit, 3)] {
        assert_eq!(
            by_hand(&library, kind, form),
            Err(ManualEntryRefusal::UnknownPatron),
            "{kind:?}"
        );
    }
    let written: i64 = library.read(
        "SELECT (SELECT count(*) FROM loans) + (SELECT count(*) FROM holds)
                + (SELECT count(*) FROM account_lines)",
    );
    assert_eq!(written, 1, "the charge of before");

    // What they owed is still paid, and the payment voided.
    let line = library.read("SELECT id FROM account_lines");
    let paid: Result<_, PayRefusal> = pay(&library, PaymentKind::Payment, 2500, &[line]);
    assert_eq!(paid.unwrap().owed, Money(0));
}
