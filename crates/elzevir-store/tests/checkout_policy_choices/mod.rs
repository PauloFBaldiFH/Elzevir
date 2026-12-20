// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices saved in `circulation_settings` (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): the row, its command, and
//! `ReturnBeforeExpiry` deciding the next checkout and renewal.

use elzevir_app::audit_entities::{AuditEntity, CIRCULATION_SETTINGS};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsRefusal,
};
use elzevir_app::policy::CirculationPolicies;
use elzevir_data::policy_choice::ChoiceDomain;
use elzevir_domain::policy::Source;

use super::*;

const RETURN_BEFORE_EXPIRY: Choice = Choice(ChoiceKey::ReturnBeforeExpiry);

fn change(
    library: &Library,
    command: CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    submit(&library.store, WriteCommand::CirculationSettings(command))
}

fn save(library: &Library, on: bool, row_version: i64) -> Result<(), CirculationSettingsRefusal> {
    match change(
        library,
        CirculationSettingsCommand::Save {
            choice: RETURN_BEFORE_EXPIRY,
            value: ChoiceValue::Boolean(on),
            row_version,
        },
    ) {
        Ok(WriteOutput::CirculationSettings) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// A library lending for 21 days, whose patron's enrolment ends on 2026-12-31.
fn lending(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    for barcode in ["0001", "0002", "0003"] {
        library.item(barcode, ItemStatus::default());
    }
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "21"),
        ("renewalperiod", "21"),
        ("renewalsallowed", "2"),
    ]);
    library
}

#[test]
fn every_circulation_choice_has_a_column_that_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let columns: Vec<String> = {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare("SELECT name FROM pragma_table_info('circulation_settings')")
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    for choice in ChoiceKey::ALL {
        let info = choice.info();
        if info.domain == ChoiceDomain::Circulation {
            assert!(columns.iter().any(|c| c == info.column), "{}", info.key);
        }
    }
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(policy.return_before_expiry().source, Source::KohaDefault);
    // The column takes only what the choice's type allows.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    assert!(
        connection
            .execute(
                "UPDATE circulation_settings SET return_before_expiry = 2 WHERE id = 1",
                [],
            )
            .is_err()
    );
    assert!(
        connection
            .execute("INSERT INTO circulation_settings (id) VALUES (2)", [])
            .is_err()
    );
}

#[test]
fn return_before_expiry_saved_decides_the_next_checkout_and_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    // Koha's default: the loan runs its 21 days past the enrolment's end.
    let before = library
        .lend("0001", "2026-12-20T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(before.due.date(), date(2027, 1, 10));

    save(&library, true, 1).unwrap();
    let policy = library.store.circulation_policy().unwrap();
    assert!(policy.return_before_expiry().value);
    assert_eq!(
        policy.return_before_expiry().source,
        Source::Institution { row_version: 2 }
    );
    // The next checkout stops at the enrolment's end; the earlier loan keeps its date.
    let after = library
        .lend("0002", "2026-12-20T10:05:00-03:00", false)
        .unwrap();
    assert_eq!(after.due.date(), date(2026, 12, 31));
    assert_eq!(
        library.read::<String>("SELECT substr(due, 1, 10) FROM loans ORDER BY id LIMIT 1"),
        "2027-01-10"
    );
    // A renewal is a due date too (Koha: `AddRenewal` calls `CalcDateDue`).
    let renewed = library
        .renew("0001", "2026-12-21T10:00:00-03:00", false)
        .unwrap();
    assert_eq!(renewed.due.date(), date(2026, 12, 31));
}

#[test]
fn a_save_on_an_old_version_is_refused_and_a_reset_brings_the_default_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    save(&library, true, 1).unwrap();
    // Someone else's screen still shows version 1.
    assert_eq!(
        save(&library, false, 1),
        Err(CirculationSettingsRefusal::Stale)
    );
    assert!(
        library
            .store
            .circulation_policy()
            .unwrap()
            .return_before_expiry()
            .value
    );
    let reset = change(
        &library,
        CirculationSettingsCommand::Reset {
            choice: RETURN_BEFORE_EXPIRY,
            row_version: 2,
        },
    );
    assert!(
        matches!(reset, Ok(WriteOutput::CirculationSettings)),
        "{reset:?}"
    );
    let policy = library.store.circulation_policy().unwrap();
    assert!(!policy.return_before_expiry().value);
    assert_eq!(policy.return_before_expiry().source, Source::KohaDefault);
    let due = library
        .lend("0003", "2026-12-20T10:00:00-03:00", false)
        .unwrap()
        .due;
    assert_eq!(due.date(), date(2027, 1, 10));
}

#[test]
fn the_switch_saves_whatever_the_version_and_each_change_is_in_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    save(&library, false, 1).unwrap();
    let migrated = change(
        &library,
        CirculationSettingsCommand::MigrateKoha {
            values: vec![(RETURN_BEFORE_EXPIRY, ChoiceValue::Boolean(true))],
        },
    );
    assert!(
        matches!(migrated, Ok(WriteOutput::CirculationSettings)),
        "{migrated:?}"
    );
    assert_eq!(
        library
            .store
            .circulation_policy()
            .unwrap()
            .return_before_expiry()
            .source,
        Source::Institution { row_version: 3 }
    );
    let kinds: Vec<String> = {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT a.kind FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                  WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY a.seq",
            )
            .unwrap();
        statement
            .query_map(
                rusqlite::params![AuditEntity::Settings.number(), CIRCULATION_SETTINGS],
                |row| row.get(0),
            )
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        kinds,
        [
            "circulation_settings.save",
            "circulation_settings.migrate_koha"
        ]
    );
}
