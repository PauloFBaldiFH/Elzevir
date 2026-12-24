// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent fixture expectations for the seven native class selections.
#[path = "combined_oracle.rs"]
mod combined_oracle;
#[path = "cutover.rs"]
mod cutover;
use super::{registration::*, *};
use elzevir_app::import::authority::digest;
use rusqlite::Connection;
use serde_json::{Value, json};

#[test]
fn all_seven_native_selections_write_only_approved_classes_and_replay() {
    run_selections(Source::Members);
}

#[test]
fn seven_native_selections_from_one_copy_dump_preserve_links_evidence_and_replay() {
    run_selections(Source::Dump);
}

#[test]
fn seven_native_selections_from_one_mariadb_dump_keep_registrations_private_and_replay() {
    run_selections(Source::MariaDb);
}

#[test]
fn relational_copy_seven_selections_then_separate_circulation() {
    run_selections(Source::CopyTables);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Combined,
    CopyTables,
    Members,
    Dump,
    MariaDb,
}

impl Source {
    fn bind_catalog(self, cmd: &mut Command, sha: &str, path: &Path) {
        cmd.args(["--catalog-sha256", sha]);
        match self {
            Self::Members => (),
            Self::Dump => {
                cmd.arg("--catalog-copy").arg(path);
            }
            Self::Combined | Self::CopyTables | Self::MariaDb => {
                cmd.arg("--catalog-mapping").arg(path);
            }
        }
    }

    fn catalog_mapping(self) -> &'static str {
        match self {
            Self::Members => "",
            Self::Dump => CATALOG_COPY,
            Self::MariaDb => CATALOG_VALUES,
            Self::Combined | Self::CopyTables => CATALOG_TABLES,
        }
    }
}

fn run_selections(source: Source) {
    for (catalog, patrons, authorities) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ] {
        verify_selection(source, catalog, patrons, authorities);
    }
}

fn command(data: &Path, step: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    cmd.args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", "2"]);
    cmd
}

const CATALOG_COPY: &str = r#"{"table":"editions","column":"payload"}"#;
const CATALOG_VALUES: &str = r#"{"mariadb":{"descriptions":{"table":"editions","key":"eid","xml":"payload"},"items":{"table":"copies","key":"cid","parent":"edition","barcode":"label","home":"owner","holding":"location","policy":"kind"}}}"#;
const CATALOG_TABLES: &str = r#"{"copy":{"descriptions":{"table":"editions","key":"eid","xml":"payload"},"items":{"table":"copies","key":"cid","parent":"edition","barcode":"label","home":"owner","holding":"location","policy":"kind"}}}"#;
const COPY_TABLES: &[u8] =
    include_bytes!("../../../elzevir-store/tests/data/import-v4/native-relational-copy.sql");
const VALUES: &[u8] =
    include_bytes!("../../../elzevir-store/tests/data/import-v4/native-values.sql");
const DUMP: &[u8] = include_bytes!("../../../elzevir-store/tests/data/import-v4/native-mixed.sql");

struct Sources {
    id: String,
    catalog_digest: String,
    patron_plan: String,
    authority_plan: String,
}

fn stage_sources(source: Source, data: &Path, db: &Connection) -> Sources {
    let mut stage = command(data, "stage-set");
    stage.args(["--origin", "matrix"]);
    let mut patron = json!({"version":1,"agency":"legacy","enrolled":"2026-01-01","branch":1,"category":1,
        "columns":["external_id","cardnumber","surname"]});
    let fields = patron.as_object_mut().unwrap();
    let (catalog_digest, authority) = match source {
        Source::MariaDb => {
            add_catalog_registries(db);
            let path = data.join("one.sql");
            std::fs::write(&path, VALUES).unwrap();
            stage.arg(path);
            let sha = digest(VALUES);
            fields.insert("source_sha256".into(), json!(sha));
            fields.insert(
                "columns".into(),
                json!(["external_id", "cardnumber", "surname", "omit"]),
            );
            fields.insert(
                "mariadb".into(),
                json!({"table":"people","columns":["key_id","card","family","private_data"]}),
            );
            let authority = json!({"version":1,"reader":"mariadb_marcxml","source_sha256":sha,
                "mariadb":{"table":"headings","column":"payload"}});
            (sha, authority)
        }
        Source::Dump | Source::CopyTables | Source::Combined => {
            add_catalog_registries(db);
            let dump = match source {
                Source::Dump => DUMP,
                Source::Combined => combined_oracle::SQL,
                _ => COPY_TABLES,
            };
            let path = data.join("one.sql");
            std::fs::write(&path, dump).unwrap();
            stage.arg(path);
            let sha = digest(dump);
            fields.insert("source_sha256".into(), json!(sha));
            fields.insert(
                "copy".into(),
                json!({"table":"registrations","columns":["id","card","name"]}),
            );
            let authority = json!({"version":1,"reader":"copy_marcxml","source_sha256":sha,
                "copy":{"table":"headings","column":"payload"}});
            (sha, authority)
        }
        Source::Members => {
            let csv = b"id,card,name\n001,9001,PrivateSurname\n";
            let xml = include_bytes!("../../../elzevir-store/tests/data/import-v4/authorities.xml");
            for (name, bytes) in [
                ("patrons.csv", csv.as_slice()),
                ("authorities.xml", xml.as_slice()),
            ] {
                let path = data.join(name);
                std::fs::write(&path, bytes).unwrap();
                stage.arg(path);
            }
            fields.insert("source_sha256".into(), json!(digest(csv)));
            fields.insert("encoding".into(), json!("utf8"));
            fields.insert("delimiter".into(), json!("comma"));
            (
                stage_catalog(data, db, &mut stage),
                json!({"version":1,"reader":"marcxml","source_sha256":digest(xml)}),
            )
        }
    };
    let staged = stage.output().unwrap();
    assert!(staged.status.success(), "{staged:?}");
    let stdout = String::from_utf8(staged.stdout).unwrap();
    Sources {
        id: stdout.split_whitespace().nth(1).unwrap().to_owned(),
        catalog_digest,
        patron_plan: patron.to_string(),
        authority_plan: authority.to_string(),
    }
}

