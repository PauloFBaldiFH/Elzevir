// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens to a recipe being written when the machine fails: the
//! command is killed, the disk fills up, or an older backup is restored
//! (spec `import-recipe.md`, "When something fails").
#![cfg(unix)]
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use elzevir_app::import::recipe::Engine;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::OptionalExtension as _;
use serde_json::{Value, json};
use tempfile::TempDir;

const PAGE: u64 = 1024;
/// Two pages, the second one short.
const TITLES: u64 = PAGE + 40;
const MIXED: [&str; 4] = [
    "staff_interface",
    "cataloguing",
    "edit_patrons",
    "operate_desk",
];

/// A library with a set of fictional titles staged and a complete recipe.
struct Import {
    // Kept until the test ends: dropping it removes the folders.
    _folder: TempDir,
    data: PathBuf,
    sources: PathBuf,
    batch: String,
}

fn elzevir() -> Command {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
}

fn success(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// An empty catalog and the operator who imports.
fn library(data: &Path) {
    fs::create_dir(data).unwrap();
    fs::File::create(data.join("elzevir.lock")).unwrap();
    let path = data.join("elzevir.db");
    ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
        .unwrap()
        .shutdown()
        .unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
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

/// Stages the titles in `data` and returns the batch.
fn staged(data: &Path, sources: &Path) -> String {
    let output = elzevir()
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "7", "--origin", "library"])
        .arg(sources.join("obras.csv"))
        .output()
        .unwrap();
    let text = success(&output);
    let manifest: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": manifest.pointer("/members/0/sha256").unwrap(),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"},
                {"position": 2, "header": "titulo"}
            ],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "ignore"},
            {"position": 2, "target": "Work.title"}
        ]}
    });
    fs::write(sources.join("recipe.json"), recipe.to_string()).unwrap();
    text.split_whitespace().nth(1).unwrap().to_owned()
}

impl Import {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        let sources = folder.path().join("sources");
        library(&data);
        fs::create_dir(&sources).unwrap();
        let mut titles = "id,titulo\n".to_owned();
        for id in 1..=TITLES {
            writeln!(titles, "{id},Obra {id}").unwrap();
        }
        fs::write(sources.join("obras.csv"), titles).unwrap();
        let batch = staged(&data, &sources);
        Self {
            _folder: folder,
            data,
            sources,
            batch,
        }
    }

    /// The command that reviews the next page or, with a stamp, writes it.
    fn page(&self, stamp: Option<&str>) -> Command {
        self.page_in(&self.data, &self.batch, stamp)
    }

    fn page_in(&self, data: &Path, batch: &str, stamp: Option<&str>) -> Command {
        let mut command = elzevir();
        command
            .args(["import", "recipe", "--data-dir"])
            .arg(data)
            .args(["--operator", "7", "--write"]);
        if let Some(stamp) = stamp {
            command.args(["--approve", stamp]);
        }
        command
            .args([batch, "1"])
            .arg(self.sources.join("recipe.json"));
        command
    }

    fn review(&self) -> Value {
        review(&mut self.page(None))
    }

    /// The command that reviews everything that is left or, with the stamp
    /// of that review, writes it.
    fn whole(&self, stamp: Option<&str>) -> Command {
        let mut command = self.page(stamp);
        command.arg("--all");
        command
    }

    /// How the confirmed import stands: the titles gone through, and what
    /// the catalog says of it.
    fn confirmed(&self) -> Option<(u64, String)> {
        let db = rusqlite::Connection::open(self.data.join("elzevir.db")).unwrap();
        let sql = "SELECT committed, state FROM recipe_confirmations ORDER BY id DESC LIMIT 1";
        db.query_row(sql, [], |row| {
            Ok((row.get::<_, i64>(0)?.unsigned_abs(), row.get(1)?))
        })
        .optional()
        .unwrap()
    }

    fn backup(&self, name: &str) -> PathBuf {
        let backup = self.sources.join(name);
        success(
            &elzevir()
                .args(["backup", "snapshot-zst", "--data-dir"])
                .arg(&self.data)
                .arg("--output")
                .arg(&backup)
                .output()
                .unwrap(),
        );
        backup
    }

    /// Writes with too little room on the disk, which stops a confirmed
    /// import after some of its parts.
    fn run_out_of_room(&self, stamp: &str) {
        let whole = self.whole(Some(stamp));
        let output = Command::new("sh")
            .args(["-c", "trap '' XFSZ; ulimit -f 2000; exec \"$@\"", "sh"])
            .arg(whole.get_program())
            .args(whole.get_args())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("what was written stays"), "{error}");
    }

    fn confirm(&self, stamp: &str) {
        success(&self.page(Some(stamp)).output().unwrap());
    }

    /// Reviews and writes the pages that are left.
    fn finish(&self) {
        while titles(&self.data).len() < usize::try_from(TITLES).unwrap() {
            self.confirm(&stamp(&self.review()));
        }
    }
}

