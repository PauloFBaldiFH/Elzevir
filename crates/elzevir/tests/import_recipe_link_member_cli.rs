// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI writes titles with authors read through a junction member (N:N)
//! and a place read from another member (N:1), through the link index
//! beside the batch (spec `import-recipe.md`, Writing links, points 3, 4
//! and 7).
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elzevir_app::import::recipe::Engine;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::{Value, json};

/// Every permission Staff requires to inventory mixed sources.
const MIXED: [&str; 4] = ["staff_interface", "cataloguing", "patrons", "circulation"];

/// Fictional titles, each naming the place it was published in.
const TITLES: &str = "id,titulo,local\n1,Dom Casmurro,rj\n2,Iracema,\n3,Senhora,rj\n";
/// Fictional places.
const PLACES: &str = "id,nome\nrj,Rio de Janeiro\n";
/// Fictional authors.
const AUTHORS: &str = "id,nome\n7,\"Assis, Machado de\"\n8,\"Alencar, José de\"\n9,\"Lima, Rui\"\n";
/// Title to author, out of title order; the second author of the first
/// title is an illustrator.
const JUNCTION: &str = "obra,autor,funcao\n2,8,aut\n1,7,aut\n3,8,aut\n1,9,ilustrador\n";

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

/// An empty catalog and an operator.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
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

/// Stages the four members and writes a complete recipe for them; returns
/// the batch id and the recipe path.
fn staged(data: &Path, sources: &Path) -> (String, PathBuf) {
    let files = [
        ("obras.csv", TITLES),
        ("locais.csv", PLACES),
        ("autores.csv", AUTHORS),
        ("autoria.csv", JUNCTION),
    ];
    let mut stage = command(data, "stage-set");
    stage.args(["--origin", "library"]);
    for (name, text) in files {
        let path = sources.join(name);
        fs::write(&path, text).unwrap();
        stage.arg(path);
    }
    let output = stage.output().unwrap();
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
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": Engine::current(),
        "source": {"members": [
            {"sha256": digest("obras.csv"), "reader": "columns-csv",
             "columns": columns(&["id", "titulo", "local"]), "primary_key": [1],
             "foreign_keys": [{"columns": [3], "member": 2, "key": [1]}]},
            {"sha256": digest("locais.csv"), "reader": "columns-csv",
             "columns": columns(&["id", "nome"]), "primary_key": [1]},
            {"sha256": digest("autores.csv"), "reader": "columns-csv",
             "columns": columns(&["id", "nome"]), "primary_key": [1]},
            {"sha256": digest("autoria.csv"), "reader": "columns-csv",
             "columns": columns(&["obra", "autor", "funcao"]),
             "foreign_keys": [
                 {"columns": [1], "member": 1, "key": [1]},
                 {"columns": [2], "member": 3, "key": [1]}]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "ignore"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "ignore"}
            ],
            "links": [
                {"role": "contribution", "member": 3, "via": 4, "heading": 2,
                 "kind": "person", "relator": {"member": 4, "column": 3},
                 "primary": true},
                {"role": "place", "member": 2, "heading": 2}
            ]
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

/// One contribution as title, heading, relator code, relator term and main
/// entry.
type Contribution = (String, String, Option<String>, Option<String>, bool);

/// Each title's contributions, in order.
fn contributions(data: &Path) -> Vec<Contribution> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare(
            "SELECT w.title, a.heading, t.code, c.role_term, c.is_primary \
             FROM contributions c JOIN works w ON w.id = c.work_id \
             JOIN agents a ON a.id = c.agent_id \
             LEFT JOIN terms t ON t.id = c.role ORDER BY w.title, c.position",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn places(data: &Path) -> Vec<(String, Option<String>)> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare(
            "SELECT w.title, n.place FROM instances n \
             JOIN works w ON w.id = n.work_id ORDER BY w.title",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn titles_are_written_with_links_read_from_other_members() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, recipe) = staged(data, sources.path());

    let review = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(review["review"]["counts"]["new"], 3, "{review}");
    assert_eq!(review["review"]["counts"]["refused"], 0, "{review}");
    // Every member is read for the titles or their links.
    assert_eq!(review["review"]["counts"]["other_members"], 0);
    // Per mapping: four contributions and two places on the page.
    assert_eq!(
        review["review"]["links"],
        json!([{"index": 1, "links": 4}, {"index": 2, "links": 2}]),
        "{review}"
    );
    assert!(
        data.join("imports")
            .join(&batch)
            .join("link-index")
            .join("manifest.json")
            .is_file(),
        "the link index is kept with the batch"
    );
    let stamp = review["stamp"].as_str().unwrap().to_owned();
    let again = success(&write(data, &batch, &recipe, &[]));
    assert_eq!(again["stamp"], review["stamp"]);

    success(&write(data, &batch, &recipe, &["--approve", &stamp]));
    let text = |value: &str| Some(value.to_owned());
    assert_eq!(
        contributions(data),
        [
            (
                "Dom Casmurro".to_owned(),
                "Assis, Machado de".to_owned(),
                text("aut"),
                None,
                true
            ),
            (
                "Dom Casmurro".to_owned(),
                "Lima, Rui".to_owned(),
                None,
                text("ilustrador"),
                false
            ),
            (
                "Iracema".to_owned(),
                "Alencar, José de".to_owned(),
                text("aut"),
                None,
                true
            ),
            (
                "Senhora".to_owned(),
                "Alencar, José de".to_owned(),
                text("aut"),
                None,
                true
            ),
        ]
    );
    assert_eq!(
        places(data),
        [
            ("Dom Casmurro".to_owned(), text("Rio de Janeiro")),
            ("Iracema".to_owned(), None),
            ("Senhora".to_owned(), text("Rio de Janeiro")),
        ]
    );
}

#[test]
fn written_titles_are_found_by_their_linked_authors() {
    let dir = tempfile::tempdir().unwrap();
    let sources = tempfile::tempdir().unwrap();
    let data = dir.path();
    library(data);
    let (batch, recipe) = staged(data, sources.path());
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
    let mut found: Vec<String> = index
        .search(&SearchQuery::words("Alencar"), SearchScope::Public, 0, 5)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.title)
        .collect();
    found.sort();
    assert_eq!(found, ["Iracema", "Senhora"]);
    store.shutdown().unwrap();
}
