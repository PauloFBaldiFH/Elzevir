// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use elzevir_app::call_number::preview::check;
use elzevir_app::call_number::versions::{Change, Command, Publication, Refusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_store::CommandFailed;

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

fn command(section: &str, expected: i64, change: Change) -> WriteCommand {
    WriteCommand::AuthorTable(Box::new(Command {
        section: section.into(),
        expected,
        impact: elzevir_app::call_number::versions::Impact::review(
            section,
            &std::collections::BTreeMap::new(),
        )
        .unwrap(),
        change,
    }))
}

fn publish(text: &str) -> Change {
    Change::Publish {
        new: Box::new(publication(text)),
        baseline: None,
    }
}

#[test]
fn versions_survive_restart_and_rollback_without_losing_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let first = command(
        "",
        0,
        Change::Publish {
            new: Box::new(publication("Able 007")),
            baseline: Some(publication("Able 002")),
        },
    );
    assert!(store.submit(first.clone()).unwrap().wait().is_err());
    assert!(store.submit_as(999, first.clone()).unwrap().wait().is_err());
    assert_eq!(
        store.submit_as(actor.0, first).unwrap().wait().unwrap(),
        WriteOutput::AuthorTable(1)
    );
    store.shutdown().unwrap();
    let store = open(&dir);
    let saved = store.managed_author_table("").unwrap().unwrap();
    assert_eq!((saved.revision, saved.version), (1, 1));
    assert_eq!(saved.table.rows(0).next().unwrap().number, "007");
    assert!(store.managed_author_table("junior").unwrap().is_none());
    let submit = |cmd| store.submit_as(actor.0, cmd).unwrap().wait();
    submit(command("junior", 0, publish("Able 555"))).unwrap();
    assert!(submit(command("junior", 1, Change::Rollback { version: 0 })).is_err());
    assert_eq!(
        submit(command("", 1, Change::Rollback { version: 0 })).unwrap(),
        WriteOutput::AuthorTable(2)
    );
    let restored = store.managed_author_table("").unwrap().unwrap();
    assert_eq!((restored.revision, restored.version), (2, 0));
    assert_eq!(restored.table.rows(0).next().unwrap().number, "002");
    let history: Vec<String> = store
        .readers()
        .read(|db| {
            db.prepare(
                "SELECT command FROM audit_log WHERE kind LIKE 'author_table.%' ORDER BY seq",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()
        })
        .unwrap();
    assert_eq!(history.len(), 3);
    assert!(history.iter().all(|json| !json.contains("Able")));
}

#[test]
fn two_writers_cannot_replace_the_same_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let submit = |text| {
        store
            .submit_as(actor.0, command("junior", 0, publish(text)))
            .unwrap()
    };
    let first = submit("Ab 01");
    let second = submit("Ab 02");
    assert_eq!(first.wait().unwrap(), WriteOutput::AuthorTable(1));
    assert!(matches!(
        second.wait(),
        Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(
            Refusal::Stale
        )))
    ));
    assert_eq!(
        store
            .managed_author_table("junior")
            .unwrap()
            .unwrap()
            .table
            .rows(0)
            .next()
            .unwrap()
            .number,
        "01"
    );
}

#[test]
fn failed_selection_undoes_the_payload_and_audit_and_corruption_never_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("elzevir.db");
    let store = open(&dir);
    let actor = admin(&store);
    store
        .submit_as(actor.0, command("", 0, publish("Ab 001")))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
    // Inject a failure between the two inserts, with the production writer stopped.
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_event BEFORE INSERT ON author_table_events
         BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;",
        )
        .unwrap();
    let store = open(&dir);
    let next = command("", 1, publish("Ab 002"));
    assert!(matches!(
        store.submit_as(actor.0, next.clone()).unwrap().wait(),
        Err(CommandFailed::Storage(_))
    ));
    assert_eq!(store.managed_author_table("").unwrap().unwrap().revision, 1);
    store.shutdown().unwrap();
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch("DROP TRIGGER refuse_event").unwrap();
        for sql in [
            "SELECT count(*) FROM author_table_versions",
            "SELECT count(*) FROM audit_log WHERE kind LIKE 'author_table.%'",
        ] {
            assert_eq!(db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        }
    }
    let store = open(&dir);
    store.submit_as(actor.0, next).unwrap().wait().unwrap();
    store.shutdown().unwrap();
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute(
            "UPDATE author_table_versions SET content='damaged' WHERE version=1",
            [],
        )
        .unwrap();
    let store = open(&dir);
    assert!(matches!(
        store
            .submit_as(actor.0, command("", 2, Change::Rollback { version: 1 }))
            .unwrap()
            .wait(),
        Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(
            Refusal::Corrupt
        )))
    ));
    assert_eq!(store.managed_author_table("").unwrap().unwrap().version, 2);
    store.shutdown().unwrap();
    rusqlite::Connection::open(file)
        .unwrap()
        .execute(
            "UPDATE author_table_versions SET content='damaged' WHERE version=2",
            [],
        )
        .unwrap();
    assert!(open(&dir).managed_author_table("").is_err());
}

