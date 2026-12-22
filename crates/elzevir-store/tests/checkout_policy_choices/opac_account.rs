// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about the patron's account in the OPAC, kept in their own row
//! (docs/specs/operations/policy-choices.md, item 36).

use elzevir_app::circulation_settings::{in_file, in_force};
use elzevir_domain::opac_policy::OpacFile;
use elzevir_store::StoreConfig;

use super::*;

/// A store whose `elzevir.toml` turns the password change off.
fn store(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig {
            opac: OpacFile {
                password_change: Some(false),
                ..OpacFile::default()
            },
            ..StoreConfig::default()
        },
        elzevir_store::ElzevirHandler,
    )
    .unwrap()
}

fn send(
    store: &ElzevirStore,
    command: CirculationSettingsCommand,
) -> Result<(), CirculationSettingsRefusal> {
    match submit(store, WriteCommand::CirculationSettings(command)) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => Err(refusal),
        Err(other) => panic!("{other:?}"),
    }
}

fn saving(choice: ChoiceKey, on: bool, row_version: i64) -> CirculationSettingsCommand {
    CirculationSettingsCommand::Save {
        choice: Choice(choice),
        value: ChoiceValue::Boolean(on),
        row_version,
        reason: None,
    }
}

#[test]
fn the_accounts_choices_have_their_own_row_and_version() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let before = store.rows().unwrap();
    let choice = ChoiceKey::PasswordChange;
    let held = in_force(&store.policies_in_force().unwrap(), choice);
    assert_eq!(
        (held.value, held.source),
        (
            ChoiceValue::Boolean(false),
            Source::File("[opac] password_change")
        )
    );
    send(&store, saving(choice, true, before.version(choice))).unwrap();
    let after = store.rows().unwrap();
    assert_eq!(after.opac.row_version, before.opac.row_version + 1);
    // Whoever is editing a circulation choice does not lose it to this one.
    assert_eq!(after.circulation, before.circulation);
    let policies = store.policies_in_force().unwrap();
    assert!(policies.opac.password_change().value);
    // The file still says no, which the page shows as hidden.
    assert_eq!(
        in_file(&store.file_policies(), choice),
        Some((ChoiceValue::Boolean(false), "[opac] password_change"))
    );
    assert_eq!(
        send(&store, saving(choice, false, before.version(choice))),
        Err(CirculationSettingsRefusal::Stale)
    );
}

#[test]
fn values_of_two_rows_are_not_taken_with_one_version() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let rows = store.rows().unwrap();
    let taken = CirculationSettingsCommand::TakeFile {
        values: vec![
            (
                Choice(ChoiceKey::PasswordChange),
                ChoiceValue::Boolean(false),
            ),
            (
                Choice(ChoiceKey::OnSiteCheckouts),
                ChoiceValue::Boolean(true),
            ),
        ],
        row_version: rows.opac.row_version,
    };
    assert_eq!(
        send(&store, taken),
        Err(CirculationSettingsRefusal::OtherRow(Choice(
            ChoiceKey::OnSiteCheckouts
        )))
    );
    assert_eq!(store.rows().unwrap(), rows);
}
