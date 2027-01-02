// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir join-authorities`: the names and subjects written twice because of the form of
//! their accents (docs/specs/catalog/authority-merge.md, items 65 to 69). Every name is
//! fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;
use std::process::Command;

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::UndoAuthorityMerge;
use elzevir_app::catalog::{CatalogCommand, NewContribution, NewInstance, NewRecord, NewSubject};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectKind};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const JOINED: &str = "Araújo, Antônio Gonçalves";
const APART: &str = "Arau\u{301}jo, Anto\u{302}nio Gonc\u{327}alves";

fn open(dir: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: CatalogCommand) {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
}

fn add(store: &ElzevirStore, title: &str, name: &str, subject: &str, thesaurus: Option<&str>) {
    let record = NewRecord {
        work_title: title.to_owned(),
        contributions: vec![NewContribution {
            kind: AgentKind::Person,
            heading: name.to_owned(),
            role: Some("aut".to_owned()),
            role_term: None,
            primary: true,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        subjects: vec![NewSubject {
            kind: SubjectKind::Topic,
            heading: subject.to_owned(),
            thesaurus: thesaurus.map(str::to_owned),
            uncontrolled: false,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
        ..NewRecord::default()
    };
    submit(store, CatalogCommand::AddRecord(Box::new(record)));
}

fn join(dir: &Path, more: &[&str]) -> String {
    let ran = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["join-authorities", "--data-dir"])
        .arg(dir)
        .args(more)
        .output()
        .unwrap();
    let said = String::from_utf8(ran.stdout).unwrap();
    assert!(
        ran.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    said
}

/// The person of each Work, by the title.
fn people(dir: &Path) -> Vec<String> {
    open(dir)
        .readers()
        .read(|c| {
            c.prepare(
                "SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 ORDER BY c.work_id",
            )?
            .query_map([], |row| row.get(0))?
            .collect()
        })
        .unwrap()
}

fn backups(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("backups")).map_or(0, Iterator::count)
}

#[test]
fn the_list_comes_first_and_the_join_makes_a_backup_and_can_be_undone() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    {
        let store = open(dir);
        add(&store, "Obra um", JOINED, "História", Some("lcsh"));
        add(&store, "Obra dois", APART, "Histo\u{301}ria", Some("lcsh"));
        add(&store, "Obra três", APART, "Po\u{301}lvora", None);
        add(
            &store,
            "Obra quatro",
            "Araujo, Antonio",
            "Pólvora",
            Some("lcsh"),
        );
    }
    let before = vec![JOINED, APART, APART, "Araujo, Antonio"];

    let listed = join(dir, &[]);
    for said in [
        "written twice, to join: 2",
        &format!("name \"{JOINED}\": works to move 2, works of the one that stays 1"),
        "subject \"História\": works to move 1, works of the one that stays 1",
        "to look at in Authorities, Duplicates: 1\n  subject \"Pólvora\"",
        "nothing was written",
    ] {
        assert!(listed.contains(said), "{said}: {listed}");
    }
    assert_eq!(people(dir), before);
    assert_eq!(backups(dir), 0);

    let joined = join(dir, &["--confirm"]);
    assert!(joined.contains("joined: 2"), "{joined}");
    assert_eq!(people(dir), [JOINED, JOINED, JOINED, "Araujo, Antonio"]);
    assert_eq!(backups(dir), 1);

    // A second time there is nothing to do, and no other backup.
    let again = join(dir, &["--confirm"]);
    assert!(again.contains("to join: 0"), "{again}");
    assert_eq!(backups(dir), 1);

    {
        let store = open(dir);
        let (merge, removed) = store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT audit_seq, removed FROM authority_merges WHERE class = 'agent'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .unwrap();
        submit(
            &store,
            CatalogCommand::UndoAuthorityMerge(UndoAuthorityMerge {
                merge,
                removed: LinkedAuthority::Agent(AgentId(removed)),
            }),
        );
    }
    assert_eq!(people(dir), before);
}

#[test]
fn a_running_server_keeps_the_command_out() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    add(&open(dir), "Obra um", JOINED, "História", None);
    let lock = std::fs::File::create(dir.join("elzevir.lock")).unwrap();
    lock.lock().unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["join-authorities", "--data-dir"])
        .arg(dir)
        .output()
        .unwrap();
    assert!(!ran.status.success());
    let said = String::from_utf8_lossy(&ran.stderr).into_owned();
    assert!(said.contains("another Elzevir process is using"), "{said}");
}
