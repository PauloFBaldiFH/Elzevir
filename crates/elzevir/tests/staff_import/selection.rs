// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent fixture expectations for the seven native class selections.
use super::{registration::*, *};
use elzevir_app::import::authority::digest;
use rusqlite::Connection;
use serde_json::{Value, json};

#[test]
fn all_seven_native_selections_write_only_approved_classes_and_replay() {
    for (catalog, patrons, authorities) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (true, true, true),
    ] {
        verify_selection(catalog, patrons, authorities);
    }
}

fn command(data: &Path, step: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    cmd.args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", "2"]);
    cmd
}

fn verify_selection(catalog: bool, patrons: bool, authorities: bool) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let path = data.join("elzevir.db");
    add_patron_registries(&path);
    let db = Connection::open(path).unwrap();
    let csv = b"id,card,name\n001,9001,PrivateSurname\n";
    let xml = include_bytes!("../../../elzevir-store/tests/data/import-v4/authorities.xml");
    let patron_file = data.join("patrons.csv");
    let authority_file = data.join("authorities.xml");
    std::fs::write(&patron_file, csv).unwrap();
    std::fs::write(&authority_file, xml).unwrap();
    let mut stage = command(data, "stage-set");
    stage
        .args(["--origin", "matrix"])
        .arg(patron_file)
        .arg(authority_file);
    let catalog_digest = stage_catalog(data, &db, &mut stage);
    let staged = stage.output().unwrap();
    assert!(staged.status.success(), "{staged:?}");
    let stdout = String::from_utf8(staged.stdout).unwrap();
    let id = stdout.split_whitespace().nth(1).unwrap();
    let patron_plan = json!({"version":1,"agency":"legacy","source_sha256":digest(csv),
        "delimiter":"comma","encoding":"utf8","enrolled":"2026-01-01","branch":1,"category":1,
        "columns":["external_id","cardnumber","surname"]})
    .to_string();
    let authority_plan =
        json!({"version":1,"reader":"marcxml","source_sha256":digest(xml)}).to_string();
    let p = data.join("p.json");
    let a = data.join("a.json");
    std::fs::write(&p, &patron_plan).unwrap();
    std::fs::write(&a, &authority_plan).unwrap();
    let cli = |c: bool, p_selected: bool, a_selected: bool, stamp: Option<&str>| {
        let mut cmd = command(data, "register-selected");
        cmd.args([id, "1"]);
        if c {
            cmd.args(["--catalog-sha256", &catalog_digest]);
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
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    assert!(!cli(false, false, false, None).status.success());
    let first = review();
    verify_review(&first, catalog, patrons, authorities);
    let stamp = first.get("stamp").unwrap().as_str().unwrap();
    // Change the selection without authorizing a new review.
    assert!(
        !cli(!catalog, patrons, authorities, Some(stamp))
            .status
            .success()
    );
    verify_native_rows(&db, false, false, false);
    confirm_registrations_on_staff(
        data,
        id,
        if patrons { &patron_plan } else { "" },
        if authorities { &authority_plan } else { "" },
        stamp,
        if catalog { &catalog_digest } else { "" },
    );
    verify_native_rows(&db, catalog, patrons, authorities);
    let replay = review();
    verify_replay(&replay, catalog, patrons, authorities);
    let result = cli(
        catalog,
        patrons,
        authorities,
        replay.get("stamp").unwrap().as_str(),
    );
    assert!(result.status.success(), "{result:?}");
    verify_native_rows(&db, catalog, patrons, authorities);
    // Catalog-only selection can resolve authorities already present in the institution.
    if authorities && !patrons && !catalog {
        let result = cli(true, false, false, None);
        assert!(result.status.success(), "{result:?}");
        let review: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(*review.pointer("/catalog/pending_headings").unwrap(), 1);
        assert!(
            cli(true, false, false, review.get("stamp").unwrap().as_str())
                .status
                .success()
        );
        verify_native_rows(&db, true, false, true);
    }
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

fn verify_review(first: &Value, catalog: bool, patrons: bool, authorities: bool) {
    for (class, selected, count) in [
        ("catalog", catalog, 1),
        ("patrons", patrons, 1),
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

fn verify_replay(replay: &Value, catalog: bool, patrons: bool, authorities: bool) {
    for (class, selected, count, field) in [
        ("catalog", catalog, 1, "previously_imported"),
        ("patrons", patrons, 1, "unchanged"),
        ("authorities", authorities, 2, "unchanged"),
    ] {
        if selected {
            assert_eq!(*replay.get(class).unwrap().get(field).unwrap(), count);
            assert_eq!(*replay.get(class).unwrap().get("create").unwrap(), 0);
        }
    }
}