fn verify_selection(source: Source, catalog: bool, patrons: bool, authorities: bool) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let path = data.join("elzevir.db");
    add_patron_registries(&path);
    let db = Connection::open(path).unwrap();
    let Sources {
        id,
        catalog_digest,
        patron_plan,
        authority_plan,
    } = stage_sources(source, data, &db);
    let mapping = data.join("catalog-mapping.json");
    std::fs::write(&mapping, source.catalog_mapping()).unwrap();
    let p = data.join("p.json");
    let a = data.join("a.json");
    std::fs::write(&p, &patron_plan).unwrap();
    std::fs::write(&a, &authority_plan).unwrap();
    let cli = |c: bool, p_selected: bool, a_selected: bool, stamp: Option<&str>| {
        let mut cmd = command(data, "register-selected");
        cmd.args([id.as_str(), "1"]);
        if c {
            source.bind_catalog(&mut cmd, &catalog_digest, &mapping);
        }
        if p_selected {
            cmd.arg("--plan").arg(&p);
        }
        if a_selected {
            cmd.arg("--authority-plan").arg(&a);
        }
        if let Some(stamp) = stamp {
            cmd.args(["--confirm", stamp]);
        }
        cmd.output().unwrap()
    };
    let review = || {
        let result = cli(catalog, patrons, authorities, None);
        assert!(result.status.success(), "{result:?}");
        assert!(!String::from_utf8_lossy(&result.stdout).contains("PrivateSurname"));
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    assert!(!cli(false, false, false, None).status.success());
    let first = review();
    let size = if source == Source::Combined { 2 } else { 1 };
    let verify = if source == Source::Combined {
        combined_oracle::rows
    } else {
        verify_native_rows
    };
    verify_review(&first, catalog, patrons, authorities, size);
    let stamp = first.get("stamp").unwrap().as_str().unwrap();
    // Change the selection without authorizing a new review.
    assert!(
        !cli(!catalog, patrons, authorities, Some(stamp))
            .status
            .success()
    );
    verify(&db, false, false, false);
    if source != Source::Members && catalog && patrons && authorities {
        let confirm = || cli(true, true, true, Some(stamp));
        if source == Source::Dump {
            verify_copy_mapping(&db, &mapping, confirm);
        } else if source == Source::MariaDb {
            verify_patron_mapping(&db, &p, &patron_plan, confirm);
        }
        verify_joint_rollback(&db, confirm);
    }
    let binding = (catalog_digest.as_str(), source.catalog_mapping());
    confirm_registrations_on_staff(
        data,
        &id,
        if patrons { &patron_plan } else { "" },
        if authorities { &authority_plan } else { "" },
        stamp,
        if catalog { binding } else { ("", "") },
    );
    verify(&db, catalog, patrons, authorities);
    if authorities && matches!(source, Source::Dump | Source::CopyTables | Source::Combined) {
        verify_copy_evidence(&db, &catalog_digest);
    }
    let replay = review();
    verify_replay(&replay, catalog, patrons, authorities, size);
    let result = cli(
        catalog,
        patrons,
        authorities,
        replay.get("stamp").unwrap().as_str(),
    );
    assert!(result.status.success(), "{result:?}");
    verify(&db, catalog, patrons, authorities);
    if source == Source::Combined {
        let classes = (catalog, patrons, authorities);
        combined_oracle::circulation(data, &db, &id, &catalog_digest, classes);
    }
    if source == Source::CopyTables && catalog && patrons && authorities {
        verify_separate_loan(data, &db, &id, &catalog_digest);
    }
    // Catalog-only selection can resolve authorities already present in the institution.
    if authorities && !patrons && !catalog {
        add_catalog_to_authorities(cli);
        verify(&db, true, false, true);
    }
}

fn add_catalog_to_authorities(
    cli: impl Fn(bool, bool, bool, Option<&str>) -> std::process::Output,
) {
    let result = cli(true, false, false, None);
    assert!(result.status.success(), "{result:?}");
    let review: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(*review.pointer("/catalog/pending_headings").unwrap(), 1);
    assert!(
        cli(true, false, false, review.get("stamp").unwrap().as_str())
            .status
            .success()
    );
}

