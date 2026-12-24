// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI reviews and confirms the pages a recipe writes (spec
//! `import-recipe.md`, Writing a recipe, point 8), and what they write is
//! found by search (point 10).
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::import::recipe::Engine;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::{Value, json};

/// Every permission Staff requires to inventory mixed sources.
const MIXED: [&str; 4] = [
    "staff_interface",
    "cataloguing",
    "edit_patrons",
    "operate_desk",
];

/// Fictional catalog rows; the second has no ISBN.
const MEMBER: &str = "id,titulo,isbn\n1,Dom Casmurro,9780306406157\n2,Iracema,\n";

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

fn staff_account(data: &Path, id: i64, permissions: &[&str]) {
    drop(
        ElzevirStore::open(
            &data.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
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

/// Stages the member and writes a complete recipe for it; returns the
/// batch id and the recipe path.
fn staged(data: &Path, sources: &Path) -> (String, std::path::PathBuf) {
    staged_member(data, sources, MEMBER, "Instance.catalog.isbn")
}

/// As [`staged`], for a member with the same three columns whose third
/// column maps to `third`.
fn staged_member(
    data: &Path,
    sources: &Path,
    rows: &str,
    third: &str,
) -> (String, std::path::PathBuf) {
    let member = sources.join("obras.csv");
    fs::write(&member, rows).unwrap();
    let header: Vec<&str> = rows.lines().next().unwrap().split(',').collect();
    let [key, title, identifier]: [&str; 3] = header.try_into().unwrap();
    let output = command(data, "7", "stage-set")
        .args(["--origin", "library"])
        .arg(&member)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let batch = text.split_whitespace().nth(1).unwrap().to_owned();
    let manifest: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": manifest.pointer("/members/0/sha256"),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": key},
                {"position": 2, "header": title},
                {"position": 3, "header": identifier}
            ],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "preserve"},
            {"position": 2, "target": "Work.title"},
            {"position": 3, "target": third}
        ]}
    });
    let path = sources.join("recipe.json");
    fs::write(&path, serde_json::to_vec(&recipe).unwrap()).unwrap();
    (batch, path)
}

fn write(data: &Path, operator: &str, batch: &str, recipe: &Path, extra: &[&str]) -> Output {
    command(data, operator, "recipe")
        .arg("--write")
        .args(extra)
        .args([batch, "1"])
        .arg(recipe)
        .output()
        .unwrap()
}

#[test]
fn cli_reviews_then_confirms_a_recipe_page() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    staff_account(data, 7, &MIXED);
    let (batch, recipe) = staged(data, sources.path());

    let review = success(&write(data, "7", &batch, &recipe, &[]));
    assert_eq!(review["review"]["counts"]["new"], 2);
    assert_eq!(review["review"]["counts"]["preserved_columns"], 1);
    assert_eq!(review["review"]["page"]["total"], 2);
    assert_eq!(review["review"]["choice"]["rule"], "isbn");
    assert!(review.get("written").is_none());
    let stamp = review["stamp"].as_str().unwrap().to_owned();

    // A stamp the review did not print confirms nothing.
    refusal(
        &write(data, "7", &batch, &recipe, &["--approve", "0000"]),
        "review changed",
    );
    // Another matching choice is another page.
    refusal(
        &write(
            data,
            "7",
            &batch,
            &recipe,
            &["--match", "none", "--approve", &stamp],
        ),
        "review changed",
    );

    let written = success(&write(data, "7", &batch, &recipe, &["--approve", &stamp]));
    assert_eq!(written["written"], json!({"created": 2, "bound": 2}));
    assert_eq!(written["review"]["page"]["committed"], 2);

    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let identities: i64 = db
        .query_row(
            "SELECT count(*) FROM import_identities WHERE system = 'tabular.key'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(identities, 2);
    let actor: i64 = db
        .query_row(
            "SELECT actor FROM audit_log WHERE kind = 'recipe.import'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(actor, 7);

    // Every row is written, so there is no next page to review.
    refusal(&write(data, "7", &batch, &recipe, &[]), "outside");
}

#[test]
fn cli_refuses_recipe_writing_without_source_access() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    staff_account(data, 7, &MIXED);
    staff_account(data, 8, &["staff_interface", "cataloguing"]);
    let (batch, recipe) = staged(data, sources.path());
    refusal(
        &write(data, "8", &batch, &recipe, &[]),
        "inaccessible batch",
    );
}

