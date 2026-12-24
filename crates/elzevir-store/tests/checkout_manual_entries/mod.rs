// SPDX-License-Identifier: GPL-3.0-or-later
//! Manual charges and credits, and the use of the credits waiting
//! (docs/specs/circulation/account.md, items 38 to 44; evolution roadmap item W2-12).

use elzevir_app::accounts::{
    BadReason, CreditsUsed, ManualEntry, ManualEntryRefusal, ManualPosted, SendId, UseCredits,
    UseCreditsRefusal,
};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::trail::TrailReader;
use elzevir_domain::account::ManualKind;

use super::*;

const AT: &str = "2026-12-22T10:00:00-03:00[America/Sao_Paulo]";

/// An entry of `amount` cents, from a form of its own named after `form`.
fn entry(library: &Library, kind: ManualKind, amount: i64, form: u8) -> ManualEntry {
    ManualEntry {
        patron: library.patron,
        kind,
        amount: Money(amount),
        reason: "Capa molhada".to_owned(),
        barcode: None,
        desk: library.central,
        at: AT.parse().unwrap(),
        send: SendId::parse(&format!("{form:064x}")).unwrap(),
    }
}

fn post(library: &Library, entry: ManualEntry) -> Result<ManualPosted, ManualEntryRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::PostManual(entry));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::ManualPosted(posted))) => Ok(posted),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Manual(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn use_credits(library: &Library, patron: PatronId) -> Result<CreditsUsed, UseCreditsRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::UseCredits(UseCredits {
        patron,
        desk: library.central,
        at: AT.parse().unwrap(),
    }));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::CreditsUsed(used))) => Ok(used),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::UseCredits(refusal),
        ))) => Err(refusal),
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

fn movements(library: &Library) -> String {
    library.read(
        "SELECT group_concat(kind || ' ' || coalesce(credit_id, '-') || '>'
             || coalesce(debit_id, '-') || ' ' || amount, ', ')
         FROM (SELECT * FROM account_offsets ORDER BY id)",
    )
}

#[test]
fn a_manual_charge_is_owed_whole_and_a_credit_waits_until_it_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    let charged = post(
        &library,
        ManualEntry {
            barcode: Some(" 0001 ".to_owned()),
            ..entry(&library, ManualKind::Charge, 500, 1)
        },
    )
    .unwrap();
    assert_eq!(charged.owed, Money(500));
    post(&library, entry(&library, ManualKind::Charge, 300, 2)).unwrap();
    // The credits do not lower what is owed until they are used (item 40).
    for (amount, form) in [(200, 3), (900, 4)] {
        let credited = post(&library, entry(&library, ManualKind::Credit, amount, form)).unwrap();
        assert_eq!(credited.owed, Money(800));
    }
    assert_eq!(
        lines(&library),
        "MANUAL 500 500, MANUAL 300 300, CREDIT -200 -200, CREDIT -900 -900"
    );

    // The older credit is used up before the newer one, and the older debt goes first
    // (edge cases 12 and 13).
    let used = use_credits(&library, library.patron).unwrap();
    assert_eq!((used.used, used.owed), (Money(800), Money(0)));
    assert_eq!(used.lines, [1, 2, 3, 4].map(AccountLineId));
    assert_eq!(
        lines(&library),
        "MANUAL 500 0, MANUAL 300 0, CREDIT -200 0, CREDIT -900 -300"
    );
    assert_eq!(
        movements(&library),
        "CREATE ->1 500, CREATE ->2 300, CREATE 3>- -200, CREATE 4>- -900, APPLY 3>1 -200, \
         APPLY 4>1 -300, APPLY 4>2 -300"
    );
    // Pressed twice: nothing to use, and nothing changes (edge case 14).
    assert_eq!(
        use_credits(&library, library.patron),
        Err(UseCreditsRefusal::NothingToUse)
    );
    assert_eq!(
        use_credits(&library, PatronId(99)),
        Err(UseCreditsRefusal::UnknownPatron)
    );
    // What is left of the credit pays the next debt.
    post(&library, entry(&library, ManualKind::Charge, 100, 5)).unwrap();
    assert_eq!(
        use_credits(&library, library.patron).unwrap().used,
        Money(100)
    );
    assert_eq!(
        library.read::<i64>("SELECT outstanding FROM account_lines WHERE id = 4"),
        -200
    );
}