fn loan_plan(sha: &str) -> Value {
    json!({"version":1,"source_sha256":sha,"loan_agency":"desk",
        "patron_agency":"legacy","item_system":"relational.item","branch":1,"return_branch":1,
        "open_status":"lent","returned_status":"back",
        "copy":{"table":"loans_archive","columns":["event","reader","copy","state","checkout",
            "due","checkin","renewals","renewed","on_site","private_note"]},
        "columns":["loan","patron","item","status","issued","due","returned","renewals","renewed","on_site","omit"]})
}

fn verify_separate_loan(data: &Path, db: &Connection, id: &str, sha: &str) {
    let path = data.join("movement.json");
    let plan = loan_plan(sha);
    std::fs::write(&path, plan.to_string()).unwrap();
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM loans"), 0);
    for committed in [0, 1] {
        let mut cli = command(data, "movements");
        cli.args([id, "1", "--plan"]).arg(&path);
        let out = cli.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("private-desk-note"));
        let review: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(*review.get("already_imported").unwrap(), committed);
        let stamp = review.get("stamp").unwrap().as_str().unwrap();
        let result = cli.args(["--confirm", stamp]).output().unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            count(
                "SELECT count(*) FROM loans l JOIN patrons p ON p.id=l.patron_id
            JOIN items i ON i.id=l.item_id WHERE p.cardnumber='9001' AND i.barcode='copy1'"
            ),
            1
        );
        assert_eq!(count("SELECT count(*) FROM movement_receipts"), 1);
    }
}

fn verify_patron_mapping(
    db: &Connection,
    path: &Path,
    plan: &str,
    confirm: impl Fn() -> std::process::Output,
) {
    // Equivalent rows do not authorize a different source recipe.
    let mut changed: Value = serde_json::from_str(plan).unwrap();
    for pointer in ["/mariadb/columns", "/columns"] {
        changed
            .pointer_mut(pointer)
            .unwrap()
            .as_array_mut()
            .unwrap()
            .swap(0, 1);
    }
    std::fs::write(path, changed.to_string()).unwrap();
    assert!(!confirm().status.success());
    assert_rolled_back(db);
    std::fs::write(path, plan).unwrap();
}

fn verify_copy_mapping(
    db: &Connection,
    mapping: &Path,
    confirm: impl Fn() -> std::process::Output,
) {
    // Both columns contain identical XML. Approval still binds the operator's selected column.
    std::fs::write(mapping, CATALOG_COPY.replace("payload", "mirror")).unwrap();
    assert!(!confirm().status.success());
    assert_rolled_back(db);
    std::fs::write(mapping, CATALOG_COPY).unwrap();
}

