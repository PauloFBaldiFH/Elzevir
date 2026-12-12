// SPDX-License-Identifier: GPL-3.0-or-later
//! Executable companion to the sparse mixed-source dependency oracle.
use super::*;

pub(super) const SQL: &[u8] =
    include_bytes!("../../../elzevir-store/tests/data/import-v4/native-combined.sql");

#[test]
fn seven_selections_and_complementary_circulation() {
    run_selections(Source::Combined);
}

pub(super) fn rows(db: &Connection, catalog: bool, patrons: bool, authorities: bool) {
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let c = i64::from(catalog);
    let p = i64::from(patrons);
    let a = i64::from(authorities);
    assert_eq!(count("SELECT count(*) FROM instances"), 2 * c);
    assert_eq!(count("SELECT count(*) FROM items"), 3 * c);
    assert_eq!(
        count(
            "SELECT count(*) FROM items i JOIN instances b ON i.instance_id=b.id
        WHERE (b.title='Volume sintético' AND i.barcode IN ('000010','000011'))
        OR (b.title='Outra edição' AND i.barcode='000012')"
        ),
        3 * c
    );
    assert_eq!(count("SELECT count(*) FROM patrons"), 2 * p);
    assert_eq!(
        count("SELECT count(*) FROM patrons WHERE cardnumber IN ('000007','000008')"),
        2 * p
    );
    assert_eq!(count("SELECT count(*) FROM authority_nodes"), 2 * a);
    assert_eq!(
        count(
            "SELECT count(DISTINCT agent_id) FROM authority_nodes WHERE external_id IN ('A1','A2')"
        ),
        2 * a
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM contributions c JOIN terms t ON t.id=c.role
        JOIN authority_nodes n ON n.agent_id=c.agent_id WHERE n.external_id='A1' AND t.code='aut'"
        ),
        c * a
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM contributions c JOIN terms t ON t.id=c.role
        LEFT JOIN authority_nodes n ON n.agent_id=c.agent_id WHERE n.id IS NULL AND t.code='ill'"
        ),
        c
    );
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 0);
}

pub(super) fn circulation(
    data: &Path,
    db: &Connection,
    id: &str,
    sha: &str,
    (catalog, patrons, authorities): (bool, bool, bool),
) {
    let path = data.join("events.json");
    let mut plan = loan_plan(sha);
    let run = |approval: Option<&str>| {
        let mut cmd = command(data, "movements");
        cmd.args([id, "1", "--plan"]).arg(&path);
        if let Some(stamp) = approval {
            cmd.args(["--confirm", stamp]);
        }
        cmd.output().unwrap()
    };
    let review = || {
        let out = run(None);
        assert!(out.status.success(), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("private-desk-note"));
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    std::fs::write(&path, plan.to_string()).unwrap();
    assert!(!run(None).status.success());
    plan.as_object_mut()
        .unwrap()
        .insert("defer_missing_references".into(), true.into());
    std::fs::write(&path, plan.to_string()).unwrap();
    let first = review();
    let (patron, item, both) = match (catalog, patrons) {
        (false, false) => (0, 0, 3),
        (false, true) => (0, 2, 1),
        (true, false) => (3, 0, 0),
        (true, true) => (1, 0, 0),
    };
    assert_eq!(
        first.get("pending"),
        Some(&json!({"patron":patron,"item":item,"both":both,"same_item":0}))
    );
    let count = |sql| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let stamp = first.get("stamp").unwrap().as_str().unwrap();
    if !catalog || !patrons {
        assert!(!run(Some(stamp)).status.success());
        assert_eq!(count("SELECT count(*) FROM movement_receipts"), 0);
        return;
    }
    assert_eq!(*first.get("open").unwrap(), 1);
    if authorities {
        confirm_partial(data, id, &plan.to_string(), stamp);
    } else {
        assert!(run(Some(stamp)).status.success());
    }
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 2);
    assert_eq!(
        count(
            "SELECT count(*) FROM loans l JOIN items i ON i.id=l.item_id JOIN patrons p ON p.id=l.patron_id WHERE i.barcode='000011' AND p.cardnumber='000007'"
        ),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM returned_loans l JOIN items i ON i.id=l.item_id WHERE i.barcode='000010' AND l.patron_id IS NULL"
        ),
        1
    );
    let remaining = review();
    assert_eq!(*remaining.get("already_imported").unwrap(), 2);
    assert_eq!(*remaining.pointer("/pending/patron").unwrap(), 1);
    let stale = remaining.get("stamp").unwrap().as_str().unwrap();
    assert!(!run(Some(stale)).status.success());
    register_missing_reader(data);
    assert!(!run(Some(stale)).status.success());
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 2);
    let ready = review();
    assert!(ready.get("pending").is_none());
    assert_eq!(*ready.get("open").unwrap(), 1);
    assert!(run(ready.get("stamp").unwrap().as_str()).status.success());
    assert_eq!(
        count(
            "SELECT count(*) FROM loans l JOIN items i ON i.id=l.item_id JOIN patrons p ON p.id=l.patron_id WHERE i.barcode='000012' AND p.cardnumber='000099'"
        ),
        1
    );
    assert_eq!(*review().get("already_imported").unwrap(), 3);
    assert_eq!(count("SELECT count(*) FROM movement_receipts"), 3);
}

fn register_missing_reader(data: &Path) {
    let (id, sha) = stage_relational_catalog(
        data,
        "COPY registrations (id,card,name) FROM stdin;\n99\t000099\tComplement\n\\.\n",
    );
    let plan = json!({"version":1,"source_sha256":sha,"agency":"legacy","enrolled":"2026-01-01","branch":1,"category":1,
        "copy":{"table":"registrations","columns":["id","card","name"]},
        "columns":["external_id","cardnumber","surname"]});
    let path = data.join("registration.json");
    std::fs::write(&path, plan.to_string()).unwrap();
    let mut register = command(data, "register-selected");
    register.args([&id, "1", "--plan"]).arg(path);
    let out = register.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let review: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        register
            .args(["--confirm", review.get("stamp").unwrap().as_str().unwrap()])
            .output()
            .unwrap()
            .status
            .success()
    );
}

fn confirm_partial(data: &Path, id: &str, plan: &str, stamp: &str) {
    let (_server, addr) = start(data);
    let cookie = sign_in(addr, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(addr, "GET", &url, &format!("Cookie: {cookie}\r\n"), "");
    let args = format!(
        "csrf={}&revision=1&plan={}",
        csrf(&page),
        elzevir_web_templates::url_encode(plan)
    );
    let submit = |args: &str| form(addr, &format!("{url}/circulacao"), &cookie, args);
    let labels = elzevir_web_templates::I18n::english().unwrap();
    let preview = submit(&args);
    assert!(preview.contains(stamp));
    assert!(preview.contains(&labels.get("import-movement-pending")));
    let result = submit(&format!("{args}&confirm={stamp}"));
    assert_status(&result, 200);
    assert!(result.contains(&labels.get("import-movement-partial")));
    assert!(!result.contains("private-desk-note"));
    let remaining = submit(&args);
    assert_status(&remaining, 200);
    assert!(remaining.contains(&labels.get("import-movement-pending")));
    assert!(!remaining.contains("name=\"confirm\""));
}