/// Puts the catalog of `data` back as `backup` has it.
fn restore(backup: &Path, data: &Path) {
    success(
        &elzevir()
            .args(["backup", "restore", "--confirm-restore", "--input"])
            .arg(backup)
            .arg("--data-dir")
            .arg(data)
            .output()
            .unwrap(),
    );
}

fn review(command: &mut Command) -> Value {
    serde_json::from_str(&success(&command.output().unwrap())).unwrap()
}

fn stamp(review: &Value) -> String {
    review
        .get("stamp")
        .and_then(Value::as_str)
        .unwrap()
        .to_owned()
}

fn count(review: &Value, outcome: &str) -> u64 {
    review
        .pointer(&format!("/review/counts/{outcome}"))
        .and_then(Value::as_u64)
        .unwrap()
}

/// How many Works have each title.
fn titles(data: &Path) -> BTreeMap<String, i64> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.prepare("SELECT title, count(*) FROM works GROUP BY title")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Every title of the source is there, and only once.
fn assert_whole(data: &Path) {
    let titles = titles(data);
    assert_eq!(titles.len() as u64, TITLES);
    for id in 1..=TITLES {
        assert_eq!(titles.get(&format!("Obra {id}")), Some(&1), "title {id}");
    }
}

#[test]
fn a_page_killed_midway_is_whole_or_absent_and_the_import_goes_on() {
    let import = Import::new();
    // The moment of the kill moves on until the page is written before it.
    for wait in (0..).map(|step| Duration::from_millis(step * 60)) {
        let stamp = stamp(&import.review());
        let mut child = import
            .page(Some(&stamp))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(wait);
        child.kill().unwrap();
        child.wait().unwrap();
        match titles(&import.data).len() as u64 {
            0 => {}
            PAGE => break,
            some => panic!("{some} titles of a page of {PAGE}"),
        }
    }
    let next = import.review();
    assert_eq!(
        next.pointer("/review/page/committed")
            .and_then(Value::as_u64),
        Some(PAGE)
    );
    assert_eq!(count(&next, "new"), TITLES - PAGE);
    import.finish();
    assert_whole(&import.data);
}

#[test]
fn a_full_disk_writes_nothing_of_the_page_and_the_import_goes_on() {
    let import = Import::new();
    let stamp = stamp(&import.review());
    let page = import.page(Some(&stamp));
    // No file may grow past 200 blocks of 512 bytes, which the database's
    // log reaches in the middle of the page. The write fails, as on a full
    // disk, because the signal that would end the process is ignored.
    let output = Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 200; exec \"$@\"", "sh"])
        .arg(page.get_program())
        .args(page.get_args())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert!(titles(&import.data).is_empty());
    // With room again, the same review is still good.
    import.confirm(&stamp);
    import.finish();
    assert_whole(&import.data);
}

