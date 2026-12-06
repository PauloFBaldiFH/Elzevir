// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial frequencies and numbering patterns written by the switch
//! (docs/specs/serials/frequencies-and-patterns.md, items 21 to 25), with the fictional
//! rows recorded on the oracle in `data/koha-serials-oracle.sql`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::koha_migration::{KohaSerialsMigrated, plan};
use elzevir_app::serials::{
    FrequencyDraft, SerialCommand, SerialOutput, SerialRow, SerialSettings, SerialSettingsError,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::serial::frequency::{Count, FactoryFrequency, FrequencyRule, TimeUnit};
use elzevir_domain::serial::numbering::{CalendarNames, FactoryPattern};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;

const ADMIN: StaffId = StaffId(1);
const ORACLE: &str = include_str!("data/koha-serials-oracle.sql");

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture')",
        [],
    )
    .unwrap();
    for grant in [Permission::StaffInterface, Permission::SerialSettings] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (1, ?1)",
            [grant.as_str()],
        )
        .unwrap();
    }
    (dir, store, db)
}

fn change(store: &ElzevirStore, command: SerialCommand) -> SerialOutput {
    SerialSettings::change(store, ADMIN, command).unwrap_or_else(|error| match error {
        SerialSettingsError::Refused(refusal) => panic!("refused: {refusal:?}"),
        other => panic!("unexpected failure: {other}"),
    })
}

/// Switches `dump` into the store.
fn switch(store: &ElzevirStore, dump: &str) -> KohaSerialsMigrated {
    let plan = plan(
        dump.as_bytes(),
        jiff::civil::date(2026, 12, 6),
        &jiff::tz::TimeZone::UTC,
    )
    .unwrap();
    let (batch, _read) = plan.serials_batch();
    match change(
        store,
        SerialCommand::MigrateKoha {
            batch: Box::new(batch),
        },
    ) {
        SerialOutput::KohaMigrated(done) => done,
        other => panic!("the switch answers what it did, not {other:?}"),
    }
}

/// The local row of each Koha row of `kind`, by Koha number.
fn local(db: &rusqlite::Connection, kind: i64, koha_id: &str) -> Option<i64> {
    db.query_row(
        "SELECT local_id FROM koha_keys WHERE kind = ?1 AND koha_key = ?2",
        rusqlite::params![kind, koha_id],
        |row| row.get(0),
    )
    .ok()
}

/// A recorded line of the oracle's header.
fn recorded(prefix: &str) -> &'static str {
    ORACLE
        .lines()
        .find_map(|line| line.strip_prefix("-- ")?.strip_prefix(prefix))
        .unwrap_or_else(|| panic!("the oracle records {prefix}"))
}

/// Koha's order of `kind` as local rows: a Koha row Elzevir refused is left out, and two
/// Koha rows that are the same row count once, where the first one is.
fn koha_order(db: &rusqlite::Connection, kind: i64, prefix: &str) -> Vec<i64> {
    let mut order = Vec::new();
    for koha_id in recorded(prefix).split(',') {
        if let Some(id) = local(db, kind, koha_id)
            && !order.contains(&id)
        {
            order.push(id);
        }
    }
    order
}

/// Koha's English names, as `C4::Serials::_numeration` prints them.
struct KohaNames;

impl CalendarNames for KohaNames {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("weekday {index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("month {index}")
    }

    fn season(&self, index: u8, short: bool) -> String {
        let names = if short {
            ["Spr", "Sum", "Fal", "Win"]
        } else {
            ["Spring", "Summer", "Fall", "Winter"]
        };
        names
            .get(usize::from(index))
            .copied()
            .unwrap_or_default()
            .to_owned()
    }
}

/// The 50 monthly publication dates of the recording.
fn published() -> Vec<Date> {
    (0..50)
        .map(|month| {
            jiff::civil::date(2027, 1, 15)
                .checked_add(jiff::Span::new().months(month))
                .unwrap()
        })
        .collect()
}

