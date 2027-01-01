// SPDX-License-Identifier: GPL-3.0-or-later
//! From a dump to the catalog on the command line, with no conversion outside
//! the product (ADR 0047, delivery 6a.1; spec `universal-import-v4.md`,
//! "Tables of a dump as members (6a)"). Every row is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::recipe::Engine;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use serde_json::{Value, json};

mod isis_base;

const DUMP: &str = "-- MySQL dump 10.13
CREATE TABLE `leitores` (`id` int NOT NULL, `nome` text, `senha` text);
INSERT INTO `leitores` VALUES (1,'Lima Ficticia','hash-da-senha');
CREATE TABLE `obras` (`id` int NOT NULL, `titulo` text, `isbn` text, `visto` datetime);
INSERT INTO `obras` VALUES (1,'Dom Casmurro, romance','9780306406157',NOW()),(2,'Iracema',NULL,NOW());
";

fn run(data: &Path, operator: &str, step: &str, rest: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", operator])
        .args(rest)
        .output()
        .unwrap()
}

fn success(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The batch and its manifest, as staging prints them.
fn staged(output: &Output) -> (String, Value) {
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    let (head, manifest) = text.split_once('\n').unwrap();
    let batch = head.split_whitespace().nth(1).unwrap().to_owned();
    (batch, serde_json::from_str(manifest.trim()).unwrap())
}

fn refusal(output: &Output, message: &str) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(message), "{error}");
}

fn accounts(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    );
    store.unwrap().shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7,'sete','x'),(8,'oito','x');
         INSERT INTO staff_permissions VALUES (7,'staff_interface'),(7,'cataloguing'),
             (7,'edit_patrons'),(7,'operate_desk'),(8,'staff_interface'),(8,'cataloguing');",
    )
    .unwrap();
}

fn stage_dump(data: &Path, folder: &Path) -> (String, Value) {
    let file = folder.join("sistema.sql");
    fs::write(&file, DUMP).unwrap();
    staged(&run(
        data,
        "7",
        "stage-set",
        &["--origin", "library", file.to_str().unwrap()],
    ))
}

#[test]
fn a_table_of_a_dump_reaches_the_catalog_through_a_recipe() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    let (dump, original) = stage_dump(&data, root.path());

    let listed = success(&run(&data, "7", "tables", &[&dump, "1"]));
    let report = &listed["report"];
    assert_eq!(report["member"], 1);
    assert_eq!(report["reader"], "sql-values");
    assert_eq!(
        report["tables"],
        json!([
            {"name": "leitores", "columns": ["id", "nome", "senha"], "rows": 1},
            {"name": "obras", "columns": ["id", "titulo", "isbn", "visto"], "rows": 2}
        ])
    );
    assert!(!listed.to_string().contains("Casmurro") && !listed.to_string().contains("Lima"));

    let extract = |extra: &[&str]| {
        let rest = [&[dump.as_str(), "1"], extra].concat();
        run(&data, "7", "table-set", &rest)
    };
    refusal(
        &extract(&["obras"]),
        "table obras, column visto, row 1: MariaDB VALUES at byte",
    );
    let (batch, manifest) = staged(&extract(&["obras", "--leave-out", "obras.visto"]));
    assert_eq!(manifest["origin"], "library");
    assert_eq!(
        manifest["archive_sha256"],
        original.pointer("/members/0/sha256").unwrap().clone()
    );
    let member = &manifest["members"][0];
    assert_eq!(member["name"], "obras.csv");
    assert_eq!(member["archive_path"], json!(["sistema.sql", "obras"]));
    assert_eq!(
        member["extraction"],
        json!({"reader": "sql-values", "version": 1, "left_out": ["visto"],
               "rows": 2, "nulls": 1, "empty": 0})
    );
    // The patrons, and the refused attempt, left nothing on disk but the dump.
    let staged_files = |needle: &str| {
        fs::read_dir(data.join("imports"))
            .unwrap()
            .filter_map(|entry| fs::read(entry.unwrap().path().join("original")).ok())
            .filter(|bytes| String::from_utf8_lossy(bytes).contains(needle))
            .count()
    };
    assert_eq!(staged_files("hash-da-senha"), 1);
    assert_eq!(staged_files("Casmurro"), 2);
    // Extracting again gives the same bytes.
    let (_, again) = staged(&extract(&["obras", "--leave-out", "obras.visto"]));
    assert_eq!(again["members"][0]["sha256"], member["sha256"]);

    let recipe = json!({
        "recipe": "elzevir-import", "version": 1, "engine": Engine::current(),
        "source": {"members": [{
            "sha256": member["sha256"], "reader": "columns-csv",
            "columns": [{"position": 1, "header": "id"}, {"position": 2, "header": "titulo"},
                        {"position": 3, "header": "isbn"}],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "preserve"}, {"position": 2, "target": "Work.title"},
            {"position": 3, "target": "Instance.catalog.isbn"}
        ]}
    });
    let path = root.path().join("recipe.json");
    fs::write(&path, recipe.to_string()).unwrap();
    let path = path.to_str().unwrap();
    let write = |extra: &[&str]| {
        let rest = [&["--write"], extra, &[batch.as_str(), "1", path]].concat();
        success(&run(&data, "7", "recipe", &rest))
    };
    success(&run(&data, "7", "recipe", &[&batch, "1", path]));
    let review = write(&[]);
    write(&["--approve", review["stamp"].as_str().unwrap()]);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM instances"), 2);
    assert_eq!(
        count("SELECT count(*) FROM instance_identifiers WHERE value = '9780306406157'"),
        1
    );
}

