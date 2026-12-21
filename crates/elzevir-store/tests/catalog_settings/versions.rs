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
        new: publication(text),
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
            new: publication("Able 007"),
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
        new: publication("Ab 002"),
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
