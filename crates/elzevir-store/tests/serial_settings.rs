// SPDX-License-Identifier: GPL-3.0-or-later
//! Serial frequencies and numbering patterns in the store
//! (docs/specs/serials/frequencies-and-patterns.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::serials::{
    FrequencyDraft, FrequencyId, PatternDraft, SerialCommand, SerialOutput, SerialRefusal,
    SerialRow, SerialSettings, SerialSettingsError,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::frequency::{Count, FactoryFrequency, FrequencyRule, TimeUnit};
use elzevir_domain::serial::numbering::{
    Counter, CounterDisplay, FactoryPattern, NumberingPattern,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const ADMIN: StaffId = StaffId(1);
const CLERK: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash)
         VALUES (1, 'ana', 'fixture'), (2, 'bia', 'fixture')",
    )
    .unwrap();
    for (staff, grant) in [
        (ADMIN, Permission::StaffInterface),
        (ADMIN, Permission::SerialSettings),
        (CLERK, Permission::StaffInterface),
        (CLERK, Permission::Cataloguing),
    ] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, ?2)",
            rusqlite::params![staff.0, grant.as_str()],
        )
        .unwrap();
    }
    (dir, store)
}

fn change(store: &ElzevirStore, command: SerialCommand) -> Result<SerialOutput, SerialRefusal> {
    SerialSettings::change(store, ADMIN, command).map_err(|error| match error {
        SerialSettingsError::Refused(refusal) => refusal,
        other => panic!("unexpected failure: {other}"),
    })
}

fn every(unit: TimeUnit, units: i64) -> FrequencyRule {
    FrequencyRule::OneEvery {
        unit,
        units: Count::new(units).unwrap(),
    }
}

fn new_frequency(store: &ElzevirStore, name: &str, rule: FrequencyRule) -> FrequencyId {
    let draft = FrequencyDraft {
        name: Some(name.to_owned()),
        rule,
    };
    match change(store, SerialCommand::SaveFrequency { id: None, draft }).unwrap() {
        SerialOutput::Saved(SerialRow::Frequency(id)) => id,
        other => panic!("expected a frequency, got {other:?}"),
    }
}

#[test]
fn a_new_database_has_kohas_factory_rows() {
    let (_dir, store) = institution();
    let frequencies = store.frequencies().unwrap();
    let factory: Vec<_> = frequencies.iter().map(|row| row.factory).collect();
    assert_eq!(factory, FactoryFrequency::ALL.map(Some));
    for row in &frequencies {
        assert_eq!(Some(row.rule), row.factory.map(FactoryFrequency::rule));
        assert_eq!((row.name.as_deref(), row.state), (None, RowState::InUse));
    }
    let patterns = store.patterns().unwrap();
    assert_eq!(patterns.len(), 4);
    for (row, factory) in patterns.iter().zip(FactoryPattern::ALL) {
        assert_eq!(row.factory, Some(factory));
        assert_eq!(row.pattern, factory.pattern());
        assert!(!row.own_formula);
    }
}

#[test]
fn frequencies_are_created_renamed_moved_retired_and_deleted() {
    let (_dir, store) = institution();
    let id = new_frequency(&store, "Quinzenal de verão", every(TimeUnit::Week, 2));
    assert_eq!(
        change(
            &store,
            SerialCommand::SaveFrequency {
                id: None,
                draft: FrequencyDraft {
                    name: Some("quinzenal DE VERÃO ".to_owned()),
                    rule: FrequencyRule::Irregular
                },
            }
        ),
        Err(SerialRefusal::NameTaken)
    );
    let last = store.frequencies().unwrap().pop().unwrap();
    assert_eq!(
        (last.id, last.name.as_deref()),
        (id, Some("Quinzenal de verão"))
    );

    change(
        &store,
        SerialCommand::Move {
            row: SerialRow::Frequency(id),
            up: true,
        },
    )
    .unwrap();
    let order: Vec<_> = store
        .frequencies()
        .unwrap()
        .iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(order.get(12), Some(&id));

    change(
        &store,
        SerialCommand::SetState {
            row: SerialRow::Frequency(id),
            state: RowState::Retired,
        },
    )
    .unwrap();
    let row = store
        .frequencies()
        .unwrap()
        .into_iter()
        .find(|row| row.id == id)
        .unwrap();
    assert_eq!(row.state, RowState::Retired);

    let stale = SerialCommand::SaveFrequency {
        id: Some((id, row.row_version - 1)),
        draft: FrequencyDraft {
            name: Some("Outro".to_owned()),
            rule: FrequencyRule::Irregular,
        },
    };
    assert_eq!(change(&store, stale), Err(SerialRefusal::Stale));

    change(
        &store,
        SerialCommand::Delete {
            row: SerialRow::Frequency(id),
        },
    )
    .unwrap();
    assert_eq!(store.frequencies().unwrap().len(), 13);
    assert_eq!(
        change(
            &store,
            SerialCommand::Delete {
                row: SerialRow::Frequency(id)
            }
        ),
        Err(SerialRefusal::Unknown)
    );
}

