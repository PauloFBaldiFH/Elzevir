// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-04b: generation reads managed and file sections as one view and pins what it used.
use super::*;
use elzevir_app::call_number::preview::check;
use elzevir_app::call_number::versions::{Change, Command, Impact, Publication};
use elzevir_app::call_number::{Adjustment, Issue, Profile, Tables, Unverified};
use elzevir_domain::call_number::AuthorTable;
use std::collections::BTreeMap;
use std::sync::Arc;

const FILE: &str = "Ab 101\n@table kids\nAb 202\n";

fn publication(text: &str) -> Publication {
    let map = serde_json::from_str(r#"{"encoding":"utf8"}"#).unwrap();
    Publication {
        version: check(text.as_bytes(), &map, None)
            .unwrap()
            .candidate()
            .unwrap()
            .clone(),
        source: "Synthetic".into(),
        edition: "1".into(),
        system: None,
    }
}

fn kids() -> Profile {
    Profile {
        table_name: "kids".into(),
        layout: "{notation}".into(),
        mark: elzevir_app::call_number::Mark::None,
        ..Profile::default()
    }
}

/// Submit a reviewed change to `kids`, checked against the saved profiles.
fn change(store: &ElzevirStore, actor: StaffId, expected: i64, change: Change) {
    let impact = Impact::review("kids", &store.profiles().unwrap()).unwrap();
    let command = Command {
        section: "kids".into(),
        expected,
        impact,
        change,
    };
    store
        .submit_as(actor.0, WriteCommand::AuthorTable(Box::new(command)))
        .unwrap()
        .wait()
        .unwrap();
}

fn number(tables: &Tables, section: &str) -> String {
    let table = tables.section(section).unwrap().unwrap();
    table.rows(0).next().unwrap().number.clone()
}

fn library() -> (
    tempfile::TempDir,
    ElzevirStore,
    StaffId,
    Option<Arc<AuthorTable>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    store
        .change(
            actor,
            CatalogSettingsCommand::Profile {
                name: "Kids".into(),
                row_version: 1,
                profile: Some(Box::new(kids())),
            },
        )
        .unwrap();
    let file = Some(Arc::new(AuthorTable::parse(FILE).unwrap().0));
    (dir, store, actor, file)
}

#[test]
fn a_switch_takes_effect_without_restart_and_makes_earlier_pins_stale() {
    let (_dir, store, actor, file) = library();
    let names = BTreeSet::from(["Kids"]);
    let pin = |tables: &Tables| tables.pin(&store.profiles().unwrap(), &names).unwrap();
    let before = store.author_tables(file.clone()).unwrap();
    assert_eq!(number(&before, "kids"), "202");
    let first = pin(&before);
    assert_eq!(pin(&store.author_tables(file.clone()).unwrap()), first);
    change(
        &store,
        actor,
        0,
        Change::Publish {
            new: Box::new(publication("Ab 303")),
            baseline: Some(publication("Ab 202")),
        },
    );
    let taken = store.author_tables(file.clone()).unwrap();
    assert_eq!(number(&taken, "kids"), "303");
    // The default section has no managed history and still comes from the file.
    assert_eq!(number(&taken, ""), "101");
    let second = pin(&taken);
    assert_ne!(second, first);
    change(&store, actor, 1, Change::Rollback { version: 0 });
    let rolled = store.author_tables(file.clone()).unwrap();
    assert_eq!(number(&rolled, "kids"), "202");
    let third = pin(&rolled);
    assert!(
        third != first && third != second,
        "a rollback is a new revision"
    );
    // The view read before the switch keeps its own content.
    assert_eq!(number(&before, "kids"), "202");
    assert_eq!(number(&taken, "kids"), "303");
    store.shutdown().unwrap();
}

#[test]
fn a_damaged_selection_refuses_its_section_only() {
    let (dir, store, actor, file) = library();
    change(
        &store,
        actor,
        0,
        Change::Publish {
            // Never read before the damage, so no parsed copy of it exists.
            new: Box::new(publication("Abdamaged 404")),
            baseline: Some(publication("Ab 202")),
        },
    );
    store.shutdown().unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE author_table_versions SET content='damaged' WHERE version=1",
            [],
        )
        .unwrap();
    let store = open(&dir);
    let tables = store.author_tables(file).unwrap();
    assert_eq!(tables.section("kids").err(), Some(Unverified));
    assert_eq!(number(&tables, ""), "101");
    let record = elzevir_app::catalog::NewRecord {
        work_title: "Able".into(),
        instance: elzevir_app::catalog::NewInstance {
            title: "Able".into(),
            ..Default::default()
        },
        ..empty_record()
    };
    let profile = kids();
    assert_eq!(
        profile
            .resolved(&record, &tables, "", &Adjustment::default())
            .err(),
        Some(Issue::Unverified)
    );
    // A profile that consults no table still works.
    let plain = Profile {
        method: elzevir_app::call_number::Method::Letters,
        ..profile
    };
    assert!(
        plain
            .resolved(&record, &tables, "", &Adjustment::default())
            .is_ok()
    );
    store.shutdown().unwrap();
}

#[test]
fn readers_during_switches_see_each_revision_whole() {
    let (_dir, store, actor, file) = library();
    change(
        &store,
        actor,
        0,
        Change::Publish {
            new: Box::new(publication("Ab 001")),
            baseline: Some(publication("Ab 202")),
        },
    );
    let store = Arc::new(store);
    let reader = {
        let store = Arc::clone(&store);
        let file = file.clone();
        std::thread::spawn(move || {
            let mut seen = BTreeMap::new();
            let mut last = 0;
            while last < 12 {
                let tables = store.author_tables(file.clone()).unwrap();
                let selected = number(&tables, "kids");
                // Every publication's number is its revision: content and event agree.
                let revision: i64 = selected.parse().unwrap();
                assert!(revision >= last, "{revision} after {last}");
                last = revision;
                *seen.entry(revision).or_insert(0) += 1;
            }
            seen
        })
    };
    for revision in 2..=12 {
        change(
            &store,
            actor,
            revision - 1,
            Change::Publish {
                new: Box::new(publication(&format!("Ab {revision:03}"))),
                baseline: None,
            },
        );
    }
    let seen = reader.join().unwrap();
    assert!(seen.contains_key(&12), "{seen:?}");
    Arc::into_inner(store).unwrap().shutdown().unwrap();
}

fn empty_record() -> elzevir_app::catalog::NewRecord {
    elzevir_app::catalog::NewRecord {
        work_title: String::new(),
        classification: None,
        contributions: Vec::new(),
        instance: elzevir_app::catalog::NewInstance::default(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        subjects: Vec::new(),
        items: elzevir_app::catalog::RecordItems::default(),
        source: None,
    }
}