#[test]
fn a_manual_charge_is_paid_and_a_manual_credit_is_voided_like_any_other() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    post(&library, entry(&library, ManualKind::Charge, 500, 1)).unwrap();
    let credit = post(&library, entry(&library, ManualKind::Credit, 200, 2)).unwrap();
    use_credits(&library, library.patron).unwrap();
    let paid = pay(&library, PaymentKind::Payment, 300, &[1]).unwrap();
    assert_eq!(paid.owed, Money(0));
    // Voiding the credit makes the charge owe again what the credit had paid.
    let voided = void(&library, credit.line.0, Some("Lançado na pessoa errada")).unwrap();
    assert_eq!((voided.amount, voided.owed), (Money(200), Money(200)));

    // The reason is on the lines the staff posted, and the note of the void is not
    // (item 39).
    let account = library.store.account(library.patron).unwrap();
    let reasons: Vec<_> = account
        .iter()
        .map(|line| (line.id.0, line.reason.as_deref()))
        .collect();
    assert_eq!(
        reasons
            .iter()
            .filter(|(_, reason)| reason.is_some())
            .count(),
        2,
        "{reasons:?}"
    );
    assert!(reasons.contains(&(1, Some("Capa molhada"))), "{reasons:?}");
}

#[test]
fn a_manual_entry_is_refused_with_nothing_posted() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let charge = || entry(&library, ManualKind::Charge, 500, 1);
    let with_reason = |reason: String| ManualEntry { reason, ..charge() };
    for (asked, refusal) in [
        (
            ManualEntry {
                amount: Money(0),
                ..charge()
            },
            ManualEntryRefusal::NotPositive,
        ),
        (
            ManualEntry {
                amount: Money(-1),
                ..charge()
            },
            ManualEntryRefusal::NotPositive,
        ),
        (
            with_reason("  ".to_owned()),
            ManualEntryRefusal::Reason(BadReason::Missing),
        ),
        (
            with_reason("x".repeat(501)),
            ManualEntryRefusal::Reason(BadReason::TooLong),
        ),
        (
            ManualEntry {
                barcode: Some("9999".to_owned()),
                ..charge()
            },
            ManualEntryRefusal::UnknownItem,
        ),
        (
            ManualEntry {
                patron: PatronId(99),
                ..charge()
            },
            ManualEntryRefusal::UnknownPatron,
        ),
    ] {
        assert_eq!(post(&library, asked), Err(refusal));
    }
    assert_eq!(library.read::<i64>("SELECT count(*) FROM account_lines"), 0);

    // The refused form keeps its name free; once posted, it posts nothing again.
    let posted = post(&library, charge()).unwrap();
    let Err(ManualEntryRefusal::AlreadyRecorded(first)) = post(&library, charge()) else {
        panic!("posted twice");
    };
    assert_eq!((first.line, first.same), (posted.line, true));
    // The same form as a credit asks for something else, and so does another amount.
    for other in [
        ManualEntry {
            kind: ManualKind::Credit,
            ..charge()
        },
        ManualEntry {
            amount: Money(400),
            ..charge()
        },
    ] {
        let Err(ManualEntryRefusal::AlreadyRecorded(first)) = post(&library, other) else {
            panic!("posted twice");
        };
        assert!(!first.same);
    }
    assert_eq!(library.read::<i64>("SELECT count(*) FROM account_lines"), 1);
}