#[test]
fn the_dump_is_named_and_the_account_and_the_choices_are_checked() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    let (dump, _) = stage_dump(&data, root.path());
    let batches = || fs::read_dir(data.join("imports")).unwrap().count();
    let before = batches();
    for (rest, message) in [
        (vec!["autores"], "the dump has no table autores"),
        (vec!["obras", "obras"], "table obras is chosen twice"),
        (
            vec!["obras", "--leave-out", "leitores.senha"],
            "the table is not chosen",
        ),
        (vec!["obras", "--leave-out", "visto"], "use TABLE.COLUMN"),
        (vec!["obras", "--member", "2"], "unknown source member"),
    ] {
        let rest = [vec![dump.as_str(), "1"], rest].concat();
        refusal(&run(&data, "7", "table-set", &rest), message);
    }
    refusal(&run(&data, "7", "tables", &[&dump, "2"]), "revision");
    // Without the permissions for patrons and the desk the dump is not there.
    refusal(&run(&data, "8", "tables", &[&dump, "1"]), "");
    assert_eq!(batches(), before);

    let sql = root.path().join("sistema.sql");
    let other = root.path().join("notas.csv");
    fs::write(&other, "a,b\n1,2\n").unwrap();
    let (two, _) = staged(&run(
        &data,
        "7",
        "stage-set",
        &[
            "--origin",
            "library",
            other.to_str().unwrap(),
            sql.to_str().unwrap(),
        ],
    ));
    refusal(
        &run(&data, "7", "tables", &[&two, "1"]),
        "say which one is the dump",
    );
    let listed = success(&run(&data, "7", "tables", &["--member", "2", &two, "1"]));
    assert_eq!(listed["report"]["member"], 2);
}