#[test]
fn only_administrators_can_publish_and_the_baseline_is_write_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let created = store
        .submit_as(
            actor.0,
            WriteCommand::Staff(StaffCommand::Create {
                login: "desk".to_owned(),
                password_hash: String::new(),
                permissions: BTreeSet::from([Permission::StaffInterface]),
            }),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(desk) = created else {
        panic!("expected staff account")
    };
    let first = command("", 0, publish("Ab 001"));
    assert!(matches!(
        store.submit_as(desk.0, first.clone()).unwrap().wait(),
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::Administration
        )))
    ));
    let submit = |cmd| store.submit_as(actor.0, cmd).unwrap().wait();
    submit(first).unwrap();
    let misplaced = Change::Publish {
        new: Box::new(publication("Ab 002")),
        baseline: Some(publication("Ab 003")),
    };
    for invalid in [
        command("", 1, misplaced),
        command("bad section", 0, publish("Ab 004")),
    ] {
        assert!(matches!(
            submit(invalid),
            Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(
                Refusal::Invalid
            )))
        ));
    }
    assert_eq!(store.managed_author_table("").unwrap().unwrap().revision, 1);
}

#[test]
fn reviewed_profiles_are_rechecked_for_publication_and_rollback() {
    use elzevir_app::call_number::{Method, Profile, versions::Impact};
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let save = |row_version, name: &str, method| {
        store
            .change(
                actor,
                CatalogSettingsCommand::Profile {
                    name: name.into(),
                    row_version,
                    profile: Some(Box::new(Profile {
                        method,
                        ..Profile::default()
                    })),
                },
            )
            .unwrap();
    };
    let submit = |cmd| store.submit_as(actor.0, cmd).unwrap().wait();
    submit(command("", 0, publish("Ab 001"))).unwrap();
    let pending = command("", 1, publish("Ab 002"));
    save(1, "Letters", Method::Letters);
    submit(pending).unwrap();
    let rollback = command("", 2, Change::Rollback { version: 1 });
    save(2, "Study", Method::Title);
    let stale = |cmd| {
        assert!(matches!(
            submit(cmd),
            Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(
                Refusal::Stale
            )))
        ));
    };
    stale(rollback);
    let mut pending = command("", 2, publish("Ab 003"));
    let WriteCommand::AuthorTable(ref mut review) = pending else {
        panic!("expected section publication")
    };
    review.impact = Impact::review("", &store.profiles().unwrap()).unwrap();
    assert_eq!(review.impact.names, ["Study"]);
    save(3, "Study", Method::Table);
    stale(pending);
    assert_eq!(store.managed_author_table("").unwrap().unwrap().revision, 2);
}