#[test]
fn anonymizing_clears_what_was_written_and_keeps_the_amounts() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let credit = post(&library, entry(&library, ManualKind::Credit, 200, 1)).unwrap();
    post(&library, entry(&library, ManualKind::Charge, 200, 2)).unwrap();
    void(
        &library,
        credit.line.0,
        Some("Capa molhada por outra pessoa"),
    )
    .unwrap();
    pay(&library, PaymentKind::Payment, 200, &[2]).unwrap();
    // The entries are in the History of the patron and of each line (rule b).
    let entries = |entity, id| {
        library
            .store
            .trail(entity, id, 0, 50)
            .unwrap()
            .entries
            .len()
    };
    assert_eq!(entries(AuditEntity::Patron, library.patron.0), 5);
    assert_eq!(entries(AuditEntity::AccountLine, credit.line.0), 2);

    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.patron)),
    )
    .unwrap();
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM account_lines WHERE note IS NOT NULL"),
        0
    );
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM audit_log WHERE command LIKE '%Capa molhada%'"),
        0
    );
    assert_eq!(
        library.read::<i64>("SELECT sum(abs(amount)) FROM account_lines"),
        800
    );
}

/// Migration 267 gives the permission to who could both receive and write off.
#[test]
fn the_permission_goes_to_who_held_the_whole_of_fines() {
    let database = rusqlite::Connection::open_in_memory().unwrap();
    database
        .execute_batch(
            "CREATE TABLE staff_permissions (
                 staff_id INTEGER NOT NULL, permission TEXT NOT NULL,
                 PRIMARY KEY (staff_id, permission));
             CREATE TABLE staff_profile_permissions (
                 profile_id INTEGER NOT NULL, permission TEXT NOT NULL,
                 PRIMARY KEY (profile_id, permission));
             INSERT INTO staff_permissions VALUES
                 (1, 'receive_payments'), (1, 'write_off'), (2, 'receive_payments'),
                 (3, 'write_off');
             INSERT INTO staff_profile_permissions VALUES
                 (7, 'receive_payments'), (7, 'write_off'), (8, 'write_off');",
        )
        .unwrap();
    // Running it twice changes nothing more.
    for _ in 0..2 {
        database
            .execute_batch(include_str!("../../src/manual_charges.sql"))
            .unwrap();
    }
    let holders: String = database
        .query_row(
            "SELECT (SELECT group_concat(staff_id) FROM staff_permissions
                     WHERE permission = 'manual_charges') || ' / '
                 || (SELECT group_concat(profile_id) FROM staff_profile_permissions
                     WHERE permission = 'manual_charges')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(holders, "1 / 7");
}

/// Koha: `mancredit.pl` and `maninvoice.pl` with `AccountAutoReconcile`.
#[test]
fn credits_pay_by_themselves_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::AutoUseCredits),
            value: ChoiceValue::Boolean(true),
            row_version: library.store.rows().unwrap().circulation.row_version,
            reason: Some("Decisão da direção".to_owned()),
        }),
    )
    .unwrap();
    let credit = post(&library, entry(&library, ManualKind::Credit, 500, 1)).unwrap();
    assert_eq!((credit.owed, credit.credits), (Money(0), None));
    let charge = post(&library, entry(&library, ManualKind::Charge, 800, 2)).unwrap();
    assert_eq!(charge.owed, Money(300));
    assert_eq!(
        charge.credits,
        Some(CreditsUsed {
            used: Money(500),
            lines: vec![credit.line, charge.line],
            owed: Money(300),
            items: Vec::new(),
            renewals: Vec::new(),
        })
    );
    assert_eq!(lines(&library), "CREDIT -500 0, MANUAL 800 300");
    // The credit's own History shows the charge that used it.
    let seen = library
        .store
        .trail(AuditEntity::AccountLine, credit.line.0, 0, 50)
        .unwrap();
    assert_eq!(seen.total, 2);
}
