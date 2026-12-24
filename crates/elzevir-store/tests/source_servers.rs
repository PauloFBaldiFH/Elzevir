// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers records are copied from, through the real single writer
//! (docs/specs/catalog/copy-cataloging.md, section 1).
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test fixtures"
)]

use std::collections::BTreeMap;
use std::time::Duration;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::drafts::DraftField;
use elzevir_app::source_health::{
    DaySums, Health, Heard, Misconfigured, PauseReason, Sign, Standing,
};
use elzevir_app::source_servers::{
    PasswordState, QuerySettings, RecordCharset, RecordSyntax, ServerAccess, ServerCommand,
    ServerEntry, ServerError, ServerId, ServerLogin, ServerOutput, ServerProblem, ServerRecords,
    ServerRefusal, ServerState, SourceServers as _, SruAccess, SruVersion, Step, Z3950Access,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::TrailReader as _;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, source_servers_at};

/// Keeps the list.
const KEEPER: StaffId = StaffId(1);
/// Catalogs, and only marks.
const CATALOGER: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    for (id, grant) in [
        (KEEPER.0, Permission::CatalogServers),
        (CATALOGER.0, Permission::Cataloguing),
    ] {
        db.execute(
            "INSERT INTO staff_accounts (id,login,password_hash) VALUES (?1,'person'||?1,'x')",
            [id],
        )
        .unwrap();
        for grant in [Permission::StaffInterface, grant] {
            db.execute(
                "INSERT INTO staff_permissions VALUES (?1,?2)",
                (id, grant.as_str()),
            )
            .unwrap();
        }
    }
    (dir, store)
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn sru(name: &str) -> ServerEntry {
    ServerEntry {
        name: name.to_owned(),
        records: ServerRecords::Bibliographic,
        access: ServerAccess::Sru(SruAccess {
            url: "https://sru.example.org/catalog".to_owned(),
            version: SruVersion::V2_0,
            record_schema: "marcxml".to_owned(),
            fields: BTreeMap::from([
                (DraftField::Isbn, "bath.isbn".to_owned()),
                (DraftField::Any, "cql.anywhere".to_owned()),
            ]),
        }),
        timeout_seconds: 5,
        country: Some("BR".to_owned()),
        state: ServerState::InUse,
        login: ServerLogin::default(),
        own_network: false,
    }
}

fn z3950(name: &str) -> ServerEntry {
    ServerEntry {
        access: ServerAccess::Z3950(Z3950Access {
            host: "z.example.org".to_owned(),
            port: 2100,
            databases: vec!["books".to_owned(), "serials".to_owned()],
            syntax: RecordSyntax::Unimarc,
            charset: RecordCharset::Iso5426,
            query: QuerySettings::read("4=1 2=3", [(DraftField::Title, "1=4 5=100")]).unwrap(),
        }),
        country: None,
        state: ServerState::Listed,
        ..sru(name)
    }
}

fn change(store: &ElzevirStore, command: ServerCommand) -> Result<ServerOutput, ServerError> {
    store.change_server(Some(KEEPER), command)
}

fn add(store: &ElzevirStore, entry: ServerEntry) -> ServerId {
    match change(store, ServerCommand::Add(Box::new(entry))).unwrap() {
        ServerOutput::Saved { id, row_version: 1 } => id,
        other => panic!("{other:?}"),
    }
}

fn names(store: &ElzevirStore) -> Vec<String> {
    store
        .servers()
        .unwrap()
        .into_iter()
        .map(|server| server.entry.name)
        .collect()
}

