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
    drop(store);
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
