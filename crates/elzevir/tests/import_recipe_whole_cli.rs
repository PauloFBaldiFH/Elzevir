// SPDX-License-Identifier: GPL-3.0-or-later
//! Reviewing every row a recipe has still to write (ADR 0048, items 1 to 4;
//! spec `import-recipe.md`, "Reviewing everything at once").
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use elzevir_app::import::recipe::Engine;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::{Value, json};
use tempfile::TempDir;

/// Two pages, the second one short.
const TITLES: u64 = 1024 + 76;
const SHARED: &str = "9780306406157";

struct Library {
    folder: TempDir,
    data: PathBuf,
}

/// A staged set and its recipe.
struct Staged {
    batch: String,
    recipe: PathBuf,
}

fn run(command: &mut Command) -> Output {
    command.output().unwrap()
}

fn success(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// A valid ISBN for each number below ten million.
fn isbn(number: u64) -> String {
    let digits = format!("97800{number:07}");
    let sum: u32 = digits
        .chars()
        .zip([1, 3].into_iter().cycle())
        .map(|(digit, weight)| digit.to_digit(10).unwrap() * weight)
        .sum();
    format!("{digits}{}", (10 - sum % 10) % 10)
}

impl Library {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        fs::create_dir(&data).unwrap();
        let path = data.join("elzevir.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'cli-7', 'x');
             INSERT INTO staff_permissions VALUES
                 (7, 'staff_interface'), (7, 'cataloguing'), (7, 'edit_patrons'),
                 (7, 'operate_desk');",
        )
        .unwrap();
        Self { folder, data }
    }

    fn records(&self) -> u64 {
        let count: i64 = rusqlite::Connection::open(self.data.join("elzevir.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
            .unwrap();
        u64::try_from(count).unwrap()
    }

    /// Stages fictional titles, whose ISBN `of` gives, under `origin`.
    fn stage(&self, origin: &str, titles: u64, of: impl Fn(u64) -> String) -> Staged {
        let source = self.folder.path().join(format!("{origin}.csv"));
        let mut text = "id,titulo,isbn\n".to_owned();
        for id in 1..=titles {
            writeln!(text, "{id},Obra {id},{}", of(id)).unwrap();
        }
        fs::write(&source, text).unwrap();
        let staged = success(&run(self
            .import("stage-set")
            .args(["--origin", origin])
            .arg(&source)));
        let manifest: Value = serde_json::from_str(staged.lines().nth(1).unwrap()).unwrap();
        let recipe = json!({
            "recipe": "elzevir-import",
            "version": 1,
            "engine": Engine::current(),
            "source": {"members": [{
                "sha256": manifest.pointer("/members/0/sha256").unwrap(),
                "reader": "columns-csv",
                "columns": [
                    {"position": 1, "header": "id"},
                    {"position": 2, "header": "titulo"},
                    {"position": 3, "header": "isbn"}
                ],
                "primary_key": [1]
            }]},
            "mapping": {"subject": 1, "columns": [
                {"position": 1, "target": "preserve"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "Instance.catalog.isbn"}
            ]}
        });
        let path = self.folder.path().join(format!("{origin}.json"));
        fs::write(&path, recipe.to_string()).unwrap();
        Staged {
            batch: staged.split_whitespace().nth(1).unwrap().to_owned(),
            recipe: path,
        }
    }

    fn import(&self, step: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        command
            .args(["import", step, "--data-dir"])
            .arg(&self.data)
            .args(["--operator", "7"]);
        command
    }

    fn recipe(&self, staged: &Staged, options: &[&str]) -> Output {
        run(self
            .import("recipe")
            .arg("--write")
            .args(options)
            .args([&staged.batch, "1"])
            .arg(&staged.recipe))
    }

    fn answer(&self, staged: &Staged, options: &[&str]) -> Value {
        serde_json::from_str(&success(&self.recipe(staged, options))).unwrap()
    }

    /// Writes the next page and returns its review.
    fn page(&self, staged: &Staged, options: &[&str]) -> Value {
        let review = self.answer(staged, options);
        let stamp = at(&review, "/stamp").as_str().unwrap();
        self.answer(staged, &[options, &["--approve", stamp]].concat());
        at(&review, "/review").clone()
    }
}

fn at<'a>(answer: &'a Value, path: &str) -> &'a Value {
    answer.pointer(path).unwrap()
}

