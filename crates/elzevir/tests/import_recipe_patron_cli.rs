// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI rehearses a recipe's patron member, reviews its pages and writes
//! them on approval (spec `import-recipe.md`, "Writing patrons", points 7 to
//! 11). Every patron here is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elzevir_app::import::recipe::Engine;
use elzevir_app::patrons::{PatronDesk, PatronQuery};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::{Value, json};

/// Every permission Staff requires to inventory mixed sources.
const MIXED: [&str; 4] = ["staff_interface", "cataloguing", "patrons", "circulation"];
/// What an operator of a set captured for patrons holds.
const PATRONS: [&str; 2] = ["staff_interface", "patrons"];
/// A cataloguer without the patrons permission.
const CATALOGUER: [&str; 2] = ["staff_interface", "cataloguing"];

/// Fictional patrons: a blank row, and a category the library does not have.
const READERS: &str = "matricula,cartao,nome,cpf,tipo\n\
001,C-100,Lima Ficticia,111.444.777-35,A\n\
002,C-101,Souza Inventada,,I\n\
,,,,\n\
003,C-102,Prado Exemplo,,Z\n";
/// The same patrons without the blank row: on a mixed set every member's
/// key is checked, and a blank key makes the recipe not offerable.
const MIXED_READERS: &str = "matricula,cartao,nome,cpf,tipo\n\
001,C-100,Lima Ficticia,111.444.777-35,A\n\
002,C-101,Souza Inventada,,I\n\
003,C-102,Prado Exemplo,,Z\n";
/// Fictional titles.
const TITLES: &str = "id,titulo\n1,Dom Casmurro\n2,Iracema\n";

fn command(data: &Path, operator: &str, step: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", operator]);
    command
}

fn success(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn refusal(output: &Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "{output:?}"
    );
}

/// A library with one branch, two categories and its staff accounts.
fn library(data: &Path) {
    drop(
        ElzevirStore::open(
            &data.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches(id,name) VALUES(1,'Biblioteca');
         INSERT INTO patron_categories(id,name,enrolment_months) VALUES(2,'Leitor',12),(3,'Infantil',12);",
    )
    .unwrap();
    for (id, permissions) in [(7, &MIXED[..]), (6, &PATRONS[..]), (8, &CATALOGUER[..])] {
        db.execute(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?1, ?2, 'x')",
            rusqlite::params![id, format!("cli-{id}")],
        )
        .unwrap();
        for permission in permissions {
            db.execute(
                "INSERT INTO staff_permissions VALUES (?1, ?2)",
                rusqlite::params![id, permission],
            )
            .unwrap();
        }
    }
}

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header, "trim": true}))
        .collect()
}

fn targets(targets: &[&str]) -> Value {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| json!({"position": index + 1, "target": target}))
        .collect()
}

/// Stages `files`, captured for patrons when `class` is given; returns the
/// batch id and each member's digest, by file name.
fn stage(data: &Path, operator: &str, class: Option<&str>, files: &[&Path]) -> (String, Value) {
    let mut stage = command(data, operator, "stage-set");
    stage.args(["--origin", "biblioteca-ficticia"]);
    if let Some(class) = class {
        stage.args(["--class", class]);
    }
    let output = stage.args(files).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let batch = text.split_whitespace().nth(1).unwrap().to_owned();
    let manifest: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    (batch, manifest)
}

fn digest(manifest: &Value, name: &str) -> Value {
    manifest
        .pointer("/members")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .find(|member| {
            member
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.ends_with(name))
        })
        .and_then(|member| member.get("sha256").cloned())
        .unwrap()
}

/// The patron member and its mapping, as member `number` of a recipe.
fn patrons(manifest: &Value, number: usize) -> (Value, Value) {
    let member = json!({
        "sha256": digest(manifest, "leitores.csv"),
        "reader": "columns-csv",
        "columns": columns(&["matricula", "cartao", "nome", "cpf", "tipo"]),
        "primary_key": [1]
    });
    let mapping = json!({
        "member": number,
        "agency": "cadastro-ficticio",
        "branch": 1,
        "category": {"column": 5, "map": {"A": 2, "I": 3, "Z": 9}},
        "enrolled": "2026-01-01",
        "columns": targets(&["ignore", "cardnumber", "surname", "cpf", "category"])
    });
    (member, mapping)
}

fn save(sources: &Path, recipe: &Value) -> PathBuf {
    let path = sources.join("recipe.json");
    fs::write(&path, serde_json::to_vec(recipe).unwrap()).unwrap();
    path
}

/// A set `operator` captured for patrons and its recipe with patrons only.
fn patron_set(data: &Path, operator: &str, sources: &Path) -> (String, PathBuf) {
    let readers = sources.join("leitores.csv");
    fs::write(&readers, READERS).unwrap();
    let (batch, manifest) = stage(data, operator, Some("patrons"), &[&readers]);
    let (member, mapping) = patrons(&manifest, 1);
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": Engine::current(),
        "source": {"members": [member]},
        "mapping": {"patrons": mapping}
    });
    (batch, save(sources, &recipe))
}

/// A mixed set of titles and patrons and its version 4 recipe.
fn mixed_set(data: &Path, sources: &Path) -> (String, PathBuf) {
    let titles = sources.join("obras.csv");
    let readers = sources.join("leitores.csv");
    fs::write(&titles, TITLES).unwrap();
    fs::write(&readers, MIXED_READERS).unwrap();
    let (batch, manifest) = stage(data, "7", None, &[&titles, &readers]);
    let (member, mapping) = patrons(&manifest, 2);
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": Engine::current(),
        "source": {"members": [
            {
                "sha256": digest(&manifest, "obras.csv"),
                "reader": "columns-csv",
                "columns": columns(&["id", "titulo"]),
                "primary_key": [1]
            },
            member
        ]},
        "mapping": {
            "subject": 1,
            "columns": targets(&["ignore", "Work.title"]),
            "patrons": mapping
        }
    });
    (batch, save(sources, &recipe))
}

