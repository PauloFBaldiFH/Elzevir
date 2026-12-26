// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of the self-check terminals on SQLite
//! (docs/specs/circulation/sip2.md, items 35 to 39).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "tests: a wrong answer fails the test"
)]

use elzevir_app::audit_entities::{AuditEntity, SIP_TERMINALS};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_app::sip_terminals::{
    Encoding, FileEntered, FiledTerminal, LeftOut, MAX_TERMINALS, SipTerminal, SipTerminals as _,
    TerminalCommand, TerminalEntry, TerminalError, TerminalId, TerminalOutput, TerminalRefusal,
    TerminalWays, Terminator,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::TrailReader as _;
use elzevir_domain::catalog::BranchId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// Keeps the terminals.
const KEEPER: StaffId = StaffId(1);
/// Operates the desk.
const DESK: StaffId = StaffId(2);
/// The accounts of two terminals.
const DOOR: StaffId = StaffId(3);
const HALL: StaffId = StaffId(4);
const CENTRAL: BranchId = BranchId(1);
const ANNEX: BranchId = BranchId(2);

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn database(dir: &tempfile::TempDir) -> Connection {
    Connection::open(dir.path().join("library.db")).unwrap()
}

fn institution() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    database(&dir)
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Anexo');
             INSERT INTO staff_accounts (id, login, password_hash)
                 VALUES (1, 'keeper', 'x'), (2, 'desk', 'x'), (3, 'door', 'x'), (4, 'hall', 'x');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
                 (1, 'self_check_terminals'), (2, 'staff_interface'), (2, 'operate_desk');",
        )
        .unwrap();
    (dir, store)
}

fn entry(name: &str, staff: StaffId) -> TerminalEntry {
    TerminalEntry {
        name: name.to_owned(),
        staff,
        branch: CENTRAL,
        ways: TerminalWays::default(),
        active: true,
    }
}

fn change(store: &ElzevirStore, command: TerminalCommand) -> Result<TerminalOutput, TerminalError> {
    store.change_terminals(Some(KEEPER), command)
}

fn add(store: &ElzevirStore, entry: TerminalEntry) -> Result<TerminalId, TerminalError> {
    match change(store, TerminalCommand::Add(entry))? {
        TerminalOutput::Saved { id, row_version: 1 } => Ok(id),
        other => panic!("{other:?}"),
    }
}

fn refusal(answer: Result<TerminalId, TerminalError>) -> TerminalRefusal {
    match answer {
        Err(TerminalError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

/// The kinds of the lines of a History, latest first.
fn history(store: &ElzevirStore, entity: AuditEntity, id: i64) -> Vec<String> {
    store
        .trail(entity, id, 0, 50)
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.kind)
        .collect()
}

fn names(store: &ElzevirStore) -> Vec<String> {
    let terminals = store.terminals().unwrap();
    terminals.into_iter().map(|t| t.entry.name).collect()
}

#[test]
fn a_terminal_is_added_found_by_its_login_changed_and_taken_away() {
    let (_dir, store) = institution();
    let id = add(&store, entry(" Porta ", DOOR)).unwrap();
    let kept = store.terminal_of("door").unwrap().unwrap();
    assert_eq!(
        kept,
        SipTerminal {
            id,
            row_version: 1,
            entry: entry("Porta", DOOR),
            login: "door".to_owned(),
            branch_name: "Central".to_owned(),
        }
    );
    assert_eq!(store.terminal_of("hall").unwrap(), None);
    let becomes = TerminalEntry {
        name: "Saguão".to_owned(),
        staff: HALL,
        branch: ANNEX,
        ways: TerminalWays {
            terminator: Terminator::Cr,
            encoding: Encoding::Utf8,
            keeps_excess: false,
            writeoff_type: Some("06".to_owned()),
        },
        active: false,
    };
    let change_it = TerminalCommand::Change {
        id,
        row_version: 1,
        entry: becomes.clone(),
    };
    assert_eq!(
        change(&store, change_it.clone()),
        Ok(TerminalOutput::Saved { id, row_version: 2 })
    );
    let kept = store.terminal_of("hall").unwrap().unwrap();
    assert_eq!((kept.entry, kept.row_version), (becomes, 2));
    assert_eq!(kept.branch_name, "Anexo");
    assert_eq!(store.terminal_of("door").unwrap(), None);
    // Over the page of before.
    assert_eq!(
        change(&store, change_it),
        Err(TerminalRefusal::Stale.into())
    );
    let remove = |row_version| TerminalCommand::Remove {
        id,
        row_version,
        name: "Saguão".to_owned(),
        staff: HALL,
    };
    assert_eq!(
        change(&store, remove(1)),
        Err(TerminalRefusal::Stale.into())
    );
    assert_eq!(change(&store, remove(2)), Ok(TerminalOutput::Removed));
    assert_eq!(change(&store, remove(2)), Err(TerminalRefusal::Gone.into()));
    assert_eq!(names(&store), Vec::<String>::new());
    // Each change is in the History of the register and of the account.
    let all = [
        "sip_terminals.remove",
        "sip_terminals.change",
        "sip_terminals.add",
    ];
    assert_eq!(history(&store, AuditEntity::Settings, SIP_TERMINALS), all);
    assert_eq!(
        history(&store, AuditEntity::StaffAccount, DOOR.0),
        ["sip_terminals.add"]
    );
}

#[test]
fn a_terminal_that_cannot_be_kept_is_refused_with_the_reason() {
    let (dir, store) = institution();
    add(&store, entry("Porta", DOOR)).unwrap();
    // One account is of one terminal, and one name too, whatever the case.
    assert_eq!(
        refusal(add(&store, entry("Outro", DOOR))),
        TerminalRefusal::AccountTaken("Porta".to_owned())
    );
    assert_eq!(
        refusal(add(&store, entry("PORTA", HALL))),
        TerminalRefusal::NameTaken("PORTA".to_owned())
    );
    assert_eq!(
        refusal(add(&store, entry("  ", HALL))),
        TerminalRefusal::Name
    );
    assert_eq!(
        refusal(add(&store, entry("Outro", StaffId(99)))),
        TerminalRefusal::UnknownAccount
    );
    let nowhere = TerminalEntry {
        branch: BranchId(99),
        ..entry("Outro", HALL)
    };
    assert_eq!(
        refusal(add(&store, nowhere)),
        TerminalRefusal::UnknownBranch
    );
    let mut forgives = entry("Outro", HALL);
    forgives.ways.writeoff_type = Some("6".to_owned());
    assert_eq!(
        refusal(add(&store, forgives)),
        TerminalRefusal::WriteoffType("6".to_owned())
    );
    assert_eq!(names(&store), ["Porta"]);
    // The desk does not keep the terminals.
    assert_eq!(
        store.change_terminals(Some(DESK), TerminalCommand::Add(entry("Outro", HALL))),
        Err(TerminalError::Denied)
    );
    let db = database(&dir);
    for number in 1..i64::try_from(MAX_TERMINALS).unwrap() {
        db.execute(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?1, 't' || ?1, 'x')",
            [100 + number],
        )
        .unwrap();
        db.execute(
            "INSERT INTO sip_terminals (name, staff_id, branch_id, terminator, encoding,
                 keeps_excess, active)
             VALUES ('t' || ?1, ?1, 1, 'cr', 'utf-8', 1, 1)",
            [100 + number],
        )
        .unwrap();
    }
    assert_eq!(
        refusal(add(&store, entry("Outro", HALL))),
        TerminalRefusal::TooMany
    );
}

