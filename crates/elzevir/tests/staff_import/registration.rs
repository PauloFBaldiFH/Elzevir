// SPDX-License-Identifier: GPL-3.0-or-later
//! Two native registrations through the actual staged CLI and authenticated Staff paths.
use super::*;

use elzevir_app::{
    catalog::CatalogCommand,
    commands::WriteCommand,
    patrons::{CategoryChange, PatronCommand},
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
#[test]
fn patron_review_commits_on_staff_and_replays_offline_with_private_counts() {
    registration_round_trip(PatronSource::Delimited);
}

#[test]
fn patron_copy_selection_commits_on_staff_and_replays_without_importing_operators() {
    registration_round_trip(PatronSource::Copy);
}

#[test]
fn patron_mariadb_selection_commits_on_staff_and_replays_without_importing_operators() {
    registration_round_trip(PatronSource::MariaDb);
}

#[derive(Clone, Copy)]
enum PatronSource {
    Delimited,
    Copy,
    MariaDb,
}

fn registration_input(source: PatronSource) -> (Option<&'static str>, &'static str) {
    match source {
        PatronSource::Delimited => (
            None,
            "code,card,name,secret\n001,9001,PrivateSurname,discard-me\n",
        ),
        PatronSource::Copy => (
            Some("copy"),
            concat!(
                "COPY operators (code,card,name,secret) FROM stdin;\n001\t9002\tPrivateOperator\tdiscard-me\n\\.\n",
                "COPY registrations (code,card,name,secret) FROM stdin;\n001\t9001\tPrivateSurname\tdiscard-me\n\\.\n"
            ),
        ),
        PatronSource::MariaDb => (
            Some("mariadb"),
            concat!(
                "INSERT INTO operators (code,card,name,secret) VALUES ('001','9002','PrivateOperator','discard-me');",
                "INSERT INTO registrations (card,name,secret,code) VALUES ('9001','PrivateSurname','discard-me','001');"
            ),
        ),
    }
}

fn registration_round_trip(source: PatronSource) {
    let (binding, input) = registration_input(source);
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let path = dir.path().join("elzevir.db");
    let open = || ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    add_patron_registries(&path);
    let file = dir.path().join("table");
    std::fs::write(&file, input).unwrap();
    let command = |step| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cmd.args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        cmd
    };
    let output = command("stage-set")
        .args(["--origin", "synthetic"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let out = String::from_utf8(output.stdout).unwrap();
    let id = out.split_whitespace().nth(1).unwrap();
    let source: serde_json::Value = serde_json::from_str(out.lines().nth(1).unwrap()).unwrap();
    let mut plan = serde_json::json!({"version":1,"agency":"legacy","source_sha256":source.pointer("/members/0/sha256").unwrap(),
        "delimiter":"comma","encoding":"utf8","enrolled":"2026-01-01","branch":1,"category":1,
        "columns":["external_id","cardnumber","surname","omit"]});
    if let Some(reader) = binding {
        let fields = plan.as_object_mut().unwrap();
        fields.remove("delimiter");
        fields.remove("encoding");
        fields.insert(
            reader.into(),
            serde_json::json!({"table":"registrations","columns":["code","card","name","secret"]}),
        );
    }
    let plan = plan.to_string();
    let settings = dir.path().join("plan.json");
    std::fs::write(&settings, &plan).unwrap();
    let cli = |stamp: Option<&str>| {
        let mut c = command("register");
        c.args([id, "1", "--plan"]).arg(&settings);
        if let Some(stamp) = stamp {
            c.args(["--confirm", stamp]);
        }
        c.output().unwrap()
    };
    let output = cli(None);
    assert!(output.status.success(), "{output:?}");
    let review: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(*review.get("create").unwrap(), 1);
    assert!(!cli(Some("unreviewed")).status.success());
    let count = || {
        let store = open();
        let count = store
            .readers()
            .read(|c| c.query_row("SELECT count(*) FROM patrons", [], |r| r.get::<_, i64>(0)))
            .unwrap();
        store.shutdown().unwrap();
        count
    };
    assert_eq!(count(), 0);
    {
        let (_server, addr) = start(dir.path());
        let bia = sign_in(addr, "bia");
        let ana = sign_in(addr, "ana");
        let url = format!("{IMPORT}/{id}");
        let page = request(addr, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
        let token = csrf(&page);
        let args = format!(
            "csrf={token}&revision=1&plan={}",
            elzevir_web_templates::url_encode(&plan)
        );
        let submit =
            |cookie: &str, args: &str| form(addr, &format!("{url}/leitores"), cookie, args);
        assert_status(&submit(&ana, &args), 403);
        let html = submit(&bia, &args);
        assert_status(&html, 200);
        let stamp = review.get("stamp").unwrap().as_str().unwrap();
        assert!(html.contains(stamp));
        assert!(!html.contains("discard-me") && !html.contains("PrivateSurname"));
        assert_status(&submit(&bia, &format!("{args}&confirm={stamp}")), 200);
    }
    assert_eq!(count(), 1);
    let output = cli(None);
    let again: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(*again.get("unchanged").unwrap(), 1);
    assert!(cli(again.get("stamp").unwrap().as_str()).status.success());
    assert_eq!(count(), 1);
}

fn import_identified_headings(data: &Path) {
    use elzevir_app::import::{ImportOptions, import_marcxml};
    let xml = br#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader>
        <datafield tag="245" ind1="0" ind2="0"><subfield code="a">A title</subfield></datafield>
        <datafield tag="700" ind1="1" ind2=" "><subfield code="a">Local form</subfield><subfield code="0">(example)A2</subfield><subfield code="1">https://example.invalid/agent/A2</subfield></datafield>
        <datafield tag="600" ind1="1" ind2="0"><subfield code="a">Local form</subfield><subfield code="0">(example)unresolved</subfield></datafield>
        </record>"#;
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let options = ImportOptions {
        origin: Some("example".into()),
        ..ImportOptions::default()
    };
    let report = import_marcxml(&xml[..], &store, &options).unwrap();
    assert_eq!(report.imported, 1);
    store.shutdown().unwrap();
}

#[test]
fn staff_authority_confirmation_retains_original_after_cli_cancel_and_replays() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let name = dir.path().join("input");
    import_identified_headings(dir.path());
    let bytes = include_bytes!("../../../elzevir-store/tests/data/import-v4/authorities.xml");
    std::fs::write(&name, bytes).unwrap();
    let cli = |step: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        c.args(["import", step, "--data-dir"])
            .arg(dir.path())
            .args(["--operator", "2"]);
        c
    };
    let stage = cli("stage-set")
        .args(["--origin", "example"])
        .arg(&name)
        .output()
        .unwrap();
    assert!(stage.status.success(), "{stage:?}");
    let output = String::from_utf8(stage.stdout).unwrap();
    let id = output.split_whitespace().nth(1).unwrap();
    let plan=serde_json::json!({"version":1,"reader":"marcxml","source_sha256":elzevir_app::import::authority::digest(bytes)}).to_string();
    let settings = dir.path().join("mapping.json");
    std::fs::write(&settings, &plan).unwrap();
    let review = || {
        let output = cli("authorities")
            .args([id, "1", "--plan"])
            .arg(&settings)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let first = review();
    assert_eq!(first["create"], 2);
    assert_eq!(first["linked"], 1);
    assert_eq!(first["reconciliation"]["linked_contributions"], 1);
    assert_eq!(first["reconciliation"]["pending_subjects"], 1);
    confirm_authorities_on_staff(dir.path(), id, &plan, first["stamp"].as_str().unwrap());
    let replay = review();
    assert_eq!(replay["unchanged"], 2);
    assert_eq!(replay["linked"], 0);
    assert_eq!(replay["reconciliation"]["pending_subjects"], 1);
    assert!(
        cli("authorities")
            .args([id, "1", "--plan"])
            .arg(&settings)
            .args(["--confirm", replay["stamp"].as_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    assert!(cli("cancel").arg(id).status().unwrap().success());
    let db = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert_eq!(
        db.readers()
            .read(
                |c| c.query_row("SELECT original FROM authority_documents", [], |r| r
                    .get::<_, Vec<u8>>(0))
            )
            .unwrap(),
        bytes
    );
}

fn confirm_authorities_on_staff(data: &Path, id: &str, plan: &str, stamp: &str) {
    let (_server, addr) = start(data);
    let bia = sign_in(addr, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(addr, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let args = format!(
        "csrf={}&revision=1&plan={}",
        csrf(&page),
        elzevir_web_templates::url_encode(plan)
    );
    let url = format!("{url}/autoridades");
    let preview = request(
        addr,
        "POST",
        &url,
        &format!(
            "Cookie: {bia}\r\nAccept-Language: pt-BR\r\nContent-Type: application/x-www-form-urlencoded\r\n"
        ),
        &args,
    );
    assert_status(&preview, 200);
    let messages = elzevir_web_templates::I18n::import_portuguese().unwrap();
    for key in [
        "import-authority-linked-contributions",
        "import-authority-pending-subjects",
    ] {
        assert!(preview.contains(&format!("<dt>{}</dt><dd>1</dd>", messages.get(key))));
    }
    assert!(preview.contains(stamp));
    assert_status(
        &form(addr, &url, &bia, &format!("{args}&confirm={stamp}")),
        200,
    );
}

#[test]
fn single_class_staff_capture_requires_only_its_native_permission() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (_server, addr) = start(dir.path());
    let ana = sign_in(addr, "ana");
    let leo = sign_in(addr, "leo");
    let get =
        |url: &str, cookie: &str| request(addr, "GET", url, &format!("Cookie: {cookie}\r\n"), "");
    for (class, owner, other, hub, waiting) in [
        (
            "autoridades",
            &ana,
            &leo,
            "/equipe/modulo/autoridades",
            "1 authority batch to review</a>",
        ),
        (
            "leitores",
            &leo,
            &ana,
            "/equipe/modulo/leitores",
            "1 patron registration batch to review</a>",
        ),
    ] {
        let root = format!("/equipe/importar/{class}");
        assert_status(&get(&root, other), 403);
        let home = get(&root, owner);
        assert_status(&home, 200);
        let body = format!(
            "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n--B\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\nnative\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"private.tsv\"\r\n\r\na\tb\r\n--B--\r\n",
            csrf(&home)
        );
        let upload = request(
            addr,
            "POST",
            &root,
            &format!("Cookie: {owner}\r\nContent-Type: multipart/form-data; boundary=B\r\n"),
            &body,
        );
        assert_status(&upload, 303);
        let url = header(&upload, "location");
        assert!(url.starts_with(&format!("{root}/")));
        let page = get(url, owner);
        assert_status(&page, 200);
        assert!(page.contains("private.tsv"));
        // The hub's "Pending" line counts the owner's own batches (interface §22 item 19).
        let pending = get(hub, owner);
        assert!(
            pending.contains(&format!(r#"<a href="{root}">{waiting}"#)),
            "{pending}"
        );
        assert!(!get(hub, other).contains(waiting));
        assert_status(&get(url, other), 403);
        let id = url.rsplit('/').next().unwrap();
        assert_status(&get(&format!("{IMPORT}/{id}"), &ana), 404);
        let erased = form(
            addr,
            &format!("{url}/cancelar"),
            owner,
            &format!("csrf={}&revision=1", csrf(&page)),
        );
        assert_status(&erased, 303);
        assert_status(&get(url, owner), 404);
        assert!(!get(hub, owner).contains(waiting));
    }
}

#[test]
fn scoped_marc_patron_and_unimarc_authority_replay_after_staff_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let path = dir.path().join("elzevir.db");
    add_patron_registries(&path);
    let patron = serde_json::json!({"agency":"legacy","marc":{"transport":"xml","selectors":["001","999$a","999$b","999$p"]},
        "columns":["external_id","cardnumber","surname","omit"],"enrolled":"2026-01-01","branch":1,"category":1});
    let authority = serde_json::json!({"agency":"legacy","reader":"unimarc","transport":"xml"});
    for (class, route, owner, login, step, leader, fields, mut plan) in [
        (
            "authorities",
            "autoridades",
            "1",
            "ana",
            "authorities",
            "00000nx  a2200000n  4500",
            r#"<datafield tag="200" ind1=" " ind2="1"><subfield code="a">Authority</subfield></datafield>"#,
            authority,
        ),
        (
            "patrons",
            "leitores",
            "3",
            "leo",
            "register",
            "00000nam a2200000 a 4500",
            r#"<datafield tag="999" ind1=" " ind2=" "><subfield code="a">0003</subfield><subfield code="b">PrivateSurname</subfield><subfield code="p">PrivatePassword</subfield></datafield>"#,
            patron,
        ),
    ] {
        let xml = format!(
            r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>{leader}</leader><controlfield tag="001">0001</controlfield>{fields}</record>"#
        );
        let source = dir.path().join("source");
        std::fs::write(&source, &xml).unwrap();
        let cli = |step: &str| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
            cmd.args(["import", step, "--data-dir"])
                .arg(dir.path())
                .args(["--operator", owner]);
            cmd
        };
        let staged = cli("stage-set")
            .args(["--origin", "test", "--class", class])
            .arg(&source)
            .output()
            .unwrap();
        assert!(staged.status.success(), "{staged:?}");
        let output = String::from_utf8(staged.stdout).unwrap();
        let id = output.split_whitespace().nth(1).unwrap();
        plan["source_sha256"] =
            serde_json::json!(elzevir_app::import::authority::digest(xml.as_bytes()));
        plan["version"] = 1.into();
        let recipe = dir.path().join("plan");
        std::fs::write(&recipe, plan.to_string()).unwrap();
        let review = || {
            let o = cli(step)
                .args([id, "1", "--plan"])
                .arg(&recipe)
                .output()
                .unwrap();
            assert!(o.status.success(), "{o:?}");
            serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()
        };
        let first = review();
        assert_eq!(first["create"], 1);
        {
            let (_server, addr) = start(dir.path());
            let cookie = sign_in(addr, login);
            let url = format!("/equipe/importar/{route}/{id}");
            let page = request(addr, "GET", &url, &format!("Cookie: {cookie}\r\n"), "");
            assert_status(&page, 200);
            let args = format!(
                "csrf={}&revision=1&plan={}",
                csrf(&page),
                elzevir_web_templates::url_encode(&plan.to_string())
            );
            let preview = form(addr, &url, &cookie, &args);
            assert_status(&preview, 200);
            let stamp = first["stamp"].as_str().unwrap();
            assert!(preview.contains(stamp));
            assert!(!preview.contains("PrivatePassword"));
            assert_status(
                &form(addr, &url, &cookie, &format!("{args}&confirm={stamp}")),
                200,
            );
        }
        let again = review();
        assert_eq!(*again.get("unchanged").unwrap(), 1);
        assert_eq!(again["create"], 0);
    }
}

pub(super) fn add_patron_registries(path: &Path) {
    let store = ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for c in [
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Library".into(),
        }),
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Reader".into(),
            enrolment: elzevir_domain::patron::Enrolment::Months(12),
        })),
    ] {
        store.submit(c).unwrap().wait().unwrap();
    }
    store.shutdown().unwrap();
}

#[test]
fn combined_registration_rolls_back_both_classes_and_replays_across_staff_and_cli() {
    joint_registration(false);
}
#[test]
fn joint_catalog_rolls_back_on_second_item_then_links_authority_and_replays() {
    joint_registration(true);
}
fn joint_registration(with_catalog: bool) {
    use elzevir_app::import::authority::digest;
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let db_path = data.join("elzevir.db");
    add_patron_registries(&db_path);
    let db = rusqlite::Connection::open(db_path).unwrap();
    let csv = b"id,card,name\n001,9001,PrivateSurname\n";
    let xml = include_bytes!("../../../elzevir-store/tests/data/import-v4/authorities.xml");
    let p = data.join("patrons.csv");
    let a = data.join("authorities.xml");
    std::fs::write(&p, csv).unwrap();
    std::fs::write(&a, xml).unwrap();
    let command = |step: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cmd.args(["import", step, "--data-dir"])
            .arg(data)
            .args(["--operator", "2"]);
        cmd
    };
    let mut stage = command("stage-set");
    stage.args(["--origin", "combined"]).arg(p).arg(a);
    let catalog = with_catalog.then(|| stage_catalog(data, &db, &mut stage));
    let staged = stage.output().unwrap();
    assert!(staged.status.success(), "{staged:?}");
    let output = String::from_utf8(staged.stdout).unwrap();
    let id = output.split_whitespace().nth(1).unwrap();
    let patron=json!({"version":1,"source_sha256":digest(csv),"agency":"legacy","delimiter":"comma","encoding":"utf8","branch":1,"category":1,"enrolled":"2026-01-01","columns":["external_id","cardnumber","surname"]}).to_string();
    let authority = json!({"version":1,"source_sha256":digest(xml),"reader":"marcxml"}).to_string();
    let p = data.join("p.json");
    let a = data.join("a.json");
    std::fs::write(&p, &patron).unwrap();
    std::fs::write(&a, &authority).unwrap();
    let cli = |stamp: Option<&str>| {
        let mut cmd = command("register-both");
        cmd.args([id, "1", "--plan"])
            .arg(&p)
            .arg("--authority-plan")
            .arg(&a);
        if let Some(sha) = &catalog {
            cmd.args(["--catalog-sha256", sha]);
        }
        if let Some(s) = stamp {
            cmd.args(["--confirm", s]);
        }
        cmd.output().unwrap()
    };
    let review = || {
        let output = cli(None);
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let r = review();
    assert_eq!(*r.pointer("/patrons/create").unwrap(), 1);
    assert_eq!(*r.pointer("/authorities/create").unwrap(), 2);
    let stamp = r.get("stamp").unwrap().as_str().unwrap();
    if with_catalog {
        assert_eq!(*r.pointer("/catalog/create").unwrap(), 1);
        assert_eq!(*r.pointer("/catalog/items").unwrap(), 2);
        assert_eq!(*r.pointer("/catalog/pending_headings").unwrap(), 1);
        db.execute_batch("CREATE TRIGGER injected BEFORE INSERT ON items WHEN NEW.barcode='copy2' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    } else {
        db.execute_batch("CREATE TRIGGER injected BEFORE INSERT ON authority_documents BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    }
    assert!(!cli(Some(stamp)).status.success());
    let count = |sql| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_rolled_back(&db);
    db.execute_batch("DROP TRIGGER injected").unwrap();
    confirm_registrations_on_staff(
        data,
        id,
        &patron,
        &authority,
        stamp,
        (catalog.as_deref().unwrap_or_default(), ""),
    );
    assert!(!cli(Some(stamp)).status.success());
    let again = review();
    assert_eq!(*again.pointer("/patrons/unchanged").unwrap(), 1);
    assert_eq!(*again.pointer("/authorities/unchanged").unwrap(), 2);
    if with_catalog {
        assert_eq!(*again.pointer("/catalog/previously_imported").unwrap(), 1);
        assert_eq!(*again.pointer("/catalog/items").unwrap(), 0);
        assert_eq!(count("SELECT count(*) FROM items"), 2);
        assert_eq!(
            count(
                "SELECT count(*) FROM contributions c JOIN authority_nodes n ON n.agent_id=c.agent_id WHERE n.external_id='A1'"
            ),
            1
        );
    }
    assert!(cli(again.get("stamp").unwrap().as_str()).status.success());
    assert_eq!(count("SELECT count(*) FROM patrons"), 1);
    assert_eq!(count("SELECT count(*) FROM authority_documents"), 1);
}

pub(super) fn confirm_registrations_on_staff(
    data: &Path,
    id: &str,
    patron: &str,
    authority: &str,
    stamp: &str,
    (catalog, copy): (&str, &str),
) {
    let (_server, addr) = start(data);
    let cookie = sign_in(addr, "bia");
    let url = format!("{IMPORT}/{id}");
    let token = csrf(&request(
        addr,
        "GET",
        &url,
        &format!("Cookie: {cookie}\r\n"),
        "",
    ))
    .to_owned();
    let args = format!(
        "csrf={token}&revision=1&catalog_sha256={catalog}&catalog_copy={}&patron_plan={}&authority_plan={}",
        elzevir_web_templates::url_encode(copy),
        elzevir_web_templates::url_encode(patron),
        elzevir_web_templates::url_encode(authority)
    );
    let page = form(addr, &format!("{url}/cadastros"), &cookie, &args);
    assert!(
        !page.contains("PrivateSurname")
            && !page.contains("PrivateOperator")
            && !page.contains("discard-me")
    );
    assert_status(&page, 200);
    assert!(page.contains(stamp));
    assert_eq!(
        page.contains(
            &elzevir_web_templates::I18n::english()
                .unwrap()
                .get("import-authority-pending-contributions")
        ),
        !authority.is_empty()
    );
    let labels = elzevir_web_templates::I18n::english().unwrap();
    for key in [
        "import-authority-local-linked",
        "import-authority-local-already",
        "import-authority-local-missing",
    ] {
        assert_eq!(
            page.contains(&labels.get(key)),
            authority.contains("local_references")
        );
    }
    assert_status(
        &form(
            addr,
            &format!("{url}/cadastros"),
            &cookie,
            &format!("{args}&confirm={stamp}"),
        ),
        200,
    );
}

pub(super) fn stage_catalog(data: &Path, db: &rusqlite::Connection, stage: &mut Command) -> String {
    add_catalog_registries(db);
    let bytes = include_bytes!("../../../elzevir-store/tests/data/import-v4/joint-catalog.xml");
    let path = data.join("catalog.xml");
    std::fs::write(&path, bytes).unwrap();
    stage.arg(path);
    elzevir_app::import::authority::digest(bytes)
}

pub(super) fn add_catalog_registries(db: &rusqlite::Connection) {
    db.execute_batch("INSERT INTO circulation_policies(id,name) VALUES(1,'Book'); INSERT INTO koha_codes VALUES(1,1,'B'),(4,1,'BK');").unwrap();
}

pub(super) fn assert_rolled_back(db: &rusqlite::Connection) {
    for sql in [
        "SELECT count(*) FROM works",
        "SELECT count(*) FROM instances",
        "SELECT count(*) FROM items",
        "SELECT count(*) FROM import_identities",
        "SELECT count(*) FROM patrons",
        "SELECT count(*) FROM patron_origins",
        "SELECT count(*) FROM authority_documents",
        "SELECT count(*) FROM audit_log WHERE kind='registrations.import'",
    ] {
        assert_eq!(db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