#[test]
fn keys_the_dump_declares_are_in_the_proposal() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    let file = root.path().join("sistema.sql");
    // Too few rows for the values alone to propose anything.
    fs::write(
        &file,
        "CREATE TABLE `obras` (`id` int, `titulo` text, PRIMARY KEY (`id`));
INSERT INTO `obras` VALUES (1,'Iracema'),(2,'Helena');
CREATE TABLE `copias` (`tombo` int, `obra` int, PRIMARY KEY (`tombo`),
  CONSTRAINT `f` FOREIGN KEY (`obra`) REFERENCES `obras` (`id`));
INSERT INTO `copias` VALUES (7,1),(8,1);
",
    )
    .unwrap();
    let file = file.to_str().unwrap();
    let (dump, _) = staged(&run(
        &data,
        "7",
        "stage-set",
        &["--origin", "library", file],
    ));
    let (batch, manifest) = staged(&run(
        &data,
        "7",
        "table-set",
        &[&dump, "1", "obras", "copias"],
    ));
    assert_eq!(
        manifest["members"][1]["extraction"]["foreign_keys"],
        json!([{"columns": [2], "member": 1, "key": [1]}])
    );
    let proposed = success(&run(
        &data,
        "7",
        "propose",
        &["--subject", "1", &batch, "1"],
    ));
    let proposal = &proposed["report"]["proposal"];
    assert_eq!(
        proposal["declared"],
        json!([{"member": 2, "columns": [2], "parent": 1, "key": [1]}])
    );
    let members = &proposal["recipe"]["source"]["members"];
    assert_eq!(members[0]["primary_key"], json!([1]));
    assert_eq!(
        members[1]["foreign_keys"],
        json!([{"columns": [2], "member": 1, "key": [1]}])
    );
}

#[test]
fn a_biblioteca_facil_backup_becomes_a_set_with_its_keys() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/biblioteca fácil backup.bkp");
    let sample = sample.to_str().unwrap();
    let origin = ["--origin", "library", sample];
    let (backup, _) = staged(&run(&data, "7", "stage-set", &origin));
    let listed = success(&run(&data, "7", "tables", &[&backup, "1"]));
    let report = &listed["report"];
    assert_eq!(report["reader"], "biblioteca-facil");
    assert_eq!(report["tables"].as_array().unwrap().len(), 15);
    assert_eq!(report["tables"][8]["name"], "T09_ACER");
    assert_eq!(report["tables"][8]["rows"], 3);
    assert_eq!(report["tables"][14]["rows"], 0);
    assert_eq!(report["tables"][14]["deleted"], 6);
    assert!(!listed.to_string().contains("MONTEIRO"));

    let tables = [&backup, "1", "T09_ACER", "T10_AUAC", "T05_AUTO"];
    let (batch, manifest) = staged(&run(&data, "7", "table-set", &tables));
    let junction = &manifest["members"][1]["extraction"];
    assert_eq!(junction["reader"], "biblioteca-facil");
    assert_eq!(junction["primary_key"], json!([1]));
    assert_eq!(
        junction["foreign_keys"],
        json!([
            {"columns": [2], "member": 1, "key": [1]},
            {"columns": [3], "member": 3, "key": [1]}
        ])
    );
    let subject = ["--subject", "1", &batch, "1"];
    let proposed = success(&run(&data, "7", "propose", &subject));
    let members = &proposed["report"]["proposal"]["recipe"]["source"]["members"];
    assert_eq!(members[0]["columns"][1]["header"], "T09_TITULO");
    assert_eq!(members[1]["foreign_keys"], junction["foreign_keys"]);
}

/// Where the copies go: the branch Central, with the policy Normal.
fn a_branch_and_a_policy(data: &Path) {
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
        let written = store.submit(WriteCommand::Catalog(command)).unwrap();
        written.wait().unwrap();
    }
    store.shutdown().unwrap();
}