fn recipe(data: &Path, operator: &str, batch: &str, recipe: &Path, extra: &[&str]) -> Output {
    command(data, operator, "recipe")
        .args(extra)
        .args([batch, "1"])
        .arg(recipe)
        .output()
        .unwrap()
}

fn count(data: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn cli_rehearses_reviews_then_writes_a_patron_page() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, path) = patron_set(data, "6", sources.path());

    let rehearsal = success(&recipe(data, "6", &batch, &path, &[]));
    assert_eq!(rehearsal["report"]["offerable"], true);
    assert_eq!(rehearsal["report"]["rehearsal"]["patrons"]["rows"], 4);
    assert_eq!(rehearsal["report"]["rehearsal"]["patrons"]["blank"], 1);

    let review = success(&recipe(data, "6", &batch, &path, &["--write", "--patrons"]));
    assert_eq!(
        review["review"]["counts"],
        json!({"blank": 1, "new": 2, "matched": 0, "differs": 0, "refused": 1})
    );
    assert_eq!(
        review["review"]["refused"],
        json!([{"row": 5, "reason": "category"}])
    );
    assert!(review.get("created").is_none());
    // The review names no patron.
    let printed = review.to_string();
    assert!(!printed.contains("Ficticia") && !printed.contains("C-100"));
    let stamp = review["stamp"].as_str().unwrap().to_owned();

    // A stamp the review did not print confirms nothing.
    refusal(
        &recipe(data, "6", &batch, &path, &["--write", "--approve", "0000"]),
        "review changed",
    );
    // A recipe with patrons only writes patrons without `--patrons` too,
    // and the refused row does not hold the page back.
    let written = success(&recipe(
        data,
        "6",
        &batch,
        &path,
        &["--write", "--approve", &stamp],
    ));
    assert_eq!(written["created"], 2);
    assert_eq!(count(data, "SELECT count(*) FROM patrons"), 2);
    assert_eq!(
        count(
            data,
            "SELECT count(*) FROM patron_origins WHERE origin='biblioteca-ficticia' AND agency='cadastro-ficticio'"
        ),
        2
    );
    assert_eq!(
        count(
            data,
            "SELECT actor FROM audit_log WHERE kind = 'recipe.import_patrons'"
        ),
        6
    );

    // Every row is written, so there is no next page to review.
    refusal(
        &recipe(data, "6", &batch, &path, &["--write"]),
        "every patron page is already written",
    );

    // The staff patron search finds a written patron by card number and CPF.
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let found = store.search(&PatronQuery::parse("C-100").unwrap()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].surname, "Lima Ficticia");
    let by_cpf = store
        .search(&PatronQuery::parse("111.444.777-35").unwrap())
        .unwrap();
    assert_eq!(by_cpf.len(), 1);
    store.shutdown().unwrap();
}

#[test]
fn cli_refuses_patron_pages_to_a_cataloguer_and_catalog_options() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    // Sets are private to the operator who staged them, so the cataloguer
    // stages one; it is refused before the patron member is read.
    let (theirs, path) = patron_set(data, "8", sources.path());
    refusal(
        &recipe(data, "8", &theirs, &path, &[]),
        "inaccessible batch",
    );
    refusal(
        &recipe(data, "8", &theirs, &path, &["--write"]),
        "inaccessible batch",
    );
    let (batch, path) = patron_set(data, "6", sources.path());
    refusal(
        &recipe(data, "6", &batch, &path, &["--write", "--match", "isbn"]),
        "patron pages take no catalog matching option",
    );
    assert_eq!(count(data, "SELECT count(*) FROM patrons"), 0);
}

#[test]
fn a_mixed_set_writes_its_patrons_after_its_catalog_pages() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, path) = mixed_set(data, sources.path());

    let patron_page = ["--write", "--patrons"];
    refusal(
        &recipe(data, "7", &batch, &path, &patron_page),
        "write the catalog pages before the patron pages",
    );
    // An operator with the patrons permission only has no access to a
    // mixed set.
    refusal(
        &recipe(data, "6", &batch, &path, &patron_page),
        "inaccessible batch",
    );

    let catalog = success(&recipe(data, "7", &batch, &path, &["--write"]));
    let stamp = catalog["stamp"].as_str().unwrap().to_owned();
    success(&recipe(
        data,
        "7",
        &batch,
        &path,
        &["--write", "--approve", &stamp],
    ));

    let review = success(&recipe(data, "7", &batch, &path, &patron_page));
    assert_eq!(review["review"]["counts"]["new"], 2);
    // A catalog stamp does not confirm a patron page.
    refusal(
        &recipe(
            data,
            "7",
            &batch,
            &path,
            &["--write", "--patrons", "--approve", &stamp],
        ),
        "review changed",
    );
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    let written = success(&recipe(
        data,
        "7",
        &batch,
        &path,
        &["--write", "--patrons", "--approve", &stamp],
    ));
    assert_eq!(written["created"], 2);
    assert_eq!(count(data, "SELECT count(*) FROM patrons"), 2);
    assert_eq!(count(data, "SELECT count(*) FROM works"), 2);
}
