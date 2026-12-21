// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI writes titles with the copies an item member lists for them, in
//! any order, through the index of copies beside the batch (spec
//! `import-recipe.md`, Writing items, points 4 to 8).
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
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

/// Fictional titles.
const TITLES: &str = "id,titulo\n1,Dom Casmurro\n2,Iracema\n3,Senhora\n";
/// Fictional copies, out of title order; the third title has none.
const COPIES: &str = "tombo,obra,barcode,casa,acervo,politica,estante\n\
T1,2,B-201,Central,Central,Normal,E2\n\
T2,1,B-101,Central,Central,Normal,E1\n\
T3,2,B-202,Central,Central,Normal,E2\n";

fn command(data: &Path, step: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", "7"]);
    command
}

fn success(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A catalog with the branch and policy the copies name, and an operator.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for command in [
        CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        },
        CatalogCommand::CreatePolicy {
            name: "Normal".to_owned(),
        },
    ] {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'cli-7', 'x')",
        [],
    )
    .unwrap();
    for permission in MIXED {
        db.execute("INSERT INTO staff_permissions VALUES (7, ?1)", [permission])
            .unwrap();
    }
}

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header}))
        .collect()
}

fn targets(targets: &[&str]) -> Value {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| json!({"position": index + 1, "target": target}))
        .collect()
}

/// Stages both members and writes a complete recipe for them; returns the
/// batch id and the recipe path.
fn staged(data: &Path, sources: &Path, copies_csv: &str) -> (String, PathBuf) {
    staged_with(data, sources, TITLES, copies_csv, None)
}

/// [`staged`] with other titles and, when given, an `orphans` confirmation
/// on the copies' reference to the titles.
fn staged_with(
    data: &Path,
    sources: &Path,
    titles_csv: &str,
    copies_csv: &str,
    orphans: Option<&str>,
) -> (String, PathBuf) {
    let titles = sources.join("obras.csv");
    let copies = sources.join("exemplares.csv");
    fs::write(&titles, titles_csv).unwrap();
    fs::write(&copies, copies_csv).unwrap();
    let output = command(data, "stage-set")
        .args(["--origin", "library"])
        .arg(&titles)
        .arg(&copies)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let batch = text.split_whitespace().nth(1).unwrap().to_owned();
    let manifest: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let digest = |name: &str| {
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
    };
    let reference = match orphans {
        Some(orphans) => json!({"columns": [2], "member": 1, "key": [1], "orphans": orphans}),
        None => json!({"columns": [2], "member": 1, "key": [1]}),
    };
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 2,
        "engine": Engine::current(),
        "source": {"members": [
            {
                "sha256": digest("obras.csv"),
                "reader": "columns-csv",
                "columns": columns(&["id", "titulo"]),
                "primary_key": [1]
            },
            {
                "sha256": digest("exemplares.csv"),
                "reader": "columns-csv",
                "columns": columns(&[
                    "tombo", "obra", "barcode", "casa", "acervo", "politica", "estante",
                ]),
                "primary_key": [1],
                "foreign_keys": [reference]
            }
        ]},
        "mapping": {
            "subject": 1,
            "columns": targets(&["ignore", "Work.title"]),
            "items": {"member": 2, "columns": targets(&[
                "ignore",
                "ignore",
                "Item.catalog.barcode",
                "Item.catalog.home_branch",
                "Item.catalog.holding_branch",
                "Item.catalog.policy",
                "preserve"
            ])}
        }
    });
    let path = sources.join("recipe.json");
    fs::write(&path, serde_json::to_vec(&recipe).unwrap()).unwrap();
    (batch, path)
}

fn write(data: &Path, batch: &str, recipe: &Path, extra: &[&str]) -> Output {
    command(data, "recipe")
        .arg("--write")
        .args(extra)
        .args([batch, "1"])
        .arg(recipe)
        .output()
        .unwrap()
}

/// The barcodes of each title's Items, by title.
fn barcodes(data: &Path) -> Vec<(String, String)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare(
            "SELECT w.title, i.barcode FROM items i \
             JOIN instances n ON n.id = i.instance_id \
             JOIN works w ON w.id = n.work_id ORDER BY i.barcode",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn titles_are_written_with_the_copies_an_item_member_lists_for_them() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, recipe) = staged(data, sources.path(), COPIES);

    let review = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(review["review"]["counts"]["new"], 3, "{review}");
    assert_eq!(review["review"]["counts"]["other_members"], 0);
    assert_eq!(review["review"]["counts"]["refused"], 0, "{review}");
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    // The index is kept with the batch, so the second read reuses it and
    // reviews the same page.
    let again = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(again["stamp"], review["stamp"]);

    success(&write(data, &batch, &recipe, &["--approve", &stamp]));
    assert_eq!(
        barcodes(data),
        [
            ("Dom Casmurro".to_owned(), "B-101".to_owned()),
            ("Iracema".to_owned(), "B-201".to_owned()),
            ("Iracema".to_owned(), "B-202".to_owned()),
        ]
    );
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let kept: Vec<String> = db
        .prepare(
            "SELECT preserved FROM import_source_rows \
             WHERE system = 'tabular.item-key' ORDER BY external_id",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kept,
        [
            r#"[["estante","E2"]]"#,
            r#"[["estante","E1"]]"#,
            r#"[["estante","E2"]]"#
        ]
    );
}