#[test]
fn a_biblioteca_facil_backup_reaches_the_catalog_with_its_ready_recipe() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    a_branch_and_a_policy(&data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples-import-tool/biblioteca fácil backup.bkp");
    let origin = ["--origin", "library", sample.to_str().unwrap()];
    let (backup, _) = staged(&run(&data, "7", "stage-set", &origin));
    // The titles come after the authors here: they are found by their columns.
    let tables = [
        &backup, "1", "T05_AUTO", "T06_EDIT", "T07_CLAS", "T08_TIPO", "T09_ACER", "T10_AUAC",
        "T14_IDIO",
    ];
    let (batch, _) = staged(&run(&data, "7", "table-set", &tables));
    let places = ["--branch", "Central", "--policy", "Normal", &batch, "1"];
    let proposed = success(&run(&data, "7", "propose", &places));
    assert_eq!(proposed["report"]["known"], "biblioteca-facil");
    let mut recipe = proposed["report"]["proposal"]["recipe"].clone();
    let subject = usize::try_from(recipe["mapping"]["subject"].as_u64().unwrap()).unwrap();
    let titles = subject - 1;
    let path = root.path().join("recipe.json");
    let rehearse = |recipe: &Value| {
        fs::write(&path, recipe.to_string()).unwrap();
        let rest = [batch.as_str(), "1", path.to_str().unwrap()];
        success(&run(&data, "7", "recipe", &rest))
    };
    // Two titles of the sample have the word ISBN where the number goes.
    let refused = rehearse(&recipe);
    assert_eq!(refused["report"]["rehearsal"]["valid"], 1, "{refused}");
    assert_eq!(refused["report"]["rehearsal"]["invalid"], 2);
    let columns = recipe["source"]["members"][titles]["columns"]
        .as_array_mut()
        .unwrap();
    let isbn = columns
        .iter_mut()
        .find(|column| column["header"] == "T09_ISBN")
        .unwrap();
    isbn["null"] = json!(["ISBN"]);
    let checked = rehearse(&recipe);
    assert_eq!(checked["report"]["offerable"], true, "{checked}");

    let write = |extra: &[&str]| {
        let own = ["--write", "--without-barcode"];
        let rest = [&own, extra, &[&batch, "1", path.to_str().unwrap()]].concat();
        success(&run(&data, "7", "recipe", &rest))
    };
    let review = write(&[]);
    write(&["--approve", review["stamp"].as_str().unwrap()]);

    let of = |id: i64| {
        db.query_row(
            "SELECT i.title, i.place, i.publisher, i.date, i.extent, w.classification
             FROM instances i JOIN works w ON w.id = i.work_id
             ORDER BY i.id LIMIT 1 OFFSET ?1",
            [id],
            |row| {
                (0..6)
                    .map(|at| row.get(at))
                    .collect::<Result<Vec<Option<String>>, _>>()
            },
        )
        .unwrap()
    };
    let some = |texts: [&str; 6]| texts.map(|text| Some(text.to_owned())).to_vec();
    assert_eq!(
        of(0),
        some([
            "Oscar Schmidt : A Biografia do Maior Ídolo do Basquete Brasileiro",
            "SÃO PAULO",
            "BEST SELLER",
            "1996",
            "166",
            "920.71",
        ])
    );
    let second = [
        "titulo da obra : sub-título",
        "SÃO PAULO",
        "GLOBAL",
        "ano de edi",
        "111",
        "CDD",
    ];
    assert_eq!(of(1), some(second));
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM instances"), 3);
    assert_eq!(count("SELECT count(*) FROM items"), 3);
    assert_eq!(count("SELECT count(*) FROM contributions"), 1);
    assert_eq!(count("SELECT count(*) FROM work_subjects"), 10);
    // Three names of other tables for each title, and the remarks.
    assert_eq!(count("SELECT count(*) FROM instance_notes"), 12);
}