#[test]
fn an_older_backup_takes_the_import_back_to_the_page_it_had() {
    let import = Import::new();
    import.confirm(&stamp(&import.review()));
    let backup = import.backup("first-page.zst");
    import.finish();
    assert_whole(&import.data);

    let restore = |data: &Path| restore(&backup, data);
    // In the same library the set is still staged, and the import goes on
    // from the page the backup had.
    restore(&import.data);
    assert_eq!(titles(&import.data).len() as u64, PAGE);
    assert_eq!(count(&import.review(), "new"), TITLES - PAGE);
    import.finish();
    assert_whole(&import.data);

    // On another machine the staged set is gone, because a backup does not
    // carry it. The same files staged again are recognized by their keys.
    let other = import.sources.join("other");
    library(&other);
    restore(&other);
    let batch = staged(&other, &import.sources);
    let first = review(&mut import.page_in(&other, &batch, None));
    assert_eq!((count(&first, "imported"), count(&first, "new")), (PAGE, 0));
    for _ in 0..2 {
        let page = review(&mut import.page_in(&other, &batch, None));
        success(
            &import
                .page_in(&other, &batch, Some(&stamp(&page)))
                .output()
                .unwrap(),
        );
    }
    assert_whole(&other);
}

/// Titles a part of a confirmed import writes.
const PART: u64 = 64;

/// The parts written are whole: what is in the catalog is what the
/// confirmation says.
fn assert_parts(import: &Import) -> u64 {
    let written = titles(&import.data).len() as u64;
    let (committed, state) = import.confirmed().unwrap_or((0, String::new()));
    assert_eq!(written, committed);
    assert!(written.is_multiple_of(PART) || state == "done", "{written}");
    written
}

#[test]
fn a_confirmed_import_killed_midway_goes_on_with_the_same_command() {
    let import = Import::new();
    let stamp = stamp(&review(&mut import.whole(None)));
    let mut midway = 0;
    // Each run gets a little further, until one ends by itself.
    for wait in (0..).map(|step| Duration::from_millis(150 + step * 40)) {
        let mut child = import
            .whole(Some(&stamp))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(wait);
        child.kill().unwrap();
        child.wait().unwrap();
        let written = assert_parts(&import);
        if written == TITLES {
            break;
        }
        midway += u32::from(written > 0);
    }
    assert!(midway > 0, "no run was stopped in the middle");
    assert_eq!(import.confirmed().unwrap().1, "done");
    assert_whole(&import.data);
}

#[test]
fn a_full_disk_stops_a_confirmed_import_and_the_same_command_goes_on() {
    let import = Import::new();
    let stamp = stamp(&review(&mut import.whole(None)));
    import.run_out_of_room(&stamp);
    assert!(assert_parts(&import) < TITLES);
    success(&import.whole(Some(&stamp)).output().unwrap());
    assert_eq!(import.confirmed(), Some((TITLES, "done".to_owned())));
    assert_whole(&import.data);
}

#[test]
fn an_older_backup_takes_a_confirmed_import_back_to_the_part_it_had() {
    let import = Import::new();
    let stamp = stamp(&review(&mut import.whole(None)));
    let before = import.backup("before.zst");
    import.run_out_of_room(&stamp);
    let written = assert_parts(&import);
    assert!(written > 0 && written < TITLES, "{written}");
    let midway = import.backup("midway.zst");
    success(&import.whole(Some(&stamp)).output().unwrap());
    assert_whole(&import.data);

    // The same command goes on from the part the backup had, and from the
    // start when the backup is from before the confirmation.
    for (backup, had) in [(midway, written), (before, 0)] {
        restore(&backup, &import.data);
        assert_eq!(titles(&import.data).len() as u64, had);
        success(&import.whole(Some(&stamp)).output().unwrap());
        assert_eq!(import.confirmed(), Some((TITLES, "done".to_owned())));
        assert_whole(&import.data);
    }
}
