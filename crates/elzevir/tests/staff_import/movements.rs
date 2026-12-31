// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use rusqlite::Connection;
use serde_json::Value;

const CSV: &[u8] = include_bytes!("../../../elzevir-store/tests/data/import-v4/movements.csv");
const PLAN: &str = include_str!("../../../elzevir-store/tests/data/import-v4/movement-plan.json");

fn institution(data: &Path) -> Connection {
    account(data);
    let path = data.join("elzevir.db");
    registration::add_patron_registries(&path);
    let db = Connection::open(path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;
       INSERT INTO works(id,title) VALUES(1,'Synthetic');
       INSERT INTO instances(id,work_id,title) VALUES(1,1,'Edition');
       INSERT INTO circulation_policies(id,name) VALUES(1,'Book');
       INSERT INTO items(id,instance_id,policy_id,home_branch,holding_branch,barcode) VALUES(1,1,1,1,1,'desk1'),(2,1,1,1,1,'desk2');
       INSERT INTO item_origins VALUES('example','accession','0007',1),('example','accession','0008',2);
       INSERT INTO patrons(id,cardnumber,surname,branch_id,category_id,enrolled,expires,reading_history) VALUES
          (1,'C1','One',1,1,'2000-01-01','2099-01-01',1),(2,'C2','Two',1,1,'2000-01-01','2099-01-01',0);
       INSERT INTO patron_origins VALUES ('example','reader-register','001',1,'previous',1),('example','reader-register','002',2,'previous',1);
    ").unwrap();
    db
}

#[test]
fn movements_require_current_scoped_evidence_then_commit_and_replay_without_reopening_a_loan() {
    verify_movements(CSV, PLAN);
}

#[test]
fn movements_from_copy_confirm_privately_and_replay_after_checkin() {
    verify_sql(
        "copy",
        include_bytes!("../../../elzevir-store/tests/data/import-v4/movements-copy.sql"),
    );
}

#[test]
fn movements_from_mariadb_confirm_privately_and_replay_after_checkin() {
    verify_sql(
        "mariadb",
        include_bytes!("../../../elzevir-store/tests/data/import-v4/movements-values.sql"),
    );
}

fn verify_sql(reader: &str, sql: &[u8]) {
    let mut plan: Value = serde_json::from_str(PLAN).unwrap();
    let fields = plan.as_object_mut().unwrap();
    fields.remove("delimiter");
    fields.remove("encoding");
    fields.insert(
        "source_sha256".into(),
        elzevir_app::import::independent::source_digest(sql).into(),
    );
    fields.insert(reader.into(), serde_json::json!({"table":"loans_archive",
        "columns":["event","reader","copy","state","checkout","due","checkin","renewals","renewed","on_site","private_note"]}));
    verify_movements(sql, &plan.to_string());
}

fn verify_movements(source: &[u8], plan: &str) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let db = institution(data);
    let cli = |step: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        c.args(["import", step, "--data-dir"])
            .arg(data)
            .args(["--operator", "2"]);
        c
    };
    let file = data.join("source");
    let recipe = data.join("recipe.json");
    std::fs::write(&file, source).unwrap();
    std::fs::write(&recipe, plan).unwrap();
    let staged = cli("stage-set")
        .args(["--origin", "example"])
        .arg(file)
        .output()
        .unwrap();
    assert!(staged.status.success(), "{staged:?}");
    let out = String::from_utf8(staged.stdout).unwrap();
    let id = out.split_whitespace().nth(1).unwrap();
    let run = |approval: Option<&str>| {
        let mut c = cli("movements");
        c.args([id, "1", "--plan"]).arg(&recipe);
        if let Some(s) = approval {
            c.args(["--confirm", s]);
        }
        let output = c.output().unwrap();
        for bytes in [&output.stdout, &output.stderr] {
            let report = String::from_utf8_lossy(bytes);
            assert!(!report.contains("private-desk-note") && !report.contains("PrivateOperator"));
        }
        output
    };
    let review = || {
        let out = run(None);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    check_conflicts(&db, || !run(None).status.success());
    let first = review();
    assert_eq!(
        (
            first.get("identified").unwrap().as_u64(),
            first.get("anonymous").unwrap().as_u64()
        ),
        (Some(1), Some(1))
    );
    std::fs::write(
        data.join("elzevir.toml"),
        "[privacy]\nreading_history_days = 1\n",
    )
    .unwrap();
    assert!(
        !run(Some(first.get("stamp").unwrap().as_str().unwrap()))
            .status
            .success()
    );
    let expired = review();
    assert_eq!(*expired.get("anonymous").unwrap(), 2);
    // A later run explicitly changes retention back; opt-out must still win.
    std::fs::write(
        data.join("elzevir.toml"),
        "[library]\ntime_zone = \"UTC\"\n",
    )
    .unwrap();
    let fresh = review();
    let stamp = fresh.get("stamp").unwrap().as_str().unwrap();
    assert_eq!(*fresh.get("open").unwrap(), 1);
    db.execute_batch("CREATE TRIGGER injected BEFORE INSERT ON returned_loans BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert!(!run(Some(stamp)).status.success());
    verify_persistence(&db, data, id, stamp, plan);
    let again = review();
    assert_eq!(*again.get("already_imported").unwrap(), 3);
    assert!(
        run(Some(again.get("stamp").unwrap().as_str().unwrap()))
            .status
            .success()
    );
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM loans"), 0);
    assert_eq!(count("SELECT count(*) FROM returned_loans"), 3);
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 3);
    if plan.contains("mariadb") {
        // Identical rows under another binding still require reconciliation.
        std::fs::write(&recipe, plan.replace("\"reader\"", "\"READER\"")).unwrap();
        let refused = run(None);
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("reconciliation"));
    }
}