fn verify_joint_rollback(db: &Connection, confirm: impl Fn() -> std::process::Output) {
    db.execute_batch("CREATE TRIGGER injected BEFORE INSERT ON items WHEN NEW.barcode IN ('copy2','000012') BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(!confirm().status.success());
    assert_rolled_back(db);
    db.execute_batch("DROP TRIGGER injected").unwrap();
}

fn verify_copy_evidence(db: &Connection, dump_digest: &str) {
    let (sha, bytes): (String, Vec<u8>) = db
        .query_row(
            "SELECT sha256,original FROM authority_documents",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(sha, digest(&bytes));
    let expected: Vec<_> = std::str::from_utf8(DUMP)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("<record"))
        .map(|line| line.split_once('\t').unwrap().0.replace(r"\n", "\n"))
        .collect();
    assert_eq!(expected.len(), 2);
    let mut framed = Vec::new();
    for (index, xml) in expected.iter().enumerate() {
        framed.extend_from_slice(&u32::try_from(xml.len()).unwrap().to_be_bytes());
        let (offset, length, recipe): (i64,i64,String) = db.query_row(
            "SELECT e.offset,e.original_length,e.mapping FROM authority_evidence e JOIN authority_nodes n ON n.id=e.node_id WHERE n.external_id=?1 AND e.document=?2",
            rusqlite::params![format!("A{}",index+1),sha], |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(
            (offset, length),
            (
                i64::try_from(framed.len()).unwrap(),
                i64::try_from(xml.len()).unwrap()
            )
        );
        let plan: Value = serde_json::from_str(&recipe).unwrap();
        assert_eq!(*plan.get("source_sha256").unwrap(), dump_digest);
        assert_eq!(
            *plan.get("copy").unwrap(),
            json!({"table":"headings","column":"payload"})
        );
        framed.extend_from_slice(xml.as_bytes());
    }
    assert_eq!(bytes, framed);
}

fn verify_native_rows(db: &Connection, catalog: bool, patrons: bool, authorities: bool) {
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let c = i64::from(catalog);
    let p = i64::from(patrons);
    let a = i64::from(authorities);
    assert_eq!(count("SELECT count(*) FROM instances"), c);
    assert_eq!(count("SELECT count(*) FROM items"), 2 * c);
    assert_eq!(
        count(
            "SELECT count(*) FROM items i JOIN instances b ON i.instance_id=b.id WHERE i.barcode IN ('copy1','copy2') AND b.title='Synthetic record'"
        ),
        2 * c
    );
    assert_eq!(count("SELECT count(*) FROM patrons"), p);
    assert_eq!(
        count("SELECT count(*) FROM patrons WHERE cardnumber='9001' AND surname='PrivateSurname'"),
        p
    );
    assert_eq!(
        count("SELECT count(*) FROM patron_origins WHERE origin='matrix' AND external_id='001'"),
        p
    );
    assert_eq!(count("SELECT count(*) FROM authority_nodes"), 2 * a);
    assert_eq!(
        count(
            "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id WHERE n.external_id='A1'"
        ),
        c * a
    );
    assert_eq!(count("SELECT count(*) FROM authority_documents"), a);
}

fn verify_review(first: &Value, catalog: bool, patrons: bool, authorities: bool, size: usize) {
    for (class, selected, count) in [
        ("catalog", catalog, size),
        ("patrons", patrons, size),
        ("authorities", authorities, 2),
    ] {
        assert_eq!(
            first.get(class).and_then(|r| r.get("create")),
            selected.then_some(&json!(count)),
            "{first}"
        );
    }
    if catalog {
        assert_eq!(
            *first.pointer("/catalog/pending_headings").unwrap(),
            if authorities { 1 } else { 2 }
        );
    }
}

fn verify_replay(replay: &Value, catalog: bool, patrons: bool, authorities: bool, size: usize) {
    for (class, selected, count, field) in [
        ("catalog", catalog, size, "previously_imported"),
        ("patrons", patrons, size, "unchanged"),
        ("authorities", authorities, 2, "unchanged"),
    ] {
        if selected {
            assert_eq!(*replay.get(class).unwrap().get(field).unwrap(), count);
            assert_eq!(*replay.get(class).unwrap().get("create").unwrap(), 0);
        }
    }
}

/// The source and cell digests come from independent decoding of the pinned dump.
#[test]
#[ignore = "full-size sanitized MariaDB cutover rehearsal"]
fn reviewed_mariadb_authority_from_the_full_koha_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let file = unpack_koha_snapshot(root.path())
        .expect("set ELZEVIR_TEST_KOHA_DUMP to the pinned sanitized dump");
    mariadb_roundtrip(
        root.path(),
        &file,
        "auth_header",
        "marcxml",
        "6eda6caf001b81b022030f39296a9c5b1f590392a99a109068af81e48bbf67f1",
        "c85fe4a37b40a249ca3844cb08c5a538e3a9b6091a9dc9e2280075574921dae7",
    );
}

fn unpack_koha_snapshot(directory: &Path) -> std::io::Result<std::path::PathBuf> {
    let file = directory.join("snapshot.sql");
    let dump = std::env::var_os("ELZEVIR_TEST_KOHA_DUMP").map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../samples-import-tool/koha sql sample.gz")
        },
        std::path::PathBuf::from,
    );
    let gz = std::fs::File::open(dump)?;
    let mut sql = std::fs::File::create(&file)?;
    assert_eq!(
        std::io::copy(&mut flate2::read::MultiGzDecoder::new(gz), &mut sql)?,
        149_343_360
    );
    Ok(file)
}