#[test]
fn a_factory_row_keeps_its_fluent_name_until_renamed_and_needs_no_name() {
    let (_dir, store) = institution();
    let monthly = store.frequencies().unwrap().into_iter().nth(6).unwrap();
    assert_eq!(monthly.factory, Some(FactoryFrequency::Monthly));
    let keep = FrequencyDraft {
        name: None,
        rule: every(TimeUnit::Month, 1),
    };
    change(
        &store,
        SerialCommand::SaveFrequency {
            id: Some((monthly.id, monthly.row_version)),
            draft: keep,
        },
    )
    .unwrap();
    let renamed = FrequencyDraft {
        name: Some("Mensal".to_owned()),
        rule: every(TimeUnit::Month, 1),
    };
    change(
        &store,
        SerialCommand::SaveFrequency {
            id: Some((monthly.id, monthly.row_version + 1)),
            draft: renamed,
        },
    )
    .unwrap();
    let row = store.frequencies().unwrap().into_iter().nth(6).unwrap();
    assert_eq!(
        (row.factory, row.name.as_deref()),
        (Some(FactoryFrequency::Monthly), Some("Mensal"))
    );
    let nameless = FrequencyDraft {
        name: None,
        rule: FrequencyRule::Irregular,
    };
    assert_eq!(
        change(
            &store,
            SerialCommand::SaveFrequency {
                id: None,
                draft: nameless
            }
        ),
        Err(SerialRefusal::BadName)
    );
}

#[test]
fn a_pattern_keeps_its_counters_and_a_factory_formula_until_the_library_writes_one() {
    let (_dir, store) = institution();
    let counter = |add, every, ceiling, reset_to, display| {
        Some(Counter {
            label: Some("Fascículo".to_owned()),
            add,
            every,
            ceiling,
            reset_to,
            display,
        })
    };
    let pattern = NumberingPattern::new(
        "Ano {X}, n. {Y} ({MonthName})",
        [
            counter(1, 6, 999_999, 1, CounterDisplay::Number),
            counter(1, 1, 6, 1, CounterDisplay::Number),
            None,
        ],
    )
    .unwrap();
    let draft = PatternDraft {
        name: Some("Bimestral por ano".to_owned()),
        description: Some("Revista do conselho".to_owned()),
        pattern: pattern.clone(),
        own_formula: true,
    };
    change(
        &store,
        SerialCommand::SavePattern {
            id: None,
            draft: Box::new(draft),
        },
    )
    .unwrap();
    let saved = store.patterns().unwrap().pop().unwrap();
    assert_eq!(saved.pattern, pattern);
    assert_eq!(saved.description.as_deref(), Some("Revista do conselho"));

    let seasonal = store.patterns().unwrap().into_iter().nth(3).unwrap();
    let draft = PatternDraft {
        name: None,
        description: None,
        pattern: FactoryPattern::Seasonal.pattern(),
        own_formula: false,
    };
    change(
        &store,
        SerialCommand::SavePattern {
            id: Some((seasonal.id, seasonal.row_version)),
            draft: Box::new(draft),
        },
    )
    .unwrap();
    let kept = store.patterns().unwrap().into_iter().nth(3).unwrap();
    assert!(!kept.own_formula);
    assert_eq!(kept.pattern, FactoryPattern::Seasonal.pattern());
}

#[test]
fn staff_without_the_permission_are_refused() {
    let (_dir, store) = institution();
    let command = SerialCommand::Delete {
        row: SerialRow::Frequency(FrequencyId(1)),
    };
    let refused = SerialSettings::change(&store, CLERK, command.clone());
    assert!(
        matches!(refused, Err(SerialSettingsError::Unavailable(_))),
        "{refused:?}"
    );
    let raw = store
        .submit_as(CLERK.0, WriteCommand::Serials(command))
        .unwrap()
        .wait();
    assert!(matches!(
        raw,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::SerialSettings
        )))
    ));
    assert_eq!(store.frequencies().unwrap().len(), 13);
}