#[test]
fn an_index_that_does_not_match_its_manifest_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, recipe) = staged(data, sources.path(), COPIES);
    let review = success(&write(data, &batch, &recipe, &[]));
    let index = data.join("imports").join(&batch).join("item-index");
    let manifest = index.join("manifest.json");
    assert!(manifest.is_file(), "the index is kept with the batch");
    // A manifest from another build no longer describes the chunks.
    fs::write(&manifest, b"{}").unwrap();
    fs::write(index.join("chunk-000000"), b"").unwrap();
    let again = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(again["stamp"], review["stamp"]);
    assert_ne!(fs::read(&manifest).unwrap(), b"{}");
}

#[test]
fn items_without_a_barcode_are_written_only_when_the_review_accepted_them() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let copies = format!("{COPIES}T4,3,,Central,Central,Normal,E3\n");
    let (batch, recipe) = staged(data, sources.path(), &copies);

    let strict = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(
        strict["review"]["items"]["counts"]["refused"], 1,
        "{strict}"
    );
    let refused = write(
        data,
        &batch,
        &recipe,
        &["--approve", strict["stamp"].as_str().unwrap()],
    );
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");

    let lenient = success(&write(data, &batch, &recipe, &["--without-barcode"]));
    assert_eq!(lenient["review"]["items"]["counts"]["new"], 4, "{lenient}");
    let stamp = lenient["stamp"].as_str().unwrap().to_owned();
    assert_ne!(lenient["stamp"], strict["stamp"]);
    // The stamp covers the choice, so the approval must repeat it.
    let forgotten = write(data, &batch, &recipe, &["--approve", &stamp]);
    assert_eq!(forgotten.status.code(), Some(1), "{forgotten:?}");
    assert!(String::from_utf8_lossy(&forgotten.stderr).contains("review changed"));
    success(&write(
        data,
        &batch,
        &recipe,
        &["--without-barcode", "--approve", &stamp],
    ));
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let without: i64 = db
        .query_row(
            "SELECT count(*) FROM items WHERE barcode IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(without, 1);
}

#[test]
fn written_items_are_found_by_barcode() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, recipe) = staged(data, sources.path(), COPIES);
    let review = success(&write(data, &batch, &recipe, &[]));
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    success(&write(data, &batch, &recipe, &["--approve", &stamp]));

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
    let found = |text: &str, scope: SearchScope| {
        index
            .search(&SearchQuery::words(text), scope, 0, 5)
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.title)
            .collect::<Vec<_>>()
    };
    // Each copy's barcode finds its own title, whichever row listed it.
    assert_eq!(found("B-101", SearchScope::Staff), ["Dom Casmurro"]);
    assert_eq!(found("B-201", SearchScope::Staff), ["Iracema"]);
    assert_eq!(found("B-202", SearchScope::Staff), ["Iracema"]);
    // The OPAC finds the written titles too, the one with no copy included.
    assert_eq!(found("Iracema", SearchScope::Public), ["Iracema"]);
    assert_eq!(found("Senhora", SearchScope::Public), ["Senhora"]);
    store.shutdown().unwrap();
}

#[test]
fn a_copy_that_reaches_no_title_is_left_out_listed_and_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let titles: String = std::iter::once("id,titulo\n".to_owned())
        .chain((1..=20).map(|n| format!("{n},Título {n}\n")))
        .collect();
    // One copy per title, and in row 12 a copy of a title that is not there.
    let copies: String =
        std::iter::once("tombo,obra,barcode,casa,acervo,politica,estante\n".to_owned())
            .chain((1..=21).map(|n| {
                let obra = if n == 11 { 99 } else { n.min(20) };
                format!("T{n},{obra},B-{n:03},Central,Central,Normal,E1\n")
            }))
            .collect();

    let (batch, recipe) = staged_with(data, sources.path(), &titles, &copies, None);
    let refused = write(data, &batch, &recipe, &[]);
    assert_eq!(refused.status.code(), Some(1), "unconfirmed: {refused:?}");

    let (batch, recipe) = staged_with(data, sources.path(), &titles, &copies, Some("leave_out"));
    let review = success(&write(data, &batch, &recipe, &[]));
    let left_out = &review["review"]["items"]["left_out"];
    assert_eq!(left_out["count"], 1, "{review}");
    assert_eq!(left_out["rows"], json!([12]));
    assert_eq!(review["review"]["items"]["counts"]["new"], 20, "{review}");
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    success(&write(data, &batch, &recipe, &["--approve", &stamp]));
    let written = barcodes(data);
    assert_eq!(written.len(), 20);
    assert!(written.iter().all(|(_, barcode)| barcode != "B-011"));
}