#[test]
fn reviewed_mariadb_authority_from_an_operator_named_table() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("small.sql");
    let xml = r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>     nz  a22     n  4500</leader><controlfield tag="001">01</controlfield><controlfield tag="003">agency</controlfield><datafield tag="100" ind1="1" ind2=" "><subfield code="a">O'Brien</subfield></datafield></record>"#;
    let dump = format!(
        "/*!40101 SET NAMES utf8mb4 */;
        CREATE TABLE refs (x text, ref_code text);
        LOCK TABLES refs WRITE;
        /*!40000 ALTER TABLE refs DISABLE KEYS */;
        INSERT INTO refs VALUES ('{}','007');
        /*!40000 ALTER TABLE refs ENABLE KEYS */;
        UNLOCK TABLES;
        INSERT INTO accounts (x) VALUES ('private');
        /*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;",
        xml.replace('\\', "\\\\").replace('\'', "''")
    );
    std::fs::write(&file, &dump).unwrap();
    mariadb_roundtrip(
        root.path(),
        &file,
        "refs",
        "x",
        &digest(dump.as_bytes()),
        &digest(xml.as_bytes()),
    );
    // Repeat with a local column in another installation and compare CLI and staff approval.
    let data = root.path();
    let (id, sha) = stage_catalog_file(data, &file, digest(dump.as_bytes()));
    let plan = json!({"version":1,"reader":"mariadb_marcxml","source_sha256":sha,
        "mariadb":{"table":"refs","column":"x"},"local_references":{"marc21_9":"ref_code"}})
    .to_string();
    let path = data.join("local.json");
    std::fs::write(&path, &plan).unwrap();
    let output = command(data, "register-selected")
        .args([&id, "1", "--authority-plan"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let review: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        review["authorities"]["reconciliation"]["local_references"],
        json!({"linked":0,"already_linked":0,"missing":0})
    );
    confirm_registrations_on_staff(
        data,
        &id,
        "",
        &plan,
        review["stamp"].as_str().unwrap(),
        ("", ""),
    );
}

fn mariadb_roundtrip(
    data: &Path,
    file: &Path,
    table: &str,
    column: &str,
    sha: &str,
    original_sha: &str,
) {
    account(data);
    let stage = command(data, "stage-set")
        .args(["--origin", "snapshot"])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        stage.status.success(),
        "{}",
        String::from_utf8_lossy(&stage.stderr)
    );
    let staged = std::str::from_utf8(&stage.stdout).unwrap();
    let id = staged.split_whitespace().nth(1).unwrap();
    let plan = json!({"version":1,"reader":"mariadb_marcxml","source_sha256":sha,"mariadb":{"table":table,"column":column}}).to_string();
    let path = data.join("authority.json");
    std::fs::write(&path, &plan).unwrap();
    let review = || {
        let output = command(data, "register-selected")
            .args([id, "1", "--authority-plan"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let first = review();
    assert_eq!(first.pointer("/authorities/create"), Some(&json!(1)));
    confirm_registrations_on_staff(
        data,
        id,
        "",
        &plan,
        first.get("stamp").and_then(Value::as_str).unwrap(),
        ("", ""),
    );
    let db = Connection::open(data.join("elzevir.db")).unwrap();
    let (bytes, stored): (Vec<u8>, String) = db
        .query_row(
            "SELECT d.original,e.mapping FROM authority_documents d
        JOIN authority_evidence e ON e.document=d.sha256 JOIN authority_nodes n ON n.id=e.node_id
        JOIN agents a ON a.id=n.agent_id WHERE n.origin='snapshot'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let (length, cell) = bytes.split_at(4);
    assert_eq!(length, u32::try_from(cell.len()).unwrap().to_be_bytes());
    assert_eq!(digest(cell), original_sha);
    assert_eq!(
        serde_json::from_str::<Value>(&stored).unwrap(),
        serde_json::from_str::<Value>(&plan).unwrap()
    );
    for t in ["instances", "items", "patrons", "loans"] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    assert_eq!(review().pointer("/authorities/unchanged"), Some(&json!(1)));
}

#[test]
#[ignore = "full-size sanitized MariaDB dependency review"]
fn catalog_dependency_review_counts_all_external_items_in_the_koha_snapshot() {
    let root = tempfile::tempdir().unwrap();
    let file = unpack_koha_snapshot(root.path())
        .expect("set ELZEVIR_TEST_KOHA_DUMP to the pinned sanitized dump");
    review_mariadb_catalog(
        root.path(),
        &file,
        "6eda6caf001b81b022030f39296a9c5b1f590392a99a109068af81e48bbf67f1",
        (18_919, 30_034, 0, 171_132),
    );
}

#[test]
fn catalog_dependency_review_in_staff_agrees_with_cli_for_mariadb() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("sample.sql");
    let sql = b"INSERT INTO items (itemnumber,biblionumber) VALUES ('01','03'),('02','3');
        INSERT INTO biblio_metadata (biblionumber) VALUES ('03');
        INSERT INTO other (notes) VALUES ('private-test-value');";
    std::fs::write(&file, sql).unwrap();
    review_mariadb_catalog(root.path(), &file, &digest(sql), (1, 1, 1, 1));
}

fn review_mariadb_catalog(data: &Path, file: &Path, sha: &str, counts: (u64, u64, u64, u64)) {
    account(data);
    let staged = command(data, "stage-set")
        .args(["--origin", "source"])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        staged.status.success(),
        "{}",
        String::from_utf8_lossy(&staged.stderr)
    );
    let staged = std::str::from_utf8(&staged.stdout).unwrap();
    let id = staged.split_whitespace().nth(1).unwrap();
    let plan = r#"{"version":1,"reader":"mariadb_values","descriptions":{"table":"biblio_metadata","id":"biblionumber"},"items":{"table":"items","id":"itemnumber","description":"biblionumber"}}"#;
    let path = data.join("catalog-keys.json");
    std::fs::write(&path, plan).unwrap();
    let output = command(data, "mixed-review")
        .args([id, "1", "--sha256", sha, "--class", "catalog", "--plan"])
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cli: Value = serde_json::from_slice(&output.stdout).unwrap();
    for (pointer, n) in [
        ("/report/descriptions/ready", counts.0),
        ("/report/descriptions/pending", 0),
        ("/report/items/ready", counts.1),
        ("/report/items/pending", counts.2),
        ("/report/outside_selection", counts.3),
    ] {
        assert_eq!(
            cli.pointer(pointer).and_then(Value::as_u64),
            Some(n),
            "{pointer}"
        );
    }
    let (_server, addr) = start(data);
    let cookie = sign_in(addr, "bia");
    let batch = format!("{IMPORT}/{id}");
    let page = request(addr, "GET", &batch, &format!("Cookie: {cookie}\r\n"), "");
    let plan = elzevir_web_templates::url_encode(plan);
    let page = form(
        addr,
        &format!("{batch}/dependencias"),
        &cookie,
        &format!(
            "csrf={}&revision=1&digest={sha}&catalog=on&plan={plan}",
            csrf(&page)
        ),
    );
    assert_status(&page, 200);
    assert_eq!(header(&page, "cache-control"), "no-store");
    let raw = page
        .split_once("<pre>")
        .unwrap()
        .1
        .split_once("</pre>")
        .unwrap()
        .0
        .replace("&#34;", "\"");
    assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), cli);
    assert!(!page.contains("private-test-value"));
    let db = Connection::open(data.join("elzevir.db")).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT (SELECT count(*) FROM instances) + (SELECT count(*) FROM items)",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn mariadb_relational_catalog_confirms_on_staff_and_replays_with_external_keys() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let path = data.join("elzevir.db");
    add_patron_registries(&path);
    let db = Connection::open(path).unwrap();
    add_catalog_registries(&db);
    let xml = "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Example</subfield></datafield></record>";
    let sql = format!(
        "INSERT INTO copies (cid,edition,label,owner,location,kind) VALUES ('0001','X','scan','B','B','BK');\nINSERT INTO editions (eid,payload) VALUES ('X','{xml}');"
    );
    let mapping = CATALOG_VALUES;
    let plan = data.join("catalog.json");
    std::fs::write(&plan, mapping).unwrap();
    let stage = |sql: &str| stage_relational_catalog(data, sql);
    let run =
        |batch: &(String, String), stamp: Option<&str>| register_catalog(data, batch, &plan, stamp);
    let batch = stage(&sql);
    let first = run(&batch, None);
    assert!(first.status.success(), "{first:?}");
    let review: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(review["catalog"]["items"], 1);
    let stamp = review["stamp"].as_str().unwrap();
    db.execute_batch("CREATE TRIGGER stop_item BEFORE INSERT ON items BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(!run(&batch, Some(stamp)).status.success());
    db.execute_batch("DROP TRIGGER stop_item").unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM instances", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    confirm_registrations_on_staff(data, &batch.0, "", "", stamp, (&batch.1, mapping));
    assert_eq!(
        db.query_row("SELECT original FROM original_records", [], |r| r
            .get::<_, Vec<u8>>(0))
            .unwrap(),
        xml.as_bytes()
    );
    let export = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["export", "--data-dir"])
        .arg(data)
        .output()
        .unwrap();
    assert!(export.status.success(), "{export:?}");
    let record =
        elzevir_marc::RecordRef::parse(&export.stdout, &elzevir_marc::Limits::default()).unwrap();
    let field = record
        .fields_with_tag(elzevir_marc::Tag::new(*b"952"))
        .next()
        .unwrap();
    assert_eq!(field.subfield_values(b'p').next(), Some(b"scan".as_slice()));
    assert_eq!(db.query_row("SELECT i.barcode FROM items i JOIN item_origins k ON k.item_id=i.id WHERE k.external_id='0001'",[],|r|r.get::<_,String>(0)).unwrap(),"scan");
    let replay: Value = serde_json::from_slice(&run(&batch, None).stdout).unwrap();
    assert_eq!(replay["catalog"]["previously_imported"], 1);
    assert!(run(&batch, replay["stamp"].as_str()).status.success());
    for changed in [
        sql.replace("INSERT INTO copies (cid,edition,label,owner,location,kind) VALUES ('0001','X','scan','B','B','BK')",
            "CREATE TABLE copies (cid text,edition text,label text,owner text,location text,kind text)"),
        sql.replace("0001", "0002"),
        sql.replace("'scan'", "'other'"),
        sql.replace("Example", "Changed"),
        sql.replace("'0001','X'", "'0001','orphan'"),
    ] {
        assert!(!run(&stage(&changed), None).status.success());
    }
}

#[test]
fn mariadb_catalog_pages_resume_after_restart_and_rollback() {
    verify_catalog_pages("mariadb");
}

#[test]
fn relational_copy_catalog_pages_resume_after_restart_and_rollback() {
    verify_catalog_pages("copy");
}

/// Both pages, one of them asked again after it failed, are one numbered import
/// (undoing-an-import.md, item 2).
fn assert_one_mixed_import(db: &Connection) {
    assert_eq!(
        db.query_row(
            "SELECT group_concat(i.way || ' ' || i.origin || ' ' || b.asked || ' ' || b.changed
                        || ' ' || (b.finished_at IS NOT NULL))
             FROM import_batches i JOIN operation_batches b ON b.id = i.batch_id",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "mixed pages 2 2 1"
    );
}

fn verify_catalog_pages(reader: &str) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let path = data.join("elzevir.db");
    add_patron_registries(&path);
    let db = Connection::open(path).unwrap();
    add_catalog_registries(&db);
    let xml = "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nam a2200000 a 4500</leader><datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">Page</subfield></datafield></record>";
    // A large, unrelated table takes the source past the single-transaction byte bound.
    let filler = "x".repeat(940);
    let sql = if reader == "copy" {
        format!(
            "COPY copies (cid,parent,bc,h,b,p) FROM stdin;\nj\tB\tsecond\tB\tB\tBK\ni\tA\tfirst\tB\tB\tBK\n\\.\nCOPY books (id,xml) FROM stdin;\nB\t{xml}\nA\t{xml}\n\\.\nCOPY unrelated (value) FROM stdin;\n{}\\.\n",
            format!("{filler}\n").repeat(9000)
        )
    } else {
        let mut sql = format!(
            "INSERT INTO copies (cid,parent,bc,h,b,p) VALUES ('j','B','second','B','B','BK'),('i','A','first','B','B','BK'); INSERT INTO books (id,xml) VALUES ('B','{xml}'),('A','{xml}');\n"
        );
        sql.push_str(&format!("INSERT INTO unrelated (value) VALUES ('{filler}');\n").repeat(9000));
        sql
    };
    let source = data.join("pages.sql");
    std::fs::write(&source, &sql).unwrap();
    let sha = digest(sql.as_bytes());
    let stage = command(data, "stage-set")
        .args(["--origin", "pages"])
        .arg(source)
        .output()
        .unwrap();
    assert!(stage.status.success(), "{stage:?}");
    let id = String::from_utf8(stage.stdout)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();
    let mapping = r#"{"mariadb":{"page_size":1,"descriptions":{"table":"books","key":"id","xml":"xml"},"items":{"table":"copies","key":"cid","parent":"parent","barcode":"bc","home":"h","holding":"b","policy":"p"}}}"#;
    let mapping = mapping.replace("mariadb", reader);
    let plan = data.join("mapping.json");
    std::fs::write(&plan, &mapping).unwrap();
    let run = |stamp: Option<&str>| {
        let mut c = command(data, "register-selected");
        c.args([&id, "1", "--catalog-sha256", &sha, "--catalog-mapping"])
            .arg(&plan);
        if let Some(stamp) = stamp {
            c.args(["--confirm", stamp]);
        }
        c.output().unwrap()
    };
    let review = || {
        let out = run(None);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let first = review();
    assert_eq!(
        *first.pointer("/catalog/page").unwrap(),
        json!({"committed":0,"end":1,"total":2})
    );
    let first_stamp = first.get("stamp").unwrap().as_str().unwrap();
    assert!(run(Some(first_stamp)).status.success());
    assert!(!run(Some(first_stamp)).status.success());
    let changed_mapping =
        mapping.replace(r#""home":"h","holding":"b""#, r#""home":"b","holding":"h""#);
    std::fs::write(&plan, changed_mapping).unwrap();
    let refused = run(None);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("mapping changed"));
    let resized = mapping.replace("page_size\":1", "page_size\":2");
    std::fs::write(&plan, &resized).unwrap();
    let original = data.join("imports").join(&id).join("original");
    let preserved = std::fs::read(&original).unwrap();
    let mut damaged = preserved.clone();
    *damaged.last_mut().unwrap() = b' ';
    std::fs::write(&original, damaged).unwrap();
    assert!(!run(None).status.success());
    std::fs::write(&original, preserved).unwrap();
    let second = review();
    assert_eq!(
        *second.pointer("/catalog/page").unwrap(),
        json!({"committed":1,"end":2,"total":2})
    );
    let second_stamp = second.get("stamp").unwrap().as_str().unwrap();
    db.execute_batch("CREATE TRIGGER refuse_second BEFORE UPDATE OF committed ON import_catalog_cursors BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(!run(Some(second_stamp)).status.success());
    db.execute_batch("DROP TRIGGER refuse_second").unwrap();
    assert_eq!(review(), second);
    confirm_registrations_on_staff(data, &id, "", "", second_stamp, (&sha, &resized));
    assert_eq!(
        *review().pointer("/catalog/page").unwrap(),
        json!({"committed":2,"end":2,"total":2})
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_one_mixed_import(&db);
}

#[test]
#[ignore = "full-size sanitized MariaDB catalog page"]
fn catalog_pages_report_the_missing_barcode_in_the_full_koha_snapshot() {
    use elzevir_app::import::joint_catalog::{MAX_RECORDS, RelationalMapping, project_page};
    use elzevir_app::koha_types::TypeTranslations;
    use std::collections::BTreeSet;
    let root = tempfile::tempdir().unwrap();
    let (path, _) = cutover::snapshot(root.path());
    let mut binding = cutover::mapping();
    let mapping = RelationalMapping::MariaDb(serde_json::from_value(binding.clone()).unwrap());
    let open = || {
        std::fs::File::open(&path)
            .map(std::io::BufReader::new)
            .map_err(|_| "missing fixture".to_owned())
    };
    assert_eq!(
        mapping.read_page(open, 0).err().as_deref(),
        Some("MariaDB VALUES at byte 137096022: missing mapped item barcode")
    );
    binding["items"]["preserve_null_barcodes"] = json!(true);
    let mapping = RelationalMapping::MariaDb(serde_json::from_value(binding).unwrap());
    let mut committed = 0;
    let mut previous = None;
    let mut item_keys = BTreeSet::new();
    let mut missing = Vec::new();
    while committed < 18_919 {
        let (page, rows) = mapping.read_page(open, committed).unwrap();
        assert_eq!(page.total, 18_919);
        assert_eq!(page.committed, committed);
        assert_eq!(page.end, (committed + MAX_RECORDS).min(page.total));
        assert_eq!(page.source_without_barcode, Some(24));
        let units = project_page(rows, "rehearsal", TypeTranslations::default()).unwrap();
        assert_eq!(units.len(), page.end - committed);
        for (index, unit) in units.into_iter().enumerate() {
            let keys = unit.keys.unwrap();
            assert!(previous.as_ref().is_none_or(|key| key < &keys.description));
            previous = Some(keys.description);
            let items = unit.record.items.marc();
            assert_eq!(keys.items.len(), items.len());
            for (key, item) in keys.items.into_iter().zip(items) {
                assert!(item_keys.insert(key));
                if item.barcode.is_none() {
                    missing.push(committed + index);
                }
            }
        }
        committed = page.end;
    }
    assert_eq!(item_keys.len(), 30_034);
    assert_eq!(missing.len(), 24);
    assert_eq!(missing.first(), Some(&4179));
}

fn stage_relational_catalog(data: &Path, sql: &str) -> (String, String) {
    let path = data.join("selection.sql");
    std::fs::write(&path, sql).unwrap();
    stage_catalog_file(data, &path, digest(sql.as_bytes()))
}

fn stage_catalog_file(data: &Path, path: &Path, sha: String) -> (String, String) {
    let output = command(data, "stage-set")
        .args(["--origin", "matrix"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    (
        String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned(),
        sha,
    )
}

fn register_catalog(
    data: &Path,
    (id, sha): &(String, String),
    plan: &Path,
    stamp: Option<&str>,
) -> std::process::Output {
    let mut cmd = command(data, "register-selected");
    cmd.args([id, "1", "--catalog-sha256", sha, "--catalog-mapping"])
        .arg(plan);
    if let Some(s) = stamp {
        cmd.args(["--confirm", s]);
    }
    cmd.output().unwrap()
}

#[test]
fn relational_null_barcodes_require_consent_and_keep_separate_native_identities() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path();
    account(data);
    add_patron_registries(&data.join("elzevir.db"));
    let db = Connection::open(data.join("elzevir.db")).unwrap();
    add_catalog_registries(&db);
    let sql = r#"INSERT INTO books (id,xml) VALUES ('volume','<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><datafield tag="245" ind1="0" ind2="0"><subfield code="a">Example</subfield></datafield></record>');
    INSERT INTO stock (id,parent,bc,h,b,p) VALUES ('01','volume',NULL,'B','B','BK'),('02','volume',NULL,'B','B','BK'),('03','volume','scan','B','B','BK');"#;
    let batch = stage_relational_catalog(data, sql);
    let file = data.join("binding.json");
    let mut mapping = json!({"mariadb":{"descriptions":{"table":"books","key":"id","xml":"xml"},
        "items":{"table":"stock","key":"id","parent":"parent","barcode":"bc","home":"h","holding":"b","policy":"p"}}});
    std::fs::write(&file, mapping.to_string()).unwrap();
    let run = |stamp: Option<&str>| register_catalog(data, &batch, &file, stamp);
    assert!(!run(None).status.success());
    mapping["mariadb"]["items"]["preserve_null_barcodes"] = json!(true);
    std::fs::write(&file, mapping.to_string()).unwrap();
    let review = run(None);
    assert!(review.status.success(), "{review:?}");
    let review: Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["catalog"]["without_barcode"], 2);
    confirm_registrations_on_staff(
        data,
        &batch.0,
        "",
        "",
        review["stamp"].as_str().unwrap(),
        (&batch.1, &mapping.to_string()),
    );
    let export = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["export", "--data-dir"])
        .arg(data)
        .output()
        .unwrap();
    assert!(export.status.success(), "{export:?}");
    let record =
        elzevir_marc::RecordRef::parse(&export.stdout, &elzevir_marc::Limits::default()).unwrap();
    let codes: Vec<_> = record
        .fields_with_tag(elzevir_marc::Tag::new(*b"952"))
        .map(|f| f.subfield_values(b'p').next())
        .collect();
    assert_eq!(codes, [None, None, Some(b"scan".as_slice())]);
    let count = || {
        db.query_row("SELECT count(DISTINCT i.id) FROM items i JOIN item_origins k ON k.item_id=i.id WHERE i.barcode IS NULL AND k.external_id IN ('01','02')", [], |r|r.get::<_,i64>(0)).unwrap()
    };
    assert_eq!(count(), 2);
    let replay: Value = serde_json::from_slice(&run(None).stdout).unwrap();
    assert_eq!(replay["catalog"]["previously_imported"], 1);
    assert!(run(replay["stamp"].as_str()).status.success());
    assert_eq!(count(), 2);
    for (bad, expected) in [
        (
            sql.replace("NULL", "''"),
            "invalid selected catalog key or code",
        ),
        (
            sql.replace("NULL", "' '"),
            "invalid selected catalog key or code",
        ),
        (sql.replace("'02','volume'", "'01','volume'"), "item key"),
    ] {
        let denied = register_catalog(data, &stage_relational_catalog(data, &bad), &file, None);
        assert!(!denied.status.success());
        assert!(
            String::from_utf8_lossy(&denied.stderr).contains(expected),
            "{denied:?}"
        );
    }
    let original: i64 = db
        .query_row(
            "SELECT item_id FROM item_origins WHERE external_id='02'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute_batch(
        "UPDATE item_origins SET item_id=(SELECT item_id FROM item_origins WHERE external_id='01')
        WHERE external_id='02';",
    )
    .unwrap();
    let denied = run(None);
    assert!(!denied.status.success());
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("one native item"),
        "{denied:?}"
    );
    db.execute(
        "UPDATE item_origins SET item_id=?1 WHERE external_id='02'",
        [original],
    )
    .unwrap();
    db.execute("UPDATE items SET barcode='added' WHERE id=(SELECT item_id FROM item_origins WHERE external_id='01')",[]).unwrap();
    assert!(!run(replay["stamp"].as_str()).status.success());
    assert!(!run(None).status.success());
}