#[test]
fn the_lists_keep_koha_order_and_each_pattern_numbers_issues_as_koha() {
    let (_dir, store, db) = institution();
    let done = switch(&store, ORACLE);
    assert_eq!(
        done,
        KohaSerialsMigrated {
            factory_frequencies: 4,
            library_frequencies: 2,
            factory_patterns: 3,
            library_patterns: 5,
            again: 0,
        }
    );

    // Koha's rows come first, in the order its subscription form lists them; the
    // factory rows Koha did not have keep their order after them.
    let frequencies: Vec<i64> = store
        .frequencies()
        .unwrap()
        .iter()
        .map(|f| f.id.0)
        .collect();
    let first = koha_order(&db, 9, "frequencies order: ");
    assert_eq!(
        first.len(),
        5,
        "row 6 is refused and row 7 is the same as row 1"
    );
    assert_eq!(frequencies.get(..first.len()), Some(first.as_slice()));
    assert_eq!(frequencies.len(), 13 + 2);
    let patterns = store.patterns().unwrap();
    let pattern_ids: Vec<i64> = patterns.iter().map(|p| p.id.0).collect();
    let first = koha_order(&db, 10, "patterns order: ");
    assert_eq!(pattern_ids.get(..first.len()), Some(first.as_slice()));
    assert_eq!(patterns.len(), 4 + 5);

    let monthly = store
        .frequencies()
        .unwrap()
        .into_iter()
        .find(|f| f.factory == Some(FactoryFrequency::Monthly))
        .unwrap();
    assert_eq!(local(&db, 9, "1"), Some(monthly.id.0));
    assert_eq!(local(&db, 9, "7"), Some(monthly.id.0));
    assert_eq!(local(&db, 9, "6"), None);
    for (koha_id, factory) in [
        ("10", FactoryPattern::VolumeNumberIssue),
        ("11", FactoryPattern::Number),
        ("17", FactoryPattern::Seasonal),
    ] {
        let id = local(&db, 10, koha_id).unwrap();
        let pattern = patterns.iter().find(|p| p.id.0 == id).unwrap();
        assert_eq!(pattern.factory, Some(factory), "Koha pattern {koha_id}");
    }

    // Each pattern as stored numbers the first 50 issues as Koha's GetSeq and GetNextSeq.
    let dates = published();
    let recorded: Vec<&str> = ORACLE
        .lines()
        .filter_map(|line| line.strip_prefix("-- pattern "))
        .collect();
    assert_eq!(recorded.len(), 8, "every Koha pattern is recorded");
    for line in recorded {
        let (koha_id, issues) = line.split_once(" issues: ").unwrap();
        let id = local(&db, 10, koha_id).unwrap();
        let pattern = patterns.iter().find(|p| p.id.0 == id).unwrap();
        let expected: Vec<&str> = issues.split(" | ").collect();
        assert_eq!(
            pattern.pattern.first_issues(&dates, &KohaNames),
            expected,
            "Koha pattern {koha_id}"
        );
    }
}

/// Every written column of both lists and their counters, and the keys.
fn snapshot(db: &rusqlite::Connection) -> Vec<String> {
    let mut rows = Vec::new();
    for sql in [
        "SELECT id || '|' || coalesce(factory, '') || '|' || coalesce(name, '') || '|'
                || position || '|' || coalesce(unit, '') || '|' || issues_per_unit || '|'
                || units_per_issue || '|' || row_version
         FROM serial_frequencies ORDER BY id",
        "SELECT id || '|' || coalesce(factory, '') || '|' || coalesce(name, '') || '|'
                || coalesce(description, '') || '|' || position || '|'
                || coalesce(formula, '') || '|' || row_version
         FROM serial_patterns ORDER BY id",
        "SELECT pattern_id || '|' || slot || '|' || coalesce(label, '') || '|' || add_value
                || '|' || every || '|' || ceiling || '|' || reset_to || '|' || display
         FROM serial_pattern_counters ORDER BY pattern_id, slot",
        "SELECT kind || '|' || koha_key || '|' || local_id FROM koha_keys
         WHERE kind IN (9, 10) ORDER BY kind, koha_key",
    ] {
        let mut statement = db.prepare(sql).unwrap();
        rows.extend(
            statement
                .query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .map(Result::unwrap),
        );
    }
    rows
}

