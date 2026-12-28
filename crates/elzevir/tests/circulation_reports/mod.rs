// SPDX-License-Identifier: GPL-3.0-or-later

use super::{SocketAddr, assert_status, csrf, library, request, sign_in, start, stock};

fn check_daily_returns(db: &rusqlite::Connection, address: SocketAddr, cir: &str) {
    // Return 1 was issued locally and received elsewhere. Every other item came back here.
    // These historical rows have no retained patron link.
    db.execute_batch("INSERT INTO returned_loans
            (id,item_id,branch_id,issued_at,due,on_site,return_branch_id,returned_at)
        SELECT id,id,CASE WHEN id=1 THEN 1 ELSE 2 END,'2026-03-02','2026-03-09',0,
            CASE WHEN id=1 THEN 2 ELSE 1 END,'2026-03-09T23:59:00-03:00[America/Sao_Paulo]'
        FROM items;
        INSERT INTO returned_loans
            (id,item_id,branch_id,issued_at,due,on_site,return_branch_id,returned_at)
        VALUES (53,1,2,'2026-03-02','2026-03-09',0,1,'2026-03-10T00:00:00-03:00[America/Sao_Paulo]')").unwrap();
    let path = "/equipe/relatorios/devolucoes";
    let get =
        |cookie: &str, query: &str| request(address, "GET", &format!("{path}{query}"), cookie, "");
    assert!(request(address, "GET", "/equipe/relatorios", cir, "").contains(path));
    assert_status(&get("", ""), 303);
    assert_status(&get(&sign_in(address, "cat"), ""), 403);
    let first = get(cir, "?day=2026-03-09");
    assert_status(&first, 200);
    assert!(first.contains("cache-control: no-store"));
    assert_eq!(first.matches("<td>Biblioteca Central</td>").count(), 50);
    assert!(!first.contains("<td>Anexo</td>") && !first.contains("<td>0001</td>"));
    assert!(first.contains("href=\"/equipe/relatorios/devolucoes?day=2026-03-09&#38;pagina=2\""));
    let last = get(cir, "?day=2026-03-09&pagina=2");
    assert_eq!(last.matches("<td>Biblioteca Central</td>").count(), 1);
    assert!(last.contains("<td>B52</td><td>Dom Casmurro</td><td>2026-03-09</td>"));
    assert!(first.contains("1 to 50 of 51") && last.contains("51 to 51 of 51"));
    assert_status(&get(cir, "?day=2026-03-09&pagina=9"), 303);
    let midnight = get(cir, "?day=2026-03-10");
    assert_eq!(midnight.matches("<td>Biblioteca Central</td>").count(), 1);
    assert!(midnight.contains("<td>0001</td><td>Dom Casmurro</td><td>2026-03-10 00:00</td>"));
    assert_status(&get(cir, "?day=invalid"), 400);
}

/// The exported file without the headers: `Date` holds the hour the test runs at, which may
/// have the same digits as the times a file must not show.
fn file_of(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").unwrap().1
}

#[test]
fn individual_loan_reports_use_the_assigned_lending_branches_on_every_page() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    stock(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<52)
        INSERT INTO items(id,barcode,instance_id,home_branch,holding_branch,policy_id)
        SELECT n,'B'||n,instance_id,home_branch,holding_branch,policy_id FROM seq,items WHERE id=1",
    )
    .unwrap();
    db.execute(
        "INSERT INTO loans(id,item_id,patron_id,branch_id,issued_at,due,on_site)
        SELECT id,id,?1,CASE WHEN id=1 THEN 2 ELSE 1 END,'2026-03-02','2026-03-09',0 FROM items",
        [patron],
    )
    .unwrap();

    let assign = |login: &str, branch: &str, revoke: bool| {
        let mut cli = std::process::Command::new(env!("CARGO_BIN_EXE_elzevir"));
        cli.args(["staff", "report-branch", "--data-dir"])
            .arg(data.path())
            .args(["--login", login, "--branch", branch]);
        if revoke {
            cli.arg("--revoke");
        }
        cli.output().unwrap().status.success()
    };
    assert!(!assign("missing", "1", false));
    assert!(!assign("cir", "99", false));
    assert!(assign("cir", "1", false));
    assert!(assign("cir", "1", false));
    assert!(assign("cir", "2", false));
    assert!(assign("cir", "2", true));
    assert!(assign("cat", "2", false));
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let path = "/equipe/relatorios/emprestimos";
    let page =
        |cookie: &str, query: &str| request(address, "GET", &format!("{path}{query}"), cookie, "");
    assert_status(&page("", ""), 303);
    assert_status(&page(&sign_in(address, "cat"), ""), 403);
    let first = page(&cir, "?branch=2");
    assert_status(&first, 200);
    assert!(first.contains("cache-control: no-store"));
    assert_eq!(first.matches("<td>Biblioteca Central</td>").count(), 50);
    assert!(!first.contains("<td>Anexo</td>"));
    assert!(
        first.contains("Loans 1 to 50 of 51. The first due first."),
        "{first}"
    );
    assert!(first.contains(&format!("href=\"{path}?pagina=2\"")));
    let last = page(&cir, "?pagina=2");
    assert!(
        last.contains("<td>Biblioteca Central</td><td>B52</td><td>Dom Casmurro</td>"),
        "{last}"
    );
    assert!(last.contains("Loans 51 to 51 of 51."));
    // A page past the end goes to the last one.
    let past = page(&cir, "?pagina=9");
    assert_status(&past, 303);
    assert!(
        past.contains(&format!("location: {path}?pagina=2")),
        "{past}"
    );
    assert_eq!(last.matches("<td>Biblioteca Central</td>").count(), 1);
    let overdue = page(&cir, "?due_before=2026-03-10");
    assert_status(&overdue, 200);
    assert!(overdue.contains(&format!(
        "href=\"{path}?pagina=2&#38;due_before=2026-03-10\""
    )));
    assert!(!overdue.contains("<td>Anexo</td>"));
    let last_overdue = page(&cir, "?pagina=2&due_before=2026-03-10");
    assert!(
        last_overdue
            .contains("<td>B52</td><td>Dom Casmurro</td><td>2026-03-09 00:00</td><td>1</td>"),
        "{last_overdue}"
    );
    db.execute(
        "UPDATE loans SET due='2026-03-08T23:59:00-03:00[America/Sao_Paulo]' WHERE id=52",
        [],
    )
    .unwrap();
    let boundary = page(&cir, "?due_before=2026-03-09");
    assert_eq!(boundary.matches("<td>Biblioteca Central</td>").count(), 1);
    assert!(boundary.contains("<td>B52</td>") && boundary.contains("<td>1</td>"));
    assert_status(&page(&cir, "?due_before=invalid"), 400);
    check_daily_returns(&db, address, &cir);
    db.execute("DELETE FROM report_branch_grants WHERE branch_id=1", [])
        .unwrap();
    let revoked = page(&cir, "");
    assert_status(&revoked, 200);
    assert!(revoked.contains("No open loans at your assigned branches."));
    assert!(!revoked.contains("<td>"));
    let returns = |number: u8| {
        let day = format!("/equipe/relatorios/devolucoes?day=2026-03-09&pagina={number}");
        request(address, "GET", &day, &cir, "")
    };
    // The second page is past the end now, and the first one shows nothing.
    assert_status(&returns(2), 303);
    let revoked_returns = returns(1);
    assert_status(&revoked_returns, 200);
    assert!(!revoked_returns.contains("<td>"));
}