fn refusal(result: Result<ServerOutput, ServerError>) -> ServerRefusal {
    match result {
        Err(ServerError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

fn kinds(store: &ElzevirStore, id: ServerId) -> Vec<String> {
    store
        .trail(AuditEntity::SourceServer, id.0, 0, 20)
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.kind)
        .collect()
}

#[test]
fn a_server_comes_back_as_it_was_written_and_its_changes_show_in_its_history() {
    let (dir, store) = institution();
    let library = add(&store, sru("Example"));
    let union = add(&store, z3950("Example"));
    let written = store.servers().unwrap();
    assert_eq!(written[0].entry, sru("Example"));
    assert_eq!(written[1].entry, z3950("Example"));

    // The protocol may change with the rest of the entry, and leaves nothing behind.
    let edited = change(
        &store,
        ServerCommand::Edit {
            id: library,
            row_version: 1,
            entry: Box::new(z3950("Renamed")),
        },
    );
    assert_eq!(
        edited,
        Ok(ServerOutput::Saved {
            id: library,
            row_version: 2
        })
    );
    let state = ServerState::Hidden;
    change(
        &store,
        ServerCommand::SetState {
            id: library,
            row_version: 2,
            state,
        },
    )
    .unwrap();
    store.shutdown().unwrap();

    let store = open(&dir);
    let kept = store.servers().unwrap();
    assert_eq!(kept[0].row_version, 3);
    assert_eq!(
        kept[0].entry,
        ServerEntry {
            state,
            ..z3950("Renamed")
        }
    );
    assert_eq!(
        kinds(&store, library),
        [
            "sources.set_server_state",
            "sources.edit_server",
            "sources.add_server"
        ]
    );
    assert_eq!(kinds(&store, union), ["sources.add_server"]);
    assert_eq!(
        store.name(AuditEntity::SourceServer, library.0).unwrap(),
        Some("Renamed".to_owned())
    );
}

/// docs/specs/catalog/copy-cataloging.md, items 10 and 10a.
#[test]
fn a_login_comes_back_as_written_and_its_history_never_has_the_password() {
    let (dir, store) = institution();
    let login = |password| ServerLogin {
        group: "group".to_owned(),
        name: "library".to_owned(),
        password,
    };
    let id = add(&store, z3950("Example"));
    let states = [
        login(PasswordState::Kept("0123abcd".to_owned())),
        login(PasswordState::Needed),
        ServerLogin {
            password: PasswordState::Needed,
            ..ServerLogin::default()
        },
        ServerLogin::default(),
    ];
    for (version, login) in (1..).zip(states) {
        let entry = ServerEntry {
            login: login.clone(),
            ..z3950("Example")
        };
        let edit = ServerCommand::Edit {
            id,
            row_version: version,
            entry: Box::new(entry),
        };
        change(&store, edit).unwrap();
        assert_eq!(store.servers().unwrap()[0].entry.login, login);
    }
    let page = store.trail(AuditEntity::SourceServer, id.0, 0, 20).unwrap();
    // The command keeps the name of the file, and nothing here ever had the password.
    let written = page.entries.iter().find(|entry| entry.seq == 2).unwrap();
    assert!(
        written.command.contains("\"Kept\":\"0123abcd\""),
        "{written:?}"
    );

    // A server deleted takes its login along.
    let removed = ServerCommand::Remove { id, row_version: 5 };
    change(&store, removed).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
    let left: i64 = db
        .query_row("SELECT count(*) FROM source_server_logins", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

/// docs/specs/catalog/copy-cataloging.md, item 22a.
#[test]
fn only_who_keeps_the_list_gives_a_server_the_exception_of_the_own_network() {
    let (_dir, store) = institution();
    let inside = |name| ServerEntry {
        own_network: true,
        ..sru(name)
    };
    let id = add(&store, inside("Example"));
    let kept = || store.servers().unwrap()[0].entry.own_network;
    assert!(kept());
    // Another state leaves it, and an edit without it takes it away.
    let state = ServerCommand::SetState {
        id,
        row_version: 1,
        state: ServerState::Listed,
    };
    change(&store, state).unwrap();
    assert!(kept());
    let edit = |row_version, entry| ServerCommand::Edit {
        id,
        row_version,
        entry: Box::new(entry),
    };
    change(&store, edit(2, sru("Example"))).unwrap();
    assert!(!kept());
    change(&store, edit(3, inside("Example"))).unwrap();
    assert!(kept());
    change(&store, ServerCommand::Remove { id, row_version: 4 }).unwrap();

    // The number is of nobody else, and no list brings an exception.
    add(&store, sru("Example"));
    assert!(!kept());
}

#[test]
fn a_removed_server_gives_its_number_to_no_other() {
    let (_dir, store) = institution();
    let gone = add(&store, sru("Gone"));
    let remove = |row_version| ServerCommand::Remove {
        id: gone,
        row_version,
    };
    assert_eq!(
        refusal(change(&store, remove(7))),
        ServerRefusal::Stale { current: 1 }
    );
    assert_eq!(change(&store, remove(1)), Ok(ServerOutput::Removed));
    assert_eq!(
        refusal(change(&store, remove(1))),
        ServerRefusal::Gone,
        "removed twice"
    );
    let next = add(&store, sru("Gone"));
    assert_ne!(next, gone);
    assert_eq!(kinds(&store, next), ["sources.add_server"]);
}

#[test]
fn what_cannot_be_is_refused_and_changes_nothing() {
    let (_dir, store) = institution();
    let first = add(&store, sru("First"));
    add(&store, sru("Second"));
    let taken = ServerRefusal::Taken {
        kind: "sru",
        name: "First".to_owned(),
    };
    let again = ServerCommand::Add(Box::new(sru(" First ")));
    assert_eq!(refusal(change(&store, again)), taken);
    let before = store.servers().unwrap();
    let edit = |row_version, name: &str| ServerCommand::Edit {
        id: before[1].id,
        row_version,
        entry: Box::new(sru(name)),
    };
    assert_eq!(refusal(change(&store, edit(1, "First"))), taken);
    assert_eq!(
        refusal(change(&store, edit(4, "Other"))),
        ServerRefusal::Stale { current: 1 }
    );
    assert_eq!(
        refusal(change(&store, edit(1, " "))),
        ServerRefusal::Invalid(ServerProblem::Name)
    );
    assert_eq!(store.servers().unwrap(), before);
    assert_eq!(kinds(&store, first), ["sources.add_server"]);
}

#[test]
fn only_who_keeps_the_list_changes_it_and_who_catalogs_marks_their_own_searches() {
    let (_dir, store) = institution();
    let server = add(&store, sru("Example"));
    let state = |state| ServerCommand::SetState {
        id: server,
        row_version: 1,
        state,
    };
    let mark = |asked| ServerCommand::Mark { id: server, asked };
    let by = |staff, command| store.change_server(staff, command);
    assert_eq!(
        by(Some(CATALOGER), state(ServerState::Hidden)),
        Err(ServerError::Denied)
    );
    // Nobody, and the installation itself, change no server; staff enter no file.
    assert_eq!(
        by(None, state(ServerState::Hidden)),
        Err(ServerError::Denied)
    );
    assert_eq!(by(None, mark(Some(true))), Err(ServerError::Denied));
    let file = ServerCommand::EnterFromFile(vec![sru("File")]);
    assert_eq!(by(Some(KEEPER), file), Err(ServerError::Denied));
    assert_eq!(by(Some(KEEPER), mark(Some(true))), Err(ServerError::Denied));

    assert_eq!(
        by(Some(CATALOGER), mark(Some(false))),
        Ok(ServerOutput::Marked)
    );
    let marks = |staff| store.marks(staff).unwrap();
    assert_eq!(marks(CATALOGER), BTreeMap::from([(server, false)]));
    assert!(marks(KEEPER).is_empty());
    assert_eq!(store.servers().unwrap()[0].entry, sru("Example"));
    // A mark belongs to its operator, not to the History of the server.
    assert_eq!(kinds(&store, server), ["sources.add_server"]);
    by(Some(CATALOGER), mark(None)).unwrap();
    assert!(marks(CATALOGER).is_empty());

    by(Some(CATALOGER), mark(Some(true))).unwrap();
    let removed = ServerCommand::Remove {
        id: server,
        row_version: 1,
    };
    by(Some(KEEPER), removed).unwrap();
    assert!(marks(CATALOGER).is_empty());
    assert_eq!(
        refusal(by(Some(CATALOGER), mark(Some(true)))),
        ServerRefusal::Gone
    );
}

/// docs/specs/catalog/copy-cataloging.md, items 17 to 21.
#[test]
fn how_a_server_answers_is_kept_by_the_installation_alone_until_the_server_changes() {
    let (dir, store) = institution();
    let server = add(&store, sru("Example"));
    let day = |text: &str| text.parse().unwrap();
    let until = "2026-12-23T15:00:00Z".parse().unwrap();
    let heard = |standing, sign, at: &str| {
        ServerCommand::Heard(vec![Heard {
            server,
            health: Health::kept(standing, 3, 1, Some(until)),
            day: day(at),
            sums: DaySums::of(sign, Duration::from_millis(1_500)),
        }])
    };
    let kept = |command| store.change_server(None, command).unwrap();
    let standings = [
        Standing::Asked,
        Standing::Paused {
            why: PauseReason::Failures,
            until,
        },
        Standing::Paused {
            why: PauseReason::Blocked,
            until,
        },
        Standing::Paused {
            why: PauseReason::AskedForLess,
            until,
        },
        Standing::Misconfigured(Misconfigured::NoAddress),
        Standing::Misconfigured(Misconfigured::NotListening),
        Standing::Misconfigured(Misconfigured::Insecure),
    ];
    for standing in standings {
        kept(heard(standing, Sign::Answered, "2026-12-23"));
        let expected = Health::kept(standing, 3, 1, Some(until));
        assert_eq!(
            store.health().unwrap(),
            BTreeMap::from([(server, expected)])
        );
    }
    let by_staff = heard(Standing::Asked, Sign::Answered, "2026-12-23");
    assert_eq!(
        store.change_server(Some(KEEPER), by_staff),
        Err(ServerError::Denied)
    );

    // The sums of a day add up, and those of 90 days before go.
    let sums = || -> Vec<(String, i64, i64, i64)> {
        let db = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
        let mut read = db
            .prepare("SELECT day, answered, blocked, answered_in FROM source_server_days")
            .unwrap();
        let rows = read.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        });
        rows.unwrap().map(Result::unwrap).collect()
    };
    kept(heard(Standing::Asked, Sign::Blocked, "2026-12-23"));
    assert_eq!(sums(), [("2026-12-23".to_owned(), 7, 1, 10_500)]);
    kept(heard(Standing::Asked, Sign::Answered, "2027-03-22"));
    assert_eq!(sums().len(), 2);
    kept(heard(Standing::Asked, Sign::Answered, "2027-03-23"));
    let days: Vec<_> = sums().into_iter().map(|(day, ..)| day).collect();
    assert_eq!(days, ["2027-03-22", "2027-03-23"]);

    // Read back, the latest day comes first; a test that passed adds no search to it.
    let answered = DaySums::of(Sign::Answered, Duration::from_millis(1_500));
    let expected = [day("2027-03-23"), day("2027-03-22")].map(|day| (day, answered));
    kept(ServerCommand::Heard(vec![Heard {
        server,
        health: Health::default(),
        day: day("2027-03-24"),
        sums: DaySums::default(),
    }]));
    assert_eq!(store.days(server).unwrap(), expected);
    assert!(store.days(ServerId(99)).unwrap().is_empty());

    // Changed, the server is asked again; removed, nothing of it stays, and what a search
    // that was under way says of it is lost.
    let edit = ServerCommand::Edit {
        id: server,
        row_version: 1,
        entry: Box::new(sru("Example")),
    };
    change(&store, edit).unwrap();
    assert!(store.health().unwrap().is_empty());
    assert_eq!(sums().len(), 2);
    let remove = ServerCommand::Remove {
        id: server,
        row_version: 2,
    };
    change(&store, remove).unwrap();
    kept(heard(Standing::Asked, Sign::Answered, "2027-03-23"));
    assert!(sums().is_empty() && store.health().unwrap().is_empty());
}

#[test]
fn a_server_moves_among_those_shown_with_it() {
    let (_dir, store) = institution();
    let first = add(&store, sru("First"));
    let authority = ServerEntry {
        records: ServerRecords::Authority,
        ..z3950("Names")
    };
    let authority = ServerEntry {
        access: ServerAccess::Z3950(Z3950Access {
            host: "z.example.org".to_owned(),
            port: 210,
            databases: vec!["names".to_owned()],
            syntax: RecordSyntax::Usmarc,
            charset: RecordCharset::Marc8,
            query: QuerySettings::default(),
        }),
        ..authority
    };
    add(&store, authority);
    add(
        &store,
        ServerEntry {
            state: ServerState::Hidden,
            ..sru("Hidden")
        },
    );
    let last = add(&store, sru("Last"));
    let step = |id, step| change(&store, ServerCommand::Move { id, step }).unwrap();
    step(last, Step::Up);
    assert_eq!(names(&store), ["Last", "Names", "Hidden", "First"]);
    step(last, Step::Up);
    step(first, Step::Down);
    assert_eq!(names(&store), ["Last", "Names", "Hidden", "First"]);
    step(last, Step::Down);
    assert_eq!(names(&store), ["First", "Names", "Hidden", "Last"]);
}

#[test]
fn the_servers_of_the_file_enter_once() {
    let (dir, store) = institution();
    let path = dir.path().join("library.db");
    let enter = |store: &ElzevirStore, entries: Vec<ServerEntry>| match store
        .change_server(None, ServerCommand::EnterFromFile(entries))
    {
        Ok(ServerOutput::Entered(ids)) => ids,
        other => panic!("{other:?}"),
    };
    // A file without servers does not use up the one entry, and is still the list.
    assert!(enter(&store, Vec::new()).is_empty());
    assert_eq!(source_servers_at(&path).unwrap(), None);
    add(&store, sru("Kept"));

    let file = vec![z3950("Kept"), sru("Kept"), sru("New")];
    let entered = enter(&store, file.clone());
    assert_eq!(entered.len(), 2);
    assert_eq!(names(&store), ["Kept", "Kept", "New"]);
    for id in &entered {
        assert_eq!(kinds(&store, *id), ["sources.enter_servers_of_file"]);
    }
    for server in store.servers().unwrap() {
        let (id, row_version) = (server.id, server.row_version);
        change(&store, ServerCommand::Remove { id, row_version }).unwrap();
    }
    store.shutdown().unwrap();

    // A second start adds none, even after the library removed them all.
    let store = open(&dir);
    assert!(enter(&store, file).is_empty());
    assert!(names(&store).is_empty());
    assert_eq!(source_servers_at(&path).unwrap(), Some(Vec::new()));
}

#[test]
fn the_servers_of_koha_enter_after_the_listed_and_never_twice() {
    let (_dir, store) = institution();
    let at = |mut entry: ServerEntry, host: &str| {
        match &mut entry.access {
            ServerAccess::Sru(access) => access.url = format!("https://{host}/catalog"),
            ServerAccess::Z3950(access) => host.clone_into(&mut access.host),
        }
        entry
    };
    add(&store, sru("Kept"));
    let koha = || {
        ServerCommand::MigrateKoha(vec![
            at(z3950("Kept"), "a.example.org"),
            at(sru("Kept"), "b.example.org"),
            at(sru("Kept"), "c.example.org"),
            // The one already listed, by another name.
            sru("Another name"),
        ])
    };
    let bring = |store: &ElzevirStore| match store.change_server(None, koha()) {
        Ok(ServerOutput::Brought(brought)) => brought,
        other => panic!("{other:?}"),
    };
    let brought = bring(&store);
    assert_eq!(names(&store), ["Kept", "Kept", "Kept (2)", "Kept (3)"]);
    assert_eq!(brought.listed, ["Another name"]);
    let kept = || "Kept".to_owned();
    assert_eq!(
        brought.renamed,
        [
            (kept(), "Kept (2)".to_owned()),
            (kept(), "Kept (3)".to_owned())
        ]
    );
    for id in &brought.entered {
        assert_eq!(kinds(&store, *id), ["sources.migrate_koha_servers"]);
    }
    let again = bring(&store);
    assert_eq!((again.entered.len(), again.listed.len()), (0, 4));
    assert_eq!(names(&store).len(), 4);
    // Only the installation brings them.
    assert_eq!(change(&store, koha()), Err(ServerError::Denied));
}

#[test]
fn whoever_kept_the_catalog_policy_keeps_the_list_after_the_migration() {
    let (dir, store) = institution();
    store.shutdown().unwrap();
    let path = dir.path().join("library.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "DROP TABLE source_server_entry; DROP TABLE source_server_marks;
         DROP TABLE source_server_fields; DROP TABLE source_server_logins;
         DROP TABLE source_servers;
         DELETE FROM staff_permissions WHERE permission = 'catalog_servers';
         INSERT INTO staff_permissions VALUES (2, 'catalog_policy');
         INSERT INTO staff_profiles (id, name) VALUES (9, 'Settings');
         INSERT INTO staff_profile_permissions VALUES (9, 'catalog_policy');",
    )
    .unwrap();
    // The migration before the list's, whatever came after it.
    db.pragma_update(None, "user_version", 266).unwrap();
    // A database of the version before has no list, and the command line says so.
    assert_eq!(source_servers_at(&path).unwrap(), None);
    drop(db);
    open(&dir).shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let held = |sql: &str| -> Vec<i64> {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        held("SELECT staff_id FROM staff_permissions WHERE permission = 'catalog_servers'"),
        [2]
    );
    assert_eq!(
        held(
            "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'catalog_servers'"
        ),
        [9]
    );
}

#[test]
fn an_imported_server_is_never_in_use_and_needs_who_keeps_the_list() {
    let (_dir, store) = institution();
    let kept = add(&store, sru("Kept"));
    let mut asked = z3950("Asked");
    asked.state = ServerState::InUse;
    let import = ServerCommand::Import(vec![sru("The same by another name"), asked]);
    let Ok(ServerOutput::Brought(brought)) = change(&store, import.clone()) else {
        panic!("the import is refused");
    };
    assert_eq!((brought.entered.len(), brought.in_use), (1, 0));
    let servers = store.servers().unwrap();
    let entered = servers.iter().find(|server| server.id != kept).unwrap();
    assert_eq!(entered.entry.state, ServerState::Listed);
    assert_eq!(kinds(&store, entered.id), ["sources.import_servers"]);
    // A file that breaks a rule brings nothing at all.
    let mut nameless = z3950("");
    if let ServerAccess::Z3950(access) = &mut nameless.access {
        "other.example.org".clone_into(&mut access.host);
    }
    let mut other = z3950("Other");
    if let ServerAccess::Z3950(access) = &mut other.access {
        "another.example.org".clone_into(&mut access.host);
    }
    let broken = ServerCommand::Import(vec![other, nameless]);
    refusal(change(&store, broken));
    assert_eq!(store.servers().unwrap().len(), 2);
    for actor in [None, Some(CATALOGER)] {
        assert_eq!(
            store.change_server(actor, import.clone()),
            Err(ServerError::Denied)
        );
    }
}