#[test]
fn written_records_are_found_by_title_and_by_isbn() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    staff_account(data, 7, &MIXED);
    let (batch, recipe) = staged(data, sources.path());
    let review = success(&write(data, "7", &batch, &recipe, &[]));
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    success(&write(data, "7", &batch, &recipe, &["--approve", &stamp]));

    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: std::num::NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let found = |text: &str| {
        index
            .search(&SearchQuery::words(text), SearchScope::Staff, 0, 5)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| (hit.instance, hit.title))
            .collect::<Vec<_>>()
    };
    let casmurro = found("Dom Casmurro");
    assert_eq!(casmurro.len(), 1);
    assert_eq!(casmurro[0].1, "Dom Casmurro");
    let iracema = found("iracema");
    assert_eq!(iracema.len(), 1);
    assert_ne!(iracema[0].0, casmurro[0].0);
    // The ISBN finds the same record, with or without hyphens.
    assert_eq!(found("9780306406157"), casmurro);
    assert_eq!(found("978-0-306-40615-7"), casmurro);
    store.shutdown().unwrap();
}

#[test]
fn an_ismn_is_written_as_given_and_found_by_that_spelling() {
    // A valid ISMN in its old form and a failing check digit: both are
    // stored as the source gives them (Paulo, 2026-12-18).
    written_as_given(
        "id,titulo,ismn\n1,Sonatina,M-060-11561-5\n2,Estudo,979-0-060-11561-4\n",
        "Instance.catalog.ismn",
        7,
        &[
            ("979-0-060-11561-4", "Estudo"),
            ("M-060-11561-5", "Sonatina"),
        ],
    );
}

#[test]
fn an_lccn_is_written_as_given_and_found_by_that_spelling() {
    // A hyphenated LCCN and one with a revision note: both are stored as
    // the source gives them (Paulo, 2026-12-18).
    written_as_given(
        "id,titulo,lccn\n1,Sonatina,79-12345\n2,Estudo,63-2345//r86\n",
        "Instance.catalog.lccn",
        3,
        &[("63-2345//r86", "Estudo"), ("79-12345", "Sonatina")],
    );
}

#[test]
fn an_ean_is_written_as_given_and_found_by_that_spelling() {
    // An EAN-13 and one written with spaces: both are stored as the
    // source gives them (Paulo, 2026-12-18).
    written_as_given(
        "id,titulo,ean\n1,Caderno,4006381333931\n2,Agenda,7891 2345 67895\n",
        "Instance.catalog.ean",
        4,
        &[("4006381333931", "Caderno"), ("7891 2345 67895", "Agenda")],
    );
}

#[test]
fn an_oclc_number_is_written_as_given_and_found_by_that_spelling() {
    // A prefixed OCLC number and a bare one: both are stored as the source
    // gives them, under their own kind (Paulo, 2026-12-18).
    written_as_given(
        "id,titulo,oclc\n1,Atlas,(OCoLC)ocm00012345\n2,Mapa,67890\n",
        "Instance.catalog.oclc",
        8,
        &[("(OCoLC)ocm00012345", "Atlas"), ("67890", "Mapa")],
    );
}