#[test]
fn reviewed_takeover_preserves_a_named_file_section_and_rejects_replay() {
    use elzevir_app::call_number::preview::{Baseline, Submission};
    use elzevir_domain::call_number::AuthorTable;
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let (file, _) = AuthorTable::parse("Ab 999\n@table kids\nAb 007").unwrap();
    let map = serde_json::from_str(r#"{"encoding":"utf8","section":"kids"}"#).unwrap();
    let profiles = store.profiles().unwrap();
    let input = Submission {
        bytes: b"Ab 008",
        mapping: &map,
        baseline: Baseline::File(&file),
        source: "Local",
        edition: "2026",
        system: None,
        profiles: &profiles,
    };
    let (review, report) = input.review().unwrap();
    assert_eq!(serde_json::to_value(report).unwrap()["changed"], 1);
    let publish = WriteCommand::AuthorTable(Box::new(review.confirm(&input).unwrap()));
    let submit = |cmd| store.submit_as(actor.0, cmd).unwrap().wait();
    submit(publish.clone()).unwrap();
    let saved = store.managed_author_table("kids").unwrap().unwrap();
    assert_eq!(saved.table.rows(0).next().unwrap().number, "008");
    let managed = Submission {
        baseline: Baseline::Managed {
            section: "kids",
            revision: saved.revision,
            table: &saved.table,
        },
        ..input
    };
    assert!(review.confirm(&managed).is_err());
    let (updated, _) = managed.review().unwrap();
    submit(WriteCommand::AuthorTable(Box::new(
        updated.confirm(&managed).unwrap(),
    )))
    .unwrap();
    submit(command("kids", 2, Change::Rollback { version: 0 })).unwrap();
    let restored = store.managed_author_table("kids").unwrap().unwrap();
    assert_eq!(restored.table.rows(0).next().unwrap().number, "007");
    assert!(matches!(
        submit(publish),
        Err(CommandFailed::Rejected(WriteRefusal::AuthorTable(
            Refusal::Stale
        )))
    ));
    assert!(store.managed_author_table("").unwrap().is_none());
}

#[test]
fn confirmation_binds_even_equivalent_uploads_mapping_provenance_and_baseline() {
    use elzevir_app::call_number::preview::{Baseline, Submission};
    use elzevir_domain::call_number::AuthorTable;
    let map = serde_json::from_str(r#"{"encoding":"utf8","section":""}"#).unwrap();
    let other = serde_json::from_str(r#"{"encoding":"latin1","section":""}"#).unwrap();
    let installed = |s| AuthorTable::parse(s).unwrap().0;
    let table = installed("Ab 001");
    let profiles = std::collections::BTreeMap::new();
    let mut input = Submission {
        bytes: b"Ab 003",
        mapping: &map,
        baseline: Baseline::File(&table),
        source: "Local",
        edition: "1",
        system: None,
        profiles: &profiles,
    };
    let (review, _) = input.review().unwrap();
    input.bytes = b"Ab 003\n";
    assert!(review.confirm(&input).is_err());
    input.bytes = b"Ab 003";
    input.mapping = &other;
    assert!(review.confirm(&input).is_err());
    input.mapping = &map;
    input.edition = "2";
    assert!(review.confirm(&input).is_err());
    input.edition = "1";
    input.system = Some(elzevir_app::call_number::System::Pha);
    assert!(matches!(review.confirm(&input), Err(Refusal::Stale)));
    input.system = None;
    let changed = installed("Ab 002");
    input.baseline = Baseline::File(&changed);
    assert!(review.confirm(&input).is_err());
    for s in ["Ab 001\nAb 002", "Ab 001\n???", "Ab 003\nAc 002"] {
        let dirty = installed(s);
        assert!(
            Submission {
                baseline: Baseline::File(&dirty),
                ..input
            }
            .review()
            .is_err()
        );
    }
    input.baseline = Baseline::New(Some(&table));
    assert!(input.review().is_err());
    input.baseline = Baseline::New(None);
    assert!(review.confirm(&input).is_err());
    let (new, report) = input.review().unwrap();
    assert_eq!(serde_json::to_value(report).unwrap()["added"], 1);
    assert!(matches!(
        new.confirm(&input).unwrap().change,
        Change::Publish { baseline: None, .. }
    ));
    input.bytes = b"Ab 001\nAb 002";
    assert!(input.review().is_err());
}

#[test]
fn managed_review_tracks_revisions_and_only_dependent_layouts() {
    use elzevir_app::call_number::{
        Profile,
        preview::{Baseline, Submission},
    };
    use elzevir_domain::call_number::AuthorTable;

    let map = serde_json::from_str(r#"{"encoding":"utf8","section":""}"#).unwrap();
    let table = AuthorTable::parse("Ab 001").unwrap().0;
    let profiles = std::collections::BTreeMap::new();
    let baseline = |revision| Baseline::Managed {
        section: "",
        revision,
        table: &table,
    };
    let input = Submission {
        bytes: b"Ab 002",
        mapping: &map,
        baseline: baseline(1),
        source: "Local",
        edition: "1",
        system: None,
        profiles: &profiles,
    };
    let (review, _) = input.review().unwrap();
    assert!(matches!(
        review.confirm(&Submission {
            baseline: baseline(2),
            ..input
        }),
        Err(Refusal::Stale)
    ));
    let mut other = profiles.clone();
    other.insert(
        "Children".to_owned(),
        Profile {
            table_name: "kids".into(),
            ..Profile::default()
        },
    );
    assert!(
        review
            .confirm(&Submission {
                profiles: &other,
                ..input
            })
            .is_ok()
    );
    other.insert("Study".to_owned(), Profile::default());
    assert!(matches!(
        review.confirm(&Submission {
            profiles: &other,
            ..input
        }),
        Err(Refusal::Stale)
    ));
}

#[test]
fn snapshot_preflight_checks_history_even_when_the_active_selection_is_sound() {
    use elzevir_store::inspect_snapshot;
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let actor = admin(&store);
    let submit = |revision, change| {
        store
            .submit_as(actor.0, command("kids", revision, change))
            .unwrap()
            .wait()
            .unwrap();
    };
    submit(
        0,
        Change::Publish {
            new: Box::new(publication("Ab 002")),
            baseline: Some(publication("Ab 001")),
        },
    );
    submit(1, publish("Ab 003"));
    submit(2, Change::Rollback { version: 0 });
    let clean = dir.path().join("clean.db");
    store.readers().snapshot(&clean).unwrap();
    store.shutdown().unwrap();
    inspect_snapshot(&clean).unwrap();
    for (i, sql) in [
        "UPDATE author_table_versions SET content='broken' WHERE version=2",
        "UPDATE author_table_versions SET sha256=lower(hex(zeroblob(32))) WHERE version=0",
        "UPDATE author_table_versions SET edition='other' WHERE version=1",
        "UPDATE author_table_versions SET (sha256,content)=(SELECT sha256,content FROM author_table_versions WHERE version=1) WHERE version=2",
        "DELETE FROM author_table_events WHERE revision=2",
        "UPDATE author_table_events SET version=1 WHERE revision=3",
        "DELETE FROM author_table_versions WHERE version=0",
        "DELETE FROM author_table_events WHERE revision=3",
        "DROP TABLE author_table_events",
    ]
    .iter()
    .enumerate()
    {
        let copy = dir.path().join(format!("bad-{i}.db"));
        std::fs::copy(&clean, &copy).unwrap();
        let db = rusqlite::Connection::open(&copy).unwrap();
        db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        db.execute_batch(sql).unwrap();
        drop(db);
        let before = std::fs::read(&copy).unwrap();
        assert!(inspect_snapshot(&copy).is_err(), "accepted {sql}");
        assert_eq!(std::fs::read(&copy).unwrap(), before);
    }
}

#[test]
fn the_declared_system_follows_its_version_and_older_schemas_stay_undeclared() {
    use elzevir_app::call_number::System;
    use elzevir_store::inspect_snapshot;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(&dir);
    let actor = admin(&store);
    let declare = |text, system| Change::Publish {
        new: Box::new(Publication {
            system,
            ..publication(text)
        }),
        baseline: None,
    };
    let submit = |store: &ElzevirStore, cmd| store.submit_as(actor.0, cmd).unwrap().wait();
    let selected = |store: &ElzevirStore| {
        let tables = store.author_tables(None).unwrap();
        match tables.origin("") {
            elzevir_app::call_number::Origin::Managed { managed, .. } => managed.system,
            other => panic!("expected a managed section, not {other:?}"),
        }
    };
    submit(&store, command("", 0, declare("Ab 001", None))).unwrap();
    assert_eq!(selected(&store), None);
    store.shutdown().unwrap();

    // The same library as migration 232 left it: no column, and still a valid image.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "ALTER TABLE author_table_versions DROP COLUMN system; PRAGMA user_version=232;",
    )
    .unwrap();
    drop(db);
    inspect_snapshot(&path).unwrap();
    let store = open(&dir);
    assert_eq!(selected(&store), None);

    // Equal content can be published again to declare its system; rollback restores
    // what the earlier version said.
    let pha = Some(System::Pha);
    submit(&store, command("", 1, declare("Ab 001", pha))).unwrap();
    assert_eq!(selected(&store), pha);
    submit(&store, command("", 2, Change::Rollback { version: 1 })).unwrap();
    assert_eq!(selected(&store), None);
    let history = store.author_table_versions().unwrap();
    let systems: Vec<_> = history[""].saved.iter().map(|v| v.system).collect();
    assert_eq!(systems, [pha, None]);
    store.shutdown().unwrap();
    inspect_snapshot(&path).unwrap();

    // A declaration that disagrees with its audit record is a damaged history.
    for value in ["'cutter_sanborn'", "NULL"] {
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "UPDATE author_table_versions SET system={value} WHERE version=2"
            ))
            .unwrap();
        assert!(inspect_snapshot(&path).is_err(), "{value}");
    }
}
