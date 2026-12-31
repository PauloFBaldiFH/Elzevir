// SPDX-License-Identifier: GPL-3.0-or-later
//! A search that cannot be trusted never stops the server, and is made again by itself
//! (docs/specs/catalog/search.md, items 11 to 11c).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::creating::new_record;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FOLDERS: [&str; 7] = [
    "",
    "lone_works",
    "authorities",
    "subscriptions",
    "acquisitions",
    "pages",
    "loose_titles",
];

/// A library with somebody who may see its health, and the Works of `titles`.
fn library(data: &Path, titles: &[&str]) {
    std::fs::write(data.join("elzevir.toml"), "[covers]\nsources = []\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let write = |command| store.submit(command).unwrap().wait().unwrap();
    write(WriteCommand::Staff(StaffCommand::Create {
        login: "ana".to_owned(),
        password_hash: hash_password(PASSWORD).unwrap(),
        permissions: [Permission::StaffInterface, Permission::Tasks].into(),
    }));
    for title in titles {
        add(&store, title);
    }
    store.shutdown().unwrap();
}

fn add(store: &ElzevirStore, title: &str) {
    let record = new_record(vec![WorkChange::Title(title.to_owned())], vec![]).unwrap();
    let command = WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record)));
    store.submit(command).unwrap().wait().unwrap();
}

fn database(data: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(data.join("elzevir.db")).unwrap()
}

/// The page of the health, once it says `said`.
fn health(address: SocketAddr, said: &str) -> String {
    health_of(address, &sign_in(address, "ana", PASSWORD).0, said)
}

/// The same, in a session already open.
fn health_of(address: SocketAddr, session: &str, said: &str) -> String {
    let headers = format!("{session}Accept: text/html\r\n");
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = request(address, "GET", "/equipe/admin/saude", &headers, "");
        if page.contains(said) {
            return page;
        }
        assert!(Instant::now() < deadline, "{said}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn finds(address: SocketAddr, word: &str) -> bool {
    let page = request(address, "GET", &format!("/search?q={word}"), "", "");
    page.contains(&format!("Livro {word}"))
}

/// Waits until the public search finds the book of `word`.
fn comes_up(address: SocketAddr, word: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !finds(address, word) {
        assert!(Instant::now() < deadline, "{word}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The lines of the server's log about `event`.
fn logged(data: &Path, event: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for file in std::fs::read_dir(data.join("logs")).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let of_it = |line: &&str| line.contains(&format!("\"event\":\"{event}\""));
        lines.extend(text.lines().filter(of_it).map(str::to_owned));
    }
    lines
}

const DAMAGED: &str = "the files of this search were damaged when the server started";
const AHEAD: &str = "this search had changes the database does not have";

#[test]
fn seven_damaged_indexes_are_made_again_and_the_server_starts() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data, &["Livro casmurro"]);
    {
        let (_server, address) = start(data);
        let page = health(address, "Records: 1, all of them.");
        assert!(finds(address, "casmurro"));
        assert!(!page.contains(DAMAGED), "{page}");
    }
    for folder in FOLDERS {
        std::fs::write(data.join("index").join(folder).join("meta.json"), "").unwrap();
    }
    {
        let (_server, address) = start(data);
        let page = health(address, "Records: 1, all of them.");
        assert!(finds(address, "casmurro"));
        assert_eq!(page.matches(DAMAGED).count(), 7, "{page}");
        assert_eq!(logged(data, "index.remade").len(), 7);
        // What was damaged is kept, for whoever looks for the cause.
        assert!(data.join("index/damaged/records/meta.json").exists());
        assert!(data.join("index/damaged/pages/meta.json").exists());
    }
    // Said once: the next start has nothing to repair.
    let (_server, address) = start(data);
    let page = health(address, "Records: 1, all of them.");
    assert!(!page.contains(DAMAGED), "{page}");
    assert_eq!(logged(data, "index.remade").len(), 7);
}

/// The power went out: the index was on the disk and the last changes of the database were
/// not. The next change took the number of the lost one, and the search passed it over.
#[test]
fn an_index_ahead_of_the_database_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data, &["Livro casmurro"]);
    let before = tempfile::tempdir().unwrap();
    std::fs::copy(data.join("elzevir.db"), before.path().join("kept.db")).unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    add(&store, "Livro perdido");
    store.shutdown().unwrap();
    {
        let (_server, address) = start(data);
        health(address, "Records: 2, all of them.");
        assert!(finds(address, "perdido"));
    }
    for file in ["elzevir.db-wal", "elzevir.db-shm"] {
        // Left only when the server did not close the database.
        std::fs::remove_file(data.join(file)).ok();
    }
    std::fs::copy(before.path().join("kept.db"), data.join("elzevir.db")).unwrap();
    let (_server, address) = start(data);
    let page = health(address, "Records: 1, all of them.");
    assert!(page.contains(AHEAD), "{page}");
    assert!(finds(address, "casmurro"));
    assert!(!finds(address, "perdido"));
    let said = logged(data, "index.remade");
    assert!(said.iter().all(|line| line.contains("\"cause\":\"ahead\"")));
    assert!(!data.join("index/damaged").exists());
}

#[test]
fn a_record_that_cannot_be_read_is_named_and_the_others_go_in() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data, &["Livro casmurro", "Livro iracema"]);
    // The number is in the index, and on the page, a moment before its line is in the log.
    let named = |times: usize| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while logged(data, "indexer.record_unread").len() < times {
            assert!(Instant::now() < deadline, "{times}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    {
        let (_server, address) = start(data);
        health(address, "Records: 2, all of them.");
        // Opened before the damage: the list of the staff's first page fails with it.
        let (session, _) = sign_in(address, "ana", PASSWORD);
        // Text that is not text, and both records with a change on its way.
        database(data)
            .execute_batch(
                "UPDATE instances SET title = CAST(x'4cff' AS TEXT) WHERE id = 1;
                 UPDATE instances SET title = 'Livro sertanejo' WHERE id = 2;
                 INSERT INTO effect_outbox (audit_seq, kind, payload)
                 SELECT max(audit_seq), kind, json_object('instance', 1) FROM effect_outbox
                 WHERE kind = 'catalog.reindex_instance';
                 INSERT INTO effect_outbox (audit_seq, kind, payload)
                 SELECT max(audit_seq), kind, json_object('instance', 2) FROM effect_outbox
                 WHERE kind = 'catalog.reindex_instance';",
            )
            .unwrap();
        health_of(address, &session, "Numbers: 1.");
        comes_up(address, "sertanejo");
        named(1);
        assert_eq!(logged(data, "indexer.record_unread").len(), 1);
        assert!(logged(data, "indexer.failed").is_empty());
    }
    // Known after a new start too: the index keeps the number with its position. The
    // sign-in of these tests goes through the first page of the staff, so this reads the log.
    {
        let (_server, address) = start(data);
        named(2);
        comes_up(address, "sertanejo");
    }
    // Made again from nothing, the index has the other record.
    std::fs::remove_dir_all(data.join("index")).unwrap();
    let (_server, address) = start(data);
    named(3);
    comes_up(address, "sertanejo");
    assert!(logged(data, "indexer.failed").is_empty());
}