#[test]
fn a_base_of_isis_becomes_a_set_with_its_lists_and_the_table_of_its_copies() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir_all(&data).unwrap();
    accounts(&data);
    // Fields as in LILACS: 18 is the title, 10 the authors and 88 the subjects.
    let (mst, xrf) = isis_base::base(&[
        &[
            (10, b"Lima, Ana^1Escola Fict\xa1cia"),
            (10, b"Souza, Rui"),
            (18, b"Educa\x87\xc6o no campo"),
            (4, b"^aT1^bEstante 1"),
            (4, b"^aT2"),
        ],
        &[(18, b"Horta escolar"), (4, b"^aT3")],
    ]);
    let file = |name: &str, bytes: &[u8]| {
        let path = root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (mst, xrf) = (file("ACERVO.MST", &mst), file("acervo.xrf", &xrf));
    let stage = |files: &[&str]| {
        let rest = [&["--origin", "library"], files].concat();
        staged(&run(&data, "7", "stage-set", &rest)).0
    };
    let alone = stage(&[&mst]);
    refusal(
        &run(&data, "7", "tables", &[&alone, "1"]),
        "the file ACERVO.xrf is not in this set",
    );

    let base = stage(&[&mst, &xrf]);
    let listed = success(&run(&data, "7", "tables", &["--member", "1", &base, "1"]));
    let report = &listed["report"];
    assert_eq!(report["reader"], "isis");
    assert_eq!(report["text"], json!({"code": "cp850", "separator": "|"}));
    assert_eq!(
        report["tables"][0],
        json!({"name": "ACERVO", "rows": 2, "lists": ["10", "10^1", "4^a", "4^b"],
               "columns": ["mfn", "4^a", "4^b", "10", "10^1", "18"], "primary_key": ["mfn"]})
    );
    assert_eq!(report["tables"][1]["name"], "ACERVO.4");
    assert!(!listed.to_string().contains("Lima"));

    let set = |extra: &[&str]| {
        let rest = [&["--member", "1", &base, "1"], extra].concat();
        run(&data, "7", "table-set", &rest)
    };
    // The field of the copies is in a table whose name has a dot.
    let chosen = [
        "ACERVO",
        "ACERVO.4",
        "--leave-out",
        "ACERVO.10^1",
        "--leave-out",
        "ACERVO.4.4^b",
    ];
    let (batch, manifest) = staged(&set(&chosen));
    let written = &manifest["members"][0]["extraction"];
    assert_eq!(written["left_out"], json!(["10^1"]));
    assert_eq!(written["lists"], json!([2, 3, 4]));
    assert_eq!(written["companions"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["members"][1]["name"], "ACERVO.4.csv");
    refusal(
        &set(&["ACERVO", "--text", "utf8"]),
        "table ACERVO, column 10^1, row 1: the text is not UTF-8",
    );

    let subject = ["--subject", "1", &batch, "1"];
    let proposed = success(&run(&data, "7", "propose", &subject));
    let members = &proposed["report"]["proposal"]["recipe"]["source"]["members"];
    assert_eq!(members[0]["columns"][3]["separator"], "|");
    assert!(members[0]["columns"][4].get("separator").is_none());
    assert_eq!(members[1]["primary_key"], json!([1, 2]));
    assert_eq!(
        members[1]["foreign_keys"],
        json!([{"columns": [1], "member": 1, "key": [1]}])
    );

    // And the records reach the catalog, each author of the list by itself.
    let mut recipe = proposed["report"]["proposal"]["recipe"].clone();
    recipe["version"] = json!(3);
    recipe["mapping"] = json!({"subject": 1, "columns": [
        {"position": 1, "target": "preserve"}, {"position": 2, "target": "preserve"},
        {"position": 3, "target": "preserve"}, {"position": 4, "target": "link"},
        {"position": 5, "target": "Work.title"}
    ], "links": [{"role": "contribution", "member": 1, "heading": 4, "kind": "person",
                  "primary": true}]});
    recipe["source"]["members"].as_array_mut().unwrap().pop();
    let path = file("recipe.json", recipe.to_string().as_bytes());
    let write = |extra: &[&str]| {
        let rest = [&["--write"], extra, &[batch.as_str(), "1", &path]].concat();
        success(&run(&data, "7", "recipe", &rest))
    };
    let review = write(&[]);
    write(&["--approve", review["stamp"].as_str().unwrap()]);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM works"), 2);
    assert_eq!(
        count("SELECT count(*) FROM works WHERE title = 'Educação no campo'"),
        1
    );
    assert_eq!(count("SELECT count(*) FROM contributions"), 2);
}