/// Write two rows to an identifier destination that stores values as
/// given, then check the stored spellings (`expected` in value order) and
/// that search finds each title by its spelling. The scheme is never a
/// matching rule.
fn written_as_given(rows: &str, target: &str, kind: i64, expected: &[(&str, &str)]) {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    staff_account(data, 7, &MIXED);
    let (batch, recipe) = staged_member(data, sources.path(), rows, target);
    let review = success(&write(data, "7", &batch, &recipe, &[]));
    assert_eq!(review.pointer("/review/counts/new"), Some(&json!(2)));
    assert_eq!(review.pointer("/review/choice/rule"), Some(&Value::Null));
    let stamp = review.pointer("/stamp").and_then(Value::as_str).unwrap();
    success(&write(data, "7", &batch, &recipe, &["--approve", stamp]));

    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let stored: Vec<String> = db
        .prepare("SELECT value FROM instance_identifiers WHERE kind = ?1 ORDER BY value")
        .unwrap()
        .query_map([kind], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let spellings: Vec<&str> = expected.iter().map(|(value, _)| *value).collect();
    assert_eq!(stored, spellings);

    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: std::num::NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    for (value, title) in expected {
        let titles: Vec<String> = index
            .search(&SearchQuery::words(value), SearchScope::Staff, 0, 5)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.title)
            .collect();
        assert_eq!(titles, [*title], "{value}");
    }
    store.shutdown().unwrap();
}

/// The rehearsal of `recipe` with these `--clean` options.
fn rehearse(data: &Path, batch: &str, recipe: &Path, clean: &[&str]) -> Output {
    let mut run = command(data, "7", "recipe");
    for edit in clean {
        run.args(["--clean", edit]);
    }
    run.args([batch, "1"]).arg(recipe).output().unwrap()
}

#[test]
fn a_cleaning_step_is_declared_diagnosed_and_written() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let sources = root.path().join("sources");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&sources).unwrap();
    staff_account(&data, 7, &MIXED);
    let rows = "id,titulo,isbn\n1,Dom Casmurro,978.0.306.40615.7\n2,Iracema,\n";
    let (batch, recipe) = staged_member(&data, &sources, rows, "Instance.catalog.isbn");

    let plain = success(&rehearse(&data, &batch, &recipe, &[]));
    let isbn = |review: &Value| {
        review
            .pointer("/report/rehearsal/columns")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .find(|column| column["position"] == 3)
            .cloned()
            .unwrap()
    };
    assert_eq!(plain.pointer("/report/offerable"), Some(&json!(false)));
    assert_eq!(isbn(&plain)["refused"], json!({"count": 1, "first": 2}));
    assert_eq!(
        isbn(&plain)["steps"],
        json!([{"step": "identifier", "refused": 0}])
    );

    for (edit, message) in [
        ("1:3=upper", "a step is one of"),
        ("1:9=trim", "no such column"),
        ("1:3=date-dmy", "does not fit"),
        ("3=trim", "MEMBER:COLUMN=STEP"),
    ] {
        refusal(&rehearse(&data, &batch, &recipe, &[edit]), message);
    }

    let cleaned = success(&rehearse(&data, &batch, &recipe, &["1:3=identifier"]));
    assert_eq!(cleaned.pointer("/report/offerable"), Some(&json!(true)));
    assert_eq!(isbn(&cleaned)["cleaned"], json!({"count": 1, "first": 2}));
    assert_eq!(
        isbn(&cleaned)["refused_before"],
        json!({"count": 1, "first": 2})
    );

    // The printed recipe is what the write takes; `--clean` is not.
    let edited = sources.join("cleaned.json");
    fs::write(
        &edited,
        serde_json::to_vec(cleaned.pointer("/report/recipe").unwrap()).unwrap(),
    )
    .unwrap();
    let both = write(&data, "7", &batch, &edited, &["--clean", "1:3=none"]);
    assert_eq!(both.status.code(), Some(2), "{both:?}");
    let review = success(&write(&data, "7", &batch, &edited, &[]));
    let stamp = review.pointer("/stamp").and_then(Value::as_str).unwrap();
    success(&write(&data, "7", &batch, &edited, &["--approve", stamp]));
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let stored: String = db
        .query_row("SELECT value FROM instance_identifiers", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(stored, "9780306406157");
}
