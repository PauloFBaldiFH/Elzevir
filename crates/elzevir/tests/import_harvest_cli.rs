// SPDX-License-Identifier: GPL-3.0-or-later
//! From another repository to the catalog on the command line, by OAI-PMH
//! (docs/specs/catalog/oai-harvesting.md, section 1). Every record is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

#[expect(dead_code, reason = "only the server that answers is needed here")]
mod sru_stand_in;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use sru_stand_in::sru;

const ANSWER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<OAI-PMH xmlns="http://www.openarchives.org/OAI/2.0/"><ListRecords>
<record><header><identifier>oai:repositorio:1</identifier></header><metadata>
<oai_dc:dc xmlns:oai_dc="http://www.openarchives.org/OAI/2.0/oai_dc/"
 xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:title>Memória da vila inventada</dc:title><dc:creator>Fictícia, Autora</dc:creator>
<dc:subject>Memória</dc:subject><dc:language>pt_BR</dc:language>
<dc:identifier>https://repositorio.example/1</dc:identifier></oai_dc:dc></metadata></record>
<record><header status="deleted"><identifier>oai:repositorio:2</identifier></header></record>
</ListRecords></OAI-PMH>"#;

fn run(data: &Path, step: &str, rest: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", "7"])
        .args(rest)
        .output()
        .unwrap()
}

/// Harvests `address`, previews the batch and confirms it: what the harvest told.
fn harvest_and_confirm(data: &Path, address: &str) -> String {
    let harvested = run(
        data,
        "harvest",
        &["--own-network", "--format", "oai_dc", address],
    );
    assert!(harvested.status.success(), "{harvested:?}");
    let printed = String::from_utf8(harvested.stdout).unwrap();
    let mut words = printed.split_whitespace();
    let (batch, revision) = (words.nth(1).unwrap(), words.nth(1).unwrap());
    let previewed = run(data, "preview", &[batch]);
    assert!(previewed.status.success(), "{previewed:?}");
    let confirmed = run(data, "confirm", &[batch, revision]);
    assert!(confirmed.status.success(), "{confirmed:?}");
    String::from_utf8(harvested.stderr).unwrap()
}

/// Items 3 to 5: what comes goes through the import, and a second harvest of the same
/// repository finds what the first brought, without an ISBN.
#[test]
fn a_repository_reaches_the_catalog_once() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler);
    store.unwrap().shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7,'sete','x');
         INSERT INTO staff_permissions VALUES (7,'staff_interface'),(7,'cataloguing');",
    )
    .unwrap();
    let address = sru(ANSWER.to_owned());
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    };

    let told = harvest_and_confirm(&data, &address);
    assert!(told.contains("1 records in 1 pages; 1 left out"), "{told}");
    assert!(told.contains("oai:repositorio:2: deleted in the repository"));
    assert_eq!((count("instances"), count("contributions")), (1, 1));

    harvest_and_confirm(&data, &address);
    assert_eq!(count("instances"), 1);
}

/// Item 9: without the option, an address inside the network is not asked.
#[test]
fn an_address_of_the_own_network_needs_the_option() {
    let root = tempfile::tempdir().unwrap();
    let address = sru(ANSWER.to_owned());
    let refused = run(root.path(), "harvest", &[&address]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(error.contains("inside a private network"), "{error}");
}