fn verify_persistence(db: &Connection, data: &Path, id: &str, stamp: &str, plan: &str) {
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM loans"), 0);
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 0);
    db.execute_batch("DROP TRIGGER injected").unwrap();
    confirm_on_staff(data, id, stamp, plan);
    assert_eq!(
        count(
            "SELECT count(*) FROM loans WHERE patron_id=1 AND renewals=1 AND renewed_at IS NOT NULL"
        ),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM returned_loans WHERE patron_id IS NULL AND renewals=2 AND renewed_at IS NOT NULL AND on_site=1"
        ),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM returned_loans WHERE patron_id=1"),
        1
    );
    assert_eq!(count("SELECT count(*) FROM holds"), 0);
    assert_eq!(count("SELECT count(*) FROM account_lines"), 0);
    assert_eq!(
        count("SELECT count(*) FROM audit_log WHERE kind='movements.import'"),
        1
    );
    assert_eq!(count("SELECT count(*) FROM notices"), 0);
    check_in(data);
    assert_eq!(
        count(
            "SELECT count(*) FROM returned_loans WHERE loan_id IS NOT NULL AND renewed_at IS NOT NULL"
        ),
        1
    );
}

fn check_in(data: &Path) {
    use elzevir_app::{
        circulation_rules::CirculationCommand, commands::WriteCommand, loans::CheckinRequest,
    };
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let request = CheckinRequest {
        barcode: "desk1".into(),
        desk: elzevir_domain::catalog::BranchId(1),
        at: "2002-02-20T12:00Z[UTC]".parse().unwrap(),
        returned: None,
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    };
    store
        .submit(WriteCommand::Circulation(CirculationCommand::Checkin(
            request,
        )))
        .unwrap()
        .wait()
        .unwrap();
    store.shutdown().unwrap();
}