/// The page under its header: the header names every branch in its menu of the session's
/// active branch (interface §22 item 2), which says nothing about what the report shows.
fn in_main(page: &str) -> &str {
    page.split_once("<main").map_or(page, |(_, main)| main)
}

fn studio_library(data: &std::path::Path) -> rusqlite::Connection {
    library(data);
    stock(data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login IN ('cir','cat');
         INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='cir';
         INSERT INTO report_branch_grants SELECT id,1 FROM staff_accounts WHERE login='cir';",
    ).unwrap();
    db
}

#[test]
fn studio_circulation_checks_the_desk_and_permissions_again_for_csv() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "INSERT INTO returned_loans(item_id,branch_id,issued_at,due,on_site,return_branch_id,returned_at,category_id)
         VALUES (1,2,'2026-03-02','2026-03-09',0,1,'2026-03-09T23:59:00-03:00',1);",
    ).unwrap();
    let (_server, address) = start(data.path());
    let path = "/equipe/relatorios/estudio/circulacao";
    let get = |cookie: &str| request(address, "GET", path, cookie, "");
    assert_status(&get(""), 303);
    assert_status(&get(&sign_in(address, "cat")), 403);
    let cir = sign_in(address, "cir");
    let form = get(&cir);
    assert_status(&form, 200);
    assert!(form.contains("Biblioteca Central") && !in_main(&form).contains(">Anexo<"));
    let token = csrf(&form);
    let post = |branch: i64, end: &str, format: &str, csrf: &str| {
        request(
            address,
            "POST",
            path,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={csrf}&branch={branch}&from=2026-03-02&to={end}&format={format}"),
        )
    };
    let forged = request(
        address,
        "POST",
        path,
        &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&branch=assigned&from=2026-03-02&to=2026-03-09&format=csv"),
    );
    assert_status(&forged, 422);
    let export = || post(1, "2026-03-09", "csv", token);
    let categories = || post(1, "2026-03-09", "csv&grouping=category", token);
    assert_status(&post(1, "2026-03-09", "csv&grouping=patron", token), 422);
    assert_status(&post(2, "2026-03-09", "csv&grouping=category", token), 403);
    assert_status(&post(2, "2026-03-09", "csv", token), 403);
    assert_status(&post(1, "2026-03-09", "html", "wrong"), 403);
    for end in ["invalid", "2026-03-01", "2027-03-03"] {
        assert_status(&post(1, end, "csv", token), 422);
    }
    let csv = export();
    assert_status(&csv, 200);
    assert!(csv.contains("cache-control: no-store"));
    assert!(csv.ends_with("2026-03-09,Biblioteca Central,0,1\r\nTotal,Biblioteca Central,0,1\r\n"));
    let file = file_of(&csv);
    assert!(!file.contains("23:59") && !file.contains("Silva"));
    let grouped = categories();
    assert_status(&grouped, 200);
    assert!(grouped.contains("relatorio-circulacao-categorias.csv"));
    assert!(
        grouped.ends_with("Estudante,Biblioteca Central,0,1\r\nTotal,Biblioteca Central,0,1\r\n")
    );
    assert!(!grouped.contains("2026-03") && !grouped.contains("Silva"));
    let page = post(1, "2026-03-09", "html&grouping=category", token);
    assert_status(&page, 200);
    assert!(page.contains(r#"value="category" selected"#));
    assert!(page.contains("<td>Estudante</td><td>Biblioteca Central</td><td>0</td><td>1</td>"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&export(), 403);
    assert_status(&categories(), 403);
    let html = post(1, "2026-03-09", "html", token);
    assert_status(&html, 200);
    assert!(html.contains("<td>2026-03-09</td><td>Biblioteca Central</td><td>0</td><td>1</td>"));
    db.execute_batch("INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='cir';
                      DELETE FROM report_branch_grants;").unwrap();
    assert_status(&export(), 403);
    assert_status(&categories(), 403);
    assert_status(&post(1, "2026-03-09", "html", token), 403);
    assert!(!get(&cir).contains("name=\"branch\""));
}

#[test]
fn studio_patron_totals_require_the_home_branch_and_only_export_counts() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch("UPDATE patrons SET last_issued_on='2026-03-02';")
        .unwrap();
    let (_server, address) = start(data.path());
    let path = "/equipe/relatorios/estudio/leitores";
    let get = |cookie: &str| request(address, "GET", path, cookie, "");
    assert_status(&get(""), 303);
    assert_status(&get(&sign_in(address, "cat")), 403);
    let cir = sign_in(address, "cir");
    let form = get(&cir);
    assert_status(&form, 200);
    assert!(form.contains("Biblioteca Central") && !in_main(&form).contains(">Anexo<"));
    assert!(!form.contains(r#"name="to""#));
    let token = csrf(&form);
    let post = |branch: &str, since: &str, format: &str, csrf: &str| {
        request(
            address,
            "POST",
            path,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={csrf}&branch={branch}&from={since}&format={format}"),
        )
    };
    let export = || post("1", "2026-03-02", "csv", token);
    assert_status(&post("2", "2026-03-02", "csv", token), 403);
    assert_status(&post("1", "2026-03-02", "html", "wrong"), 403);
    assert_status(&post("1", "2026-02-29", "csv", token), 422);
    assert_status(&post("1", "2026-03-02", "csv&to=2026-03-03", token), 422);
    let csv = export();
    assert_status(&csv, 200);
    assert!(csv.contains("cache-control: no-store") && csv.contains("relatorio-leitores.csv"));
    assert!(csv.ends_with("Biblioteca Central,Estudante,1,1\r\nTotal,,1,1\r\n"));
    for value in ["Silva", "000123", "ana@example.org", "2026-03-02"] {
        assert!(!csv.contains(value));
    }
    let compare = || post("assigned", "2026-03-02", "csv", token);
    let one = compare();
    assert_status(&one, 200);
    assert!(one.ends_with("Biblioteca Central,1,1\r\nTotal,1,1\r\n"));
    assert!(!one.contains("Anexo") && !one.contains("Estudante"));
    db.execute(
        "INSERT INTO report_branch_grants SELECT id,2 FROM staff_accounts WHERE login='cir'",
        [],
    )
    .unwrap();
    let comparison = compare();
    assert_status(&comparison, 200);
    assert!(comparison.contains("relatorio-leitores-unidades.csv"));
    assert!(comparison.ends_with("Anexo,0,0\r\nBiblioteca Central,1,1\r\nTotal,1,1\r\n"));
    let page = post("assigned", "2026-03-02", "html", token);
    assert_status(&page, 200);
    assert!(page.contains(r#"value="assigned" selected"#));
    assert!(page.contains("<td>Anexo</td><td>0</td><td>0</td>"));
    db.execute("DELETE FROM report_branch_grants WHERE branch_id=2", [])
        .unwrap();
    assert!(!compare().contains("Anexo"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&export(), 403);
    assert_status(&compare(), 403);
    let html = post("1", "2026-03-03", "html", token);
    assert_status(&html, 200);
    assert!(html.contains("<td>Biblioteca Central</td><td>Estudante</td><td>1</td><td>0</td>"));
    db.execute_batch("INSERT INTO staff_permissions SELECT id,'report_export' FROM staff_accounts WHERE login='cir';
                      DELETE FROM report_branch_grants;").unwrap();
    assert_status(&export(), 403);
    assert_status(&compare(), 403);
    assert_status(&post("1", "2026-03-02", "html", token), 403);
    assert!(!get(&cir).contains("name=\"branch\""));
}

#[test]
fn circulation_comparison_rechecks_every_desk_and_exports_only_branch_counts() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "INSERT INTO returned_loans(item_id,branch_id,issued_at,due,on_site,return_branch_id,returned_at)
         VALUES (1,2,'2026-03-02','2026-03-09',0,1,'2026-03-09T23:59:00-03:00');
         INSERT INTO local_uses(item_id,branch_id,used_at)
         VALUES (1,1,'2026-03-02'),(1,1,'2026-03-02'),(1,2,'2026-03-09');",
    ).unwrap();
    let (_server, address) = start(data.path());
    let path = "/equipe/relatorios/estudio/circulacao-por-unidade";
    let get = |cookie: &str| request(address, "GET", path, cookie, "");
    assert_status(&get(""), 303);
    assert_status(&get(&sign_in(address, "cat")), 403);
    let cir = sign_in(address, "cir");
    let form = get(&cir);
    assert_status(&form, 200);
    assert!(form.contains(r#"name="branch" value="assigned""#));
    assert!(!form.contains("name=\"grouping\""));
    let token = csrf(&form);
    let post = |branch: &str, end: &str, format: &str, csrf: &str| {
        request(
            address,
            "POST",
            path,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={csrf}&branch={branch}&from=2026-03-02&to={end}&format={format}"),
        )
    };
    let export = || post("assigned", "2026-03-09", "csv", token);
    assert_status(&post("2", "2026-03-09", "csv", token), 422);
    assert_status(
        &post("assigned", "2026-03-09", "csv&grouping=day", token),
        422,
    );
    assert_status(&post("assigned", "2026-03-09", "csv", "wrong"), 403);
    for end in ["invalid", "2026-03-01", "2027-03-03"] {
        assert_status(&post("assigned", end, "csv", token), 422);
    }
    let one = export();
    assert_status(&one, 200);
    assert!(one.ends_with("Biblioteca Central,0,1,2\r\nTotal,0,1,2\r\n"));
    let file = file_of(&one);
    assert!(!file.contains("Anexo") && !file.contains("23:59") && !file.contains("Silva"));
    db.execute(
        "INSERT INTO report_branch_grants SELECT id,2 FROM staff_accounts WHERE login='cir'",
        [],
    )
    .unwrap();
    let both = export();
    assert_status(&both, 200);
    assert!(
        both.contains("relatorio-circulacao-unidades.csv")
            && both.contains("cache-control: no-store")
    );
    assert!(both.ends_with("Anexo,1,0,1\r\nBiblioteca Central,0,1,2\r\nTotal,1,1,3\r\n"));
    db.execute("DELETE FROM report_branch_grants WHERE branch_id=2", [])
        .unwrap();
    assert!(!export().contains("Anexo"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&export(), 403);
    let html = post("assigned", "2026-03-09", "html", token);
    assert_status(&html, 200);
    assert!(html.contains("<td>Biblioteca Central</td><td>0</td><td>1</td><td>2</td>"));
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    assert_status(&post("assigned", "2026-03-09", "html", token), 403);
    assert!(!get(&cir).contains("name=\"branch\""));
}

#[test]
fn circulation_blocks_keep_periods_and_grants_out_of_saved_revisions() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "INSERT INTO local_uses(item_id,branch_id,used_at)
         VALUES (1,1,'2026-03-02'),(1,1,'2026-03-03'),(1,2,'2026-03-02');
         INSERT INTO staff_permissions SELECT id,'report_sql' FROM staff_accounts WHERE login='cir';"
    ).unwrap();
    let (_server, address) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let template = "/modelo?template=circulation";
    let cir = sign_in(address, "cir");
    let get = |cookie: &str, suffix: &str| {
        request(address, "GET", &format!("{path}{suffix}"), cookie, "")
    };
    assert_status(&get(&sign_in(address, "cat"), template), 403);
    assert!(get(&cir, "/modelos").contains(template));
    let form = get(&cir, template);
    assert_status(&form, 200);
    assert_opens_in_blocks(&form, "movements", &["from", "to"]);
    assert_no_action(&form, &["sql", "browse", "count", "full_csv", "to_sql"]);
    let token = csrf(&form);
    let blocks = r#"{"version":101,"columns":["local_uses","branch_name"],"filter":{"greater":"local_uses"}}"#;
    let post = |definition: &str, end: &str, format: &str| {
        request(
            address,
            "POST",
            path,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!(
                "csrf={token}&name=DeskTotals&mode=blocks&definition={definition}&value=0&from=2026-03-02&to={end}&format={format}"
            ),
        )
    };
    let run = |format: &str| post(blocks, "2026-03-02", format);
    let html = run("html");
    assert_status(&html, 200);
    assert!(html.contains("<td>1</td><td>Biblioteca Central</td>"));
    assert!(!in_main(&html).contains("Anexo"));
    let notes = explanation(&html);
    assert!(notes.contains("2026-03-02") && notes.contains("In-house uses"));
    assert!(notes.contains("Block filters applied"));
    assert!(!notes.contains("Biblioteca Central") && !notes.contains("Checkouts"));
    let empty = post(&blocks.replace("greater", "less"), "2026-03-02", "html");
    assert!(explanation(&empty).contains("No matching rows"));
    assert!(!explanation(&empty).contains("In-house uses"));

    let json = post(blocks, "2026-03-03", "json");
    assert_status(&json, 200);
    assert!(!json.contains("circulation-explanation"));
    assert!(json.contains("circulation-preview.json") && json.contains("cache-control: no-store"));
    assert!(json.contains(r#""rows":[[2,"Biblioteca Central"]]"#));
    assert_status(&post(blocks, "2027-03-03", "html"), 422);
    assert_status(&post(blocks, "", "html"), 422);
    assert_status(
        &post(
            &blocks.replace("branch_name", "item_id"),
            "2026-03-02",
            "save",
        ),
        422,
    );
    for action in ["browse", "count", "full_csv", "to_sql"] {
        assert_status(&run(action), 400);
    }
    assert_status(&run("save"), 303);
    assert_status(&run("save&id=1&revision=1"), 303);
    let inventory = r#"{"version":1,"columns":["item_id"]}"#;
    // A report of the catalog is not saved from this form.
    assert_status(&post(inventory, "2026-03-02", "save&id=1&revision=2"), 400);
    assert!(get(&cir, "").contains("DeskTotals"));
    // A test of a total has no block, so changing the report leads to the form, not back here.
    for change in ["/1/montar", "/1/historico?edit=true"] {
        assert!(get(&cir, change).contains("location: /equipe/relatorios/estudio?id=1&form=true"));
    }
    assert!(get(&cir, "?id=1").contains("/equipe/relatorios/estudio/1/rodar"));
    assert!(get(&cir, "?id=1&form=true").contains(r#"data-source-version="101""#));
    let file = get(&cir, "/1/definicao");
    assert_status(&file, 200);
    assert!(
        file.contains(blocks)
            && !file.contains("Biblioteca Central")
            && !file.contains("2026-03-02")
    );
    db.execute("UPDATE report_branch_grants SET branch_id=2", [])
        .unwrap();
    let moved = run("csv");
    assert!(moved.contains("1,Anexo") && !moved.contains("Biblioteca Central"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    assert_status(&run("json"), 403);
    assert_status(&run("html"), 200);
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    assert_status(&run("html"), 403);
    assert_status(&run("save&id=1&revision=2"), 403);
    assert_status(&get(&cir, template), 403);
    assert!(!get(&cir, "/modelos").contains(template));
    assert!(!get(&cir, "").contains("DeskTotals"));
    for suffix in ["?id=1", "/1/historico", "?id=1&copy_revision=1"] {
        assert_status(&get(&cir, suffix), 404);
    }
}

#[test]
fn patron_blocks_use_current_home_grants_and_an_inclusive_activity_threshold() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "UPDATE patrons SET last_issued_on='2026-03-02';
         INSERT INTO patrons(cardnumber,surname,branch_id,category_id,enrolled,expires,last_issued_on,anonymized_at)
         VALUES ('p2','Expired',1,1,'2020-01-01','2021-01-01',NULL,NULL),
                ('p3','Excluded',1,1,'2020-01-01','2030-01-01','2026-03-03','2026-03-04'),
                ('p4','Elsewhere',2,1,'2020-01-01','2030-01-01','2026-03-03',NULL);"
    ).unwrap();
    let (_server, address) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let template = "/modelo?template=patrons";
    let cir = sign_in(address, "cir");
    let get = |cookie: &str, suffix: &str| {
        request(address, "GET", &format!("{path}{suffix}"), cookie, "")
    };
    assert_status(&get(&sign_in(address, "cat"), template), 403);
    assert!(get(&cir, "/modelos").contains(template));
    let form = get(&cir, template);
    assert_status(&form, 200);
    assert_opens_in_blocks(&form, "patrons", &["since"]);
    let token = csrf(&form);
    let blocks = r#"{"version":102,"columns":["branch_name","registered","active"],"filter":null}"#;
    let post = |definition: &str, date: &str, format: &str| {
        request(
            address,
            "POST",
            path,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!(
                "csrf={token}&name=PatronTotals&mode=blocks&definition={definition}&value=0&from={date}&format={format}"
            ),
        )
    };
    let run = |format: &str| post(blocks, "2026-03-02", format);
    let csv = run("csv");
    assert_status(&csv, 200);
    assert!(!run("html").contains("circulation-explanation"));
    assert!(csv.contains("patrons-preview.csv") && csv.ends_with("Biblioteca Central,2,1\r\n"));
    for excluded in ["Silva", "Expired", "Anexo", "Estudante", "2026-03-02"] {
        assert!(!csv.contains(excluded));
    }
    assert!(post(blocks, "2026-03-03", "csv").ends_with("Biblioteca Central,2,0\r\n"));
    assert_status(&post(blocks, "2026-02-29", "html"), 422);
    assert_status(&run("html&to=2026-03-03"), 422);
    assert_status(&run("full_csv"), 400);
    // A field of other rows, and one that no source has.
    for (field, status) in [("checkouts", 422), ("item_id", 422), ("patron_id", 400)] {
        assert_status(
            &post(&blocks.replace("active", field), "2026-03-02", "save"),
            status,
        );
    }
    assert_status(&run("save"), 303);
    assert_opens_in_blocks(&get(&cir, "/1/montar"), "patrons", &["since"]);
    let file = get(&cir, "/1/definicao");
    assert!(
        file.contains(blocks)
            && !file.contains("2026-03-02")
            && !file.contains("Biblioteca Central")
    );
    db.execute_batch(
        "INSERT INTO report_branch_grants SELECT id,2 FROM staff_accounts WHERE login='cir';
                     UPDATE patrons SET branch_id=1 WHERE cardnumber='p4';",
    )
    .unwrap();
    assert!(run("csv").ends_with("Anexo,0,0\r\nBiblioteca Central,3,2\r\n"));
    let filtered =
        r#"{"version":102,"columns":["registered","branch_name"],"filter":{"greater":"active"}}"#;
    let json = post(filtered, "2026-03-02", "json");
    assert!(json.contains(r#""rows":[[3,"Biblioteca Central"]]"#));
    db.execute("DELETE FROM report_branch_grants WHERE branch_id=1", [])
        .unwrap();
    assert!(run("csv").ends_with("Anexo,0,0\r\n"));
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='operate_desk'",
        [],
    )
    .unwrap();
    assert_status(&run("html"), 403);
    assert_status(&run("csv"), 403);
    assert_status(&get(&cir, "?id=1"), 404);
    assert_status(&get(&cir, "/1/definicao"), 404);
    assert!(!get(&cir, "").contains("PatronTotals"));
}

#[test]
fn guided_report_opens_scoped_blocks_without_running_or_saving_them() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "INSERT INTO local_uses(item_id,branch_id,used_at)
         VALUES (1,1,'2026-03-01'),(1,1,'2026-03-31'),(1,1,'2026-04-01'),(1,2,'2026-03-02');
         DELETE FROM staff_permissions WHERE permission='report_export';",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let studio = "/equipe/relatorios/estudio";
    let path = "/equipe/relatorios/estudio/assistente";
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let get = |cookie: &str| request(address, "GET", path, cookie, "");
    let list = |cookie: &str| request(address, "GET", &format!("{studio}/modelos"), cookie, "");
    assert_status(&get(""), 303);
    assert_status(&get(&cat), 403);
    assert!(!list(&cat).contains(path));
    assert!(list(&cir).contains(path));
    let form = get(&cir);
    assert_status(&form, 200);
    assert!(form.contains("cache-control: no-store"));
    let token = csrf(&form);
    let headers = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let propose = |csrf: &str, text: &str| {
        request(
            address,
            "POST",
            path,
            &headers,
            &format!("csrf={csrf}&text={text}"),
        )
    };
    let text = "Compare usos locais e devoluções por unidade de 2026-03-01 a 2026-03-31";
    assert_status(&propose("wrong", text), 403);
    assert_status(&propose(token, &"x".repeat(4097)), 413);
    let forged = propose(token, &format!("{text}&format=save"));
    assert_status(&forged, 422);
    assert!(!forged.contains("unknown field") && forged.contains("cache-control: no-store"));
    let refused = propose(token, &format!("{text} <untrustedSentinel>"));
    assert_status(&refused, 422);
    assert!(!refused.contains("untrustedSentinel") && !refused.contains("report-editor"));
    let page = propose(token, text);
    assert_status(&page, 200);
    assert!(page.contains("cache-control: no-store"));
    assert!(page.contains(r#"data-source-version="101""#));
    assert!(page.contains(r#"name="from" value="2026-03-01""#));
    assert!(page.contains(r#"name="to" value="2026-03-31""#));
    assert!(!page.contains("preview-title") && !page.contains("studio-sql"));
    assert!(!page.contains("circulation-explanation"));
    let definition = editor_definition(&page);
    assert_eq!(
        definition,
        r#"{"version":101,"columns":["branch_name","local_uses","returns"],"filter":null}"#
    );
    let relative = "Compare usos locais e devoluções por unidade nos últimos 30 dias";
    assert_rolling_draft(&propose(token, relative), &definition);
    let unsupported = propose(token, &format!("{relative} ou Sentinel"));
    assert_status(&unsupported, 422);
    assert!(!unsupported.contains("Sentinel") && !unsupported.contains("report-editor"));
    let count = || {
        db.query_row("SELECT count(*) FROM report_definitions", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!(count(), 0);
    let submit = |action: &str| {
        request(
            address,
            "POST",
            studio,
            &headers,
            &format!(
                "csrf={token}&name=March&mode=blocks&definition={definition}&from=2026-03-01&to=2026-03-31&format={action}"
            ),
        )
    };
    let preview = submit("html");
    assert_status(&preview, 200);
    assert!(preview.contains("<td>Biblioteca Central</td><td>2</td><td>0</td>"));
    assert!(!in_main(&preview).contains("Anexo"));
    let notes = explanation(&preview);
    assert!(notes.contains("2026-03-01") && notes.contains("2026-03-31"));
    assert!(notes.contains("In-house uses") && notes.contains("Returns"));
    assert!(!notes.contains("Block filters applied") && !notes.contains("Checkouts"));
    assert_status(&submit("csv"), 403);
    assert_eq!(count(), 0);
    assert_status(&submit("save"), 303);
    assert_eq!(count(), 1);
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    assert_status(&get(&cir), 403);
    assert_status(&propose(token, text), 403);
    assert_status(&propose(token, relative), 403);
    assert_status(&submit("html"), 403);
    assert_status(&submit("save"), 403);
    assert!(!list(&cir).contains(path));
}

#[test]
fn a_report_of_loans_tells_an_account_without_report_branches_what_is_missing() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    let (_server, address) = start(data.path());
    let cir = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    for path in ["assistente", "modelo?template=circulation"] {
        let path = format!("/equipe/relatorios/estudio/{path}");
        let refused = request(address, "GET", &path, &cir, "");
        assert_status(&refused, 403);
        for said in [
            "cir",
            "has no report branches.",
            "would have nothing to count",
            "Whoever manages staff accounts",
        ] {
            assert!(refused.contains(said), "{path}: {said}");
        }
        assert!(!refused.contains("did not say which permission"));
    }
}

fn explanation(page: &str) -> &str {
    page.split_once(r#"<details id="circulation-explanation">"#)
        .unwrap()
        .1
        .split_once("</details>")
        .unwrap()
        .0
}

fn assert_rolling_draft(draft: &str, definition: &str) {
    assert_status(draft, 200);
    assert_eq!(editor_definition(draft), definition);
    assert!(!draft.contains("preview-title") && !draft.contains("últimos 30 dias"));
    let date_input = |name: &str| {
        draft
            .split_once(&format!(r#"name="{name}" value=""#))
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .parse::<jiff::civil::Date>()
            .unwrap()
    };
    let span = date_input("from").until(date_input("to")).unwrap();
    assert_eq!(span.get_days() + 1, 30);
}

fn assert_no_action(form: &str, actions: &[&str]) {
    for action in actions {
        assert!(!form.contains(&format!(r#"value="{action}""#)), "{action}");
    }
}

/// The page opens a line for each branch in the block editor, measured over this list, with
/// these questions and no other.
fn assert_opens_in_blocks(page: &str, list: &str, questions: &[&str]) {
    let page = page.replace("&#34;", "\"").replace("&quot;", "\"");
    let (_, definition) = page
        .split_once(r#"<textarea name="definition" hidden>"#)
        .unwrap_or_else(|| panic!("the page has no block editor: {page}"));
    let definition = definition.split_once("</textarea>").unwrap().0;
    let definition: serde_json::Value = serde_json::from_str(definition.trim()).unwrap();
    let text = |of: &serde_json::Value, at: &str| {
        let found = of.pointer(at).and_then(serde_json::Value::as_str);
        found
            .unwrap_or_else(|| panic!("{at}: {definition}"))
            .to_owned()
    };
    assert_eq!(text(&definition, "/entity"), "branch");
    assert_eq!(text(&definition, "/show/rows/columns/1/list/of"), list);
    let asked: Vec<_> = (definition
        .get("questions")
        .and_then(|asked| asked.as_array()))
    .into_iter()
    .flatten()
    .map(|question| text(question, "/name"))
    .collect();
    assert_eq!(asked, questions, "{definition}");
}

fn editor_definition(page: &str) -> String {
    page.split_once(r#"name="definition" value=""#)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .replace("&#34;", "\"")
        .replace("&quot;", "\"")
}

#[test]
fn guided_count_filter_runs_on_assigned_totals_with_an_editable_parameter() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute_batch(
        "INSERT INTO local_uses(item_id,branch_id,used_at)
         VALUES (1,1,'2026-03-01'),(1,1,'2026-03-31'),(1,1,'2026-04-01'),
                (1,2,'2026-03-01'),(1,2,'2026-03-31');",
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let studio = "/equipe/relatorios/estudio";
    let path = format!("{studio}/assistente");
    let cir = sign_in(address, "cir");
    let form = request(address, "GET", &path, &cir, "");
    let token = csrf(&form);
    let headers = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let propose = |suffix: &str| {
        request(
            address,
            "POST",
            &path,
            &headers,
            &format!(
                "csrf={token}&text=usos locais por unidade de 2026-03-01 a 2026-03-31 com pelo menos 2 usos locais{suffix}"
            ),
        )
    };
    let refused = propose(" ou nomes Sentinel");
    assert_status(&refused, 422);
    assert!(!refused.contains("Sentinel") && !refused.contains("report-editor"));
    let editor = propose("");
    assert_status(&editor, 200);
    assert!(editor.contains(r#"name="value" value="2""#));
    assert!(!editor.contains("preview-title"));
    let definition = editor_definition(&editor);
    assert_eq!(
        definition,
        r#"{"version":101,"columns":["branch_name","local_uses"],"filter":{"greater_or_equal":"local_uses"}}"#
    );
    let run = |value: i64| {
        request(
            address,
            "POST",
            studio,
            &headers,
            &format!(
                "csrf={token}&name=March&mode=blocks&definition={definition}&value={value}&from=2026-03-01&to=2026-03-31&format=html"
            ),
        )
    };
    let included = run(2);
    assert_status(&included, 200);
    assert!(included.contains("<td>Biblioteca Central</td><td>2</td>"));
    assert!(!in_main(&included).contains("Anexo"));
    assert!(explanation(&included).contains("In-house uses · At least the parameter · 2"));
    let excluded = run(3);
    assert!(explanation(&excluded).contains("No matching rows"));
    assert!(explanation(&excluded).contains("Filter expression · At least the parameter · 3"));
    assert_eq!(editor_definition(&excluded), definition);
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    assert_status(&propose(""), 403);
    assert_status(&run(2), 403);
}

#[test]
fn contextual_help_for_reports_rechecks_permissions_and_branch_scope() {
    let data = tempfile::tempdir().unwrap();
    let db = studio_library(data.path());
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_export'",
        [],
    )
    .unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let bar = |cookie| request(address, "GET", "/equipe/barra", cookie, "");
    let cir_bar = bar(&cir);
    let cat_bar = bar(&cat);
    let token = csrf(&cir_bar);
    let read = |topic: &str, cookie: &str, csrf: &str| {
        let response = request(
            address,
            "GET",
            &format!("/equipe/ia/ajuda/{topic}?q=PrivateSentinel"),
            &format!("{cookie}x-elzevir-csrf: {csrf}\r\n"),
            "",
        );
        assert!(response.contains("cache-control: no-store"));
        assert!(!response.contains("PrivateSentinel") && !response.contains(token));
        assert!(!response.contains("Biblioteca Central") && !response.contains("Anexo"));
        response
    };
    let topics = [
        (
            "report-request",
            "modelo?template=circulation",
            "last month",
        ),
        ("report-editor", "assistente", "integer parameter"),
        ("report-preview", "assistente", "displayed rows"),
    ];
    assert_status(&read("report-request", "", ""), 401);
    for (topic, page, phrase) in topics {
        assert_status(&read(topic, &cir, csrf(&cat_bar)), 403);
        assert_status(&read(topic, &cat, csrf(&cat_bar)), 403);
        let response = read(topic, &cir, token);
        assert_status(&response, 200);
        assert!(response.contains(phrase));
        assert!(response.contains(&format!(r#""href":"/equipe/relatorios/estudio/{page}""#)));
        let link = format!("/equipe/relatorios/estudio/{page}");
        assert_status(&request(address, "GET", &link, &cir, ""), 200);
    }
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_studio'",
        [],
    )
    .unwrap();
    assert_status(&read("report-editor", &cir, token), 403);
    db.execute("INSERT INTO staff_permissions SELECT id,'report_studio' FROM staff_accounts WHERE login='cir'", []).unwrap();
    assert_status(&read("report-preview", &cir, token), 200);
    db.execute("DELETE FROM report_branch_grants", []).unwrap();
    for (topic, _, _) in topics {
        assert_status(&read(topic, &cir, token), 403);
    }
    assert_status(&read("search", &cir, token), 200);
}