fn listed(review: &Value, list: &str) -> Vec<u64> {
    at(review, &format!("/review/{list}"))
        .as_array()
        .unwrap()
        .iter()
        .map(|row| at(row, "/row").as_u64().unwrap())
        .collect()
}

#[test]
fn the_whole_review_counts_what_the_pages_then_do() {
    let library = Library::new();
    // Three titles share an ISBN, two on the first page and one on the second.
    let staged = library.stage("library", TITLES, |id| match id {
        10 | 20 | 1050 => SHARED.to_owned(),
        _ => isbn(id),
    });
    let whole = library.answer(&staged, &["--all"]);
    let review = &whole["review"];
    assert_eq!(library.records(), 0, "a review writes nothing");
    assert_eq!(
        review["page"],
        json!({"committed": 0, "end": TITLES, "total": TITLES})
    );
    assert_eq!(review["counts"]["new"], TITLES - 2);
    assert_eq!(review["counts"]["matched"], 2);
    assert_eq!(review["counts"]["refused"], 0);
    assert_eq!(
        review["preserved"],
        json!([{"header": "id", "cells": TITLES}])
    );
    assert_eq!(review["sample"].as_array().unwrap().len(), 5);
    let spread: Vec<u64> = whole["spread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["row"].as_u64().unwrap())
        .collect();
    assert_eq!(
        spread,
        [57, 167, 277, 387, 497, 607, 717, 827, 937, 1047],
        "the middle of each tenth of the source"
    );

    // Written page by page, the counts are the same.
    let first = library.page(&staged, &[]);
    let rest = library.answer(&staged, &["--all"]);
    assert_eq!(rest["review"]["page"]["committed"], 1024);
    assert_ne!(rest["stamp"], whole["stamp"]);
    let second = library.page(&staged, &[]);
    assert_eq!(rest["review"]["counts"], second["counts"]);
    for outcome in ["new", "matched", "refused"] {
        assert_eq!(
            first["counts"][outcome].as_u64().unwrap()
                + second["counts"][outcome].as_u64().unwrap(),
            review["counts"][outcome].as_u64().unwrap(),
            "{outcome}"
        );
    }
    assert_eq!(library.records(), TITLES - 2);
}

#[test]
fn every_refused_row_is_known_before_anything_is_written() {
    let library = Library::new();
    // Two records of the catalog share an ISBN.
    let twice = library.stage("before", 2, |_| SHARED.to_owned());
    library.page(&twice, &["--create-anyway"]);
    assert_eq!(library.records(), 2);

    // 150 titles have it too, on both pages.
    let refused = 951..=TITLES;
    let staged = library.stage("library", TITLES, |id| {
        if refused.contains(&id) {
            SHARED.to_owned()
        } else {
            isbn(id)
        }
    });
    let asked_for_more = library.recipe(&staged, &["--all", "--listed-from", "100"]);
    assert!(!asked_for_more.status.success(), "nothing was reviewed yet");

    let whole = library.answer(&staged, &["--all"]);
    assert_eq!(whole["review"]["counts"]["refused"], 150);
    let first: Vec<u64> = (952..1052).collect();
    assert_eq!(listed(&whole, "refused"), first, "row 1 is the header");
    let more = library.answer(&staged, &["--all", "--listed-from", "100"]);
    assert_eq!(more["stamp"], whole["stamp"]);
    assert_eq!(more["listed_from"], 100);
    let last: Vec<u64> = (1052..=1101).collect();
    assert_eq!(listed(&more, "refused"), last);

    // Another matching is another question, and refuses nothing.
    let other = ["--all", "--match", "none"];
    let more = library.recipe(&staged, &[&other[..], &["--listed-from", "1"]].concat());
    assert!(
        !more.status.success(),
        "the kept review answers another question"
    );
    let whole = library.answer(&staged, &other);
    assert_eq!(whole["review"]["counts"]["new"], TITLES);
    assert_eq!(whole["review"]["counts"]["refused"], 0);
    assert_eq!(library.records(), 2);
}