#[test]
fn switching_again_finds_the_rows_and_changes_nothing() {
    let (_dir, store, db) = institution();
    switch(&store, ORACLE);
    let before = snapshot(&db);
    let done = switch(&store, ORACLE);
    assert_eq!(
        done.again,
        2 + 5,
        "every library row is found by its Koha number"
    );
    assert_eq!(snapshot(&db), before);
}

#[test]
fn switching_again_brings_koha_changes_into_the_same_rows() {
    let (_dir, store, db) = institution();
    switch(&store, ORACLE);
    let ten_days = local(&db, 9, "3").unwrap();
    let year_pattern = local(&db, 10, "12").unwrap();
    let version = |table: &str, id: i64| -> i64 {
        db.query_row(
            &format!("SELECT row_version FROM {table} WHERE id = ?1"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    let (frequency_version, pattern_version) = (
        version("serial_frequencies", ten_days),
        version("serial_patterns", year_pattern),
    );
    let changed = ORACLE
        .replace(
            "'Every ten days',2,'day',10,1",
            "'Every ten days',2,'day',9,1",
        )
        .replace(
            "'Year {Year}, vol. {X}, no. {Y}','Volume',1,6,",
            "'Year {Year}, vol. {X}, no. {Y}','Volume',1,4,",
        );
    switch(&store, &changed);
    assert_eq!(local(&db, 9, "3"), Some(ten_days));
    assert_eq!(local(&db, 10, "12"), Some(year_pattern));
    let frequency = store
        .frequencies()
        .unwrap()
        .into_iter()
        .find(|f| f.id.0 == ten_days)
        .unwrap();
    assert_eq!(
        frequency.rule,
        FrequencyRule::OneEvery {
            unit: TimeUnit::Day,
            units: Count::new(9).unwrap(),
        }
    );
    assert_eq!(
        version("serial_frequencies", ten_days),
        frequency_version + 1
    );
    assert_eq!(
        version("serial_patterns", year_pattern),
        pattern_version + 1
    );
    let every: i64 = db
        .query_row(
            "SELECT every FROM serial_pattern_counters WHERE pattern_id = ?1 AND slot = 'x'",
            [year_pattern],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(every, 4);
}

#[test]
fn a_taken_name_gets_a_number_and_a_deleted_factory_row_comes_back() {
    let (_dir, store, db) = institution();
    // The library already has a frequency with the name of Koha's row 3, and deleted the
    // irregular factory row before the switch.
    change(
        &store,
        SerialCommand::SaveFrequency {
            id: None,
            draft: FrequencyDraft {
                name: Some("EVERY TEN DAYS".to_owned()),
                rule: FrequencyRule::Irregular,
            },
        },
    );
    let irregular: i64 = db
        .query_row(
            "SELECT id FROM serial_frequencies WHERE factory = 'irregular'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    change(
        &store,
        SerialCommand::Delete {
            row: SerialRow::Frequency(elzevir_app::serials::FrequencyId(irregular)),
        },
    );
    switch(&store, ORACLE);
    let frequencies = store.frequencies().unwrap();
    let ten_days = local(&db, 9, "3").unwrap();
    let named = frequencies.iter().find(|f| f.id.0 == ten_days).unwrap();
    assert_eq!(named.name.as_deref(), Some("Every ten days (2)"));
    let back = frequencies
        .iter()
        .find(|f| f.factory == Some(FactoryFrequency::Irregular))
        .unwrap();
    assert_eq!(local(&db, 9, "5"), Some(back.id.0));
    assert_ne!(back.id.0, irregular, "a new row, since the old one is gone");
}

#[test]
fn a_library_row_deleted_after_the_switch_is_written_again() {
    let (_dir, store, db) = institution();
    switch(&store, ORACLE);
    let twice = local(&db, 9, "4").unwrap();
    change(
        &store,
        SerialCommand::Delete {
            row: SerialRow::Frequency(elzevir_app::serials::FrequencyId(twice)),
        },
    );
    let done = switch(&store, ORACLE);
    assert_eq!(done.again, 1 + 5, "only the deleted row is new");
    let again = local(&db, 9, "4").unwrap();
    assert_ne!(again, twice);
    let first = store.frequencies().unwrap().first().map(|f| f.id.0);
    assert_eq!(first, Some(again), "back in Koha's place, first");
}