fn confirm_on_staff(data: &Path, id: &str, stamp: &str, plan: &str) {
    let (_server, addr) = start(data);
    // Edits to the file take effect after restart. The live desk uses its loaded policy.
    std::fs::write(
        data.join("elzevir.toml"),
        "[privacy]\nreading_history_days = 1\n",
    )
    .unwrap();
    let bia = sign_in(addr, "bia");
    let ana = sign_in(addr, "ana");
    let url = format!("{IMPORT}/{id}");
    let page = request(addr, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let args = format!(
        "csrf={}&revision=1&plan={}",
        csrf(&page),
        elzevir_web_templates::url_encode(plan)
    );
    let submit = |cookie: &str, body: &str| form(addr, &format!("{url}/circulacao"), cookie, body);
    assert_status(&submit(&ana, &args), 403);
    let response = submit(&bia, &args);
    assert_status(&response, 200);
    assert!(response.contains(stamp));
    assert!(!response.contains("private-desk-note") && !response.contains("PrivateOperator"));
    assert_status(&submit(&bia, &format!("{args}&confirm={stamp}")), 200);
}

fn check_conflicts(db: &Connection, refused: impl Fn() -> bool) {
    db.execute(
        "UPDATE item_origins SET origin='another' WHERE item_id=2",
        [],
    )
    .unwrap();
    assert!(refused());
    db.execute(
        "UPDATE item_origins SET origin='example' WHERE item_id=2",
        [],
    )
    .unwrap();
    db.execute_batch("INSERT INTO returned_loans(item_id,branch_id,issued_at,due,on_site,returned_at,return_branch_id)
        VALUES(2,1,'2001-01-12T12:00Z[UTC]','2001-03-03T12:00Z[UTC]',0,'2001-01-13T12:00Z[UTC]',1);").unwrap();
    assert!(refused());
    db.execute("DELETE FROM returned_loans", []).unwrap();
    db.execute_batch(
        "INSERT INTO loans(item_id,patron_id,branch_id,issued_at,due,on_site)
        VALUES(1,1,1,'2001-01-01T12:00Z[UTC]','2001-01-03T12:00Z[UTC]',0)",
    )
    .unwrap();
    assert!(refused());
    db.execute("DELETE FROM loans", []).unwrap();
}

#[test]
fn movements_defer_the_whole_item_and_revalidate_incomplete_timelines() {
    use elzevir_app::{
        commands::{WriteCommand, WriteRefusal},
        import::{
            independent::source_digest,
            movements::{self, Plan},
        },
    };
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, review_movements};
    let dir = tempfile::tempdir().unwrap();
    let db = institution(dir.path());
    let path = dir.path().join("elzevir.db");
    let command = |source: &str| {
        let mut plan = Plan::parse(PLAN.as_bytes()).unwrap();
        plan.source_sha256 = source_digest(source.as_bytes());
        plan.defer_missing_references = true;
        movements::Command {
            origin: "example".into(),
            document: movements::prepare(source.as_bytes(), plan).unwrap(),
            zone: jiff::tz::TimeZone::UTC,
            history_days: None,
            stamp: String::new(),
        }
    };
    let source = std::str::from_utf8(CSV)
        .unwrap()
        .replace("002,0008", "099,0008")
        .replace("001,0008,back", "001,0008,lent")
        .replace("2001-03-30T12:00Z[UTC]", "");
    db.execute(
        "INSERT INTO item_origins VALUES('example','accession','alias',2)",
        [],
    )
    .unwrap();
    let aliased = source.replace("001,0008", "001,alias");
    let mut cmd = command(&aliased);
    let review = review_movements(&path, 2, &cmd).unwrap();
    assert_eq!((review.pending.patron, review.pending.same_item), (1, 1));
    assert_eq!(
        (review.open, review.identified, review.anonymous),
        (1, 0, 0)
    );
    cmd.stamp = review.stamp;
    db.execute("UPDATE items SET row_version=row_version+1 WHERE id=2", [])
        .unwrap();
    assert_ne!(cmd.stamp, review_movements(&path, 2, &cmd).unwrap().stamp);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let result = store
        .submit_as(2, WriteCommand::ImportMovements(Box::new(cmd)))
        .unwrap()
        .wait();
    assert!(matches!(
        result,
        Err(elzevir_store::CommandFailed::Rejected(
            WriteRefusal::MovementImport
        ))
    ));
    assert_eq!(
        db.query_row("SELECT count(*) FROM movement_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );

    let overlaps = |s: &str| {
        let cmd = command(&s.replace("2001-03-02", "2001-01-12"));
        assert!(matches!(review_movements(&path, 2, &cmd),Err(e) if e.contains("overlapping")));
    };
    overlaps(&aliased);
    db.execute_batch("INSERT INTO returned_loans(item_id,branch_id,issued_at,due,on_site,returned_at,return_branch_id)
        VALUES(2,1,'2001-01-12T12:00Z[UTC]','2001-03-03T12:00Z[UTC]',0,'2001-01-13T12:00Z[UTC]',1);").unwrap();
    assert!(
        matches!(review_movements(&path, 2, &command(&aliased)), Err(e) if e.contains("overlaps native"))
    );
    db.execute("DELETE FROM item_origins WHERE item_id=2", [])
        .unwrap();
    overlaps(&source);
}