#[test]
fn the_terminals_of_the_file_enter_once_and_what_cannot_is_told() {
    let (_dir, store) = institution();
    let filed = |login: &str, branch: &str| FiledTerminal {
        login: login.to_owned(),
        branch: branch.to_owned(),
        ways: TerminalWays {
            terminator: Terminator::Cr,
            ..TerminalWays::default()
        },
    };
    let enter = |terminals: Vec<FiledTerminal>| {
        store.change_terminals(None, TerminalCommand::EnterFromFile(terminals))
    };
    // A file with none leaves the door open for the day it has some.
    assert_eq!(enter(Vec::new()), Ok(TerminalOutput::Entered(None)));
    let file = vec![
        filed("door", "Central"),
        filed("nobody", "Central"),
        filed("hall", "Nowhere"),
    ];
    let Ok(TerminalOutput::Entered(Some(FileEntered { entered, left_out }))) = enter(file.clone())
    else {
        panic!("the terminals of the file did not enter");
    };
    assert_eq!(entered.len(), 1);
    assert_eq!(
        left_out,
        [
            ("nobody".to_owned(), LeftOut::UnknownAccount),
            ("hall".to_owned(), LeftOut::UnknownBranch)
        ]
    );
    let kept = store.terminal_of("door").unwrap().unwrap();
    assert_eq!(kept.entry.name, "door");
    assert_eq!(kept.entry.ways.terminator, Terminator::Cr);
    // What the library takes away does not come back with the next start.
    change(
        &store,
        TerminalCommand::Remove {
            id: kept.id,
            row_version: 1,
            name: "door".to_owned(),
            staff: DOOR,
        },
    )
    .unwrap();
    assert_eq!(enter(file), Ok(TerminalOutput::Entered(None)));
    assert_eq!(names(&store), Vec::<String>::new());
    assert_eq!(
        history(&store, AuditEntity::Settings, SIP_TERMINALS),
        ["sip_terminals.remove", "sip_terminals.enter"]
    );
    // Only the server reads the file.
    assert_eq!(
        change(
            &store,
            TerminalCommand::EnterFromFile(vec![filed("hall", "Central")])
        ),
        Err(TerminalError::Denied)
    );
}

#[test]
fn a_branch_with_a_terminal_is_in_use() {
    let (_dir, store) = institution();
    let at_annex = TerminalEntry {
        branch: ANNEX,
        ..entry("Porta", DOOR)
    };
    add(&store, at_annex).unwrap();
    let delete = WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Delete(
        RegistryEntry::Branch(ANNEX),
    )));
    assert!(store.submit(delete).unwrap().wait().is_err());
    assert!(store.terminal_of("door").unwrap().is_some());
}

#[test]
fn whoever_kept_the_circulation_policy_keeps_the_terminals_after_the_migration() {
    let (dir, store) = institution();
    store.shutdown().unwrap();
    let db = database(&dir);
    db.execute_batch(
        "DELETE FROM staff_permissions WHERE permission = 'self_check_terminals';
         INSERT INTO staff_permissions VALUES (2, 'circulation_policy');
         INSERT INTO staff_profiles (id, name) VALUES (9, 'Policy');
         INSERT INTO staff_profile_permissions VALUES (9, 'circulation_policy');",
    )
    .unwrap();
    // The migration, twice: it adds only what is missing.
    for _ in 0..2 {
        db.execute_batch(include_str!("../src/sip_terminals.sql"))
            .unwrap();
    }
    let held = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    let name = Permission::SelfCheckTerminals.as_str();
    for (table, column, id) in [
        ("staff_permissions", "staff_id", 2),
        ("staff_profile_permissions", "profile_id", 9),
    ] {
        assert_eq!(
            held(&format!(
                "SELECT max({column}) * count(*) FROM {table} WHERE permission = '{name}'"
            )),
            id
        );
    }
}
