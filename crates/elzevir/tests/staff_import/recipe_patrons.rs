// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff rehearse a recipe on a set captured for patrons, review its page and
//! write it (spec `import-recipe.md`, "Writing patrons", point 12). Every
//! patron here is fictional.
use super::*;

/// Fictional patrons: a blank row, and a category the library does not have.
const READERS: &str = "matricula,cartao,nome,cpf,tipo\r\n\
001,C-100,Lima Ficticia,111.444.777-35,A\r\n\
002,C-101,Souza Inventada,,I\r\n\
,,,,\r\n\
003,C-102,Prado Exemplo,,Z\r\n";

/// One branch and two patron categories.
fn library(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches(id,name) VALUES(1,'Biblioteca');
         INSERT INTO patron_categories(id,name,enrolment_months) VALUES(2,'Leitor',12),(3,'Infantil',12);",
    )
    .unwrap();
}

/// Uploads the patrons as `cookie` and returns the set's page address.
fn stage(addr: SocketAddr, cookie: &str) -> String {
    let root = "/equipe/importar/leitores";
    let home = request(addr, "GET", root, &format!("Cookie: {cookie}\r\n"), "");
    assert_status(&home, 200);
    let body = format!(
        "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n--B\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\nbiblioteca-ficticia\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"leitores.csv\"\r\n\r\n{READERS}\r\n--B--\r\n",
        csrf(&home)
    );
    let upload = request(
        addr,
        "POST",
        root,
        &format!("Cookie: {cookie}\r\nContent-Type: multipart/form-data; boundary=B\r\n"),
        &body,
    );
    assert_status(&upload, 303);
    header(&upload, "location").to_owned()
}

/// The version 4 recipe for the member whose digest the set page lists.
fn recipe(page: &str) -> String {
    let sha256 = page
        .split_once("leitores.csv · <code>")
        .unwrap()
        .1
        .split_once('<')
        .unwrap()
        .0;
    let columns: Vec<_> = ["matricula", "cartao", "nome", "cpf", "tipo"]
        .iter()
        .enumerate()
        .map(|(i, header)| serde_json::json!({"position": i + 1, "header": header, "trim": true}))
        .collect();
    let targets: Vec<_> = ["ignore", "cardnumber", "surname", "cpf", "category"]
        .iter()
        .enumerate()
        .map(|(i, target)| serde_json::json!({"position": i + 1, "target": target}))
        .collect();
    serde_json::json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": elzevir_app::import::recipe::Engine::current(),
        "source": {"members": [{"sha256": sha256, "reader": "columns-csv",
            "columns": columns, "primary_key": [1]}]},
        "mapping": {"patrons": {
            "member": 1,
            "agency": "cadastro-ficticio",
            "branch": 1,
            "category": {"column": 5, "map": {"A": 2, "I": 3, "Z": 9}},
            "enrolled": "2026-01-01",
            "columns": targets
        }}
    })
    .to_string()
}

fn patrons(data: &Path) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
        .unwrap()
}

#[track_caller]
fn assert_private(page: &str) {
    for value in [
        "Lima Ficticia",
        "C-100",
        "111.444.777-35",
        "Souza Inventada",
    ] {
        assert!(!page.contains(value), "{value} in {page}");
    }
}

#[test]
fn staff_rehearse_review_and_write_a_patron_recipe_page() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    library(data);
    let (_server, addr) = start(data);
    let leo = sign_in(addr, "leo");
    let ana = sign_in(addr, "ana");
    let url = stage(addr, &leo);
    let page = request(addr, "GET", &url, &format!("Cookie: {leo}\r\n"), "");
    assert_status(&page, 200);
    assert!(page.contains(&format!("action=\"{url}/receita\"")));
    let token = csrf(&page).to_owned();
    let text = recipe(&page);
    let args = format!(
        "csrf={token}&revision=1&recipe={}",
        elzevir_web_templates::url_encode(&text)
    );

    // A cataloguer without the patrons permission never reaches the rehearsal.
    let refused = form(addr, &format!("{url}/receita"), &ana, &args);
    assert!(!refused.starts_with("HTTP/1.0 200"), "{refused}");
    assert_status(
        &form(
            addr,
            &format!("{url}/receita"),
            &leo,
            "csrf=wrong&revision=1&recipe=x",
        ),
        403,
    );

    let rehearsal = form(addr, &format!("{url}/receita"), &leo, &args);
    assert_status(&rehearsal, 200);
    assert!(rehearsal.contains(&format!("action=\"{url}/receita/gravar\"")));
    assert!(rehearsal.contains("patron-target-5"));
    assert!(rehearsal.contains("Recipe ready for import"));
    assert!(rehearsal.contains("Read from column 5 · 3 source values"));
    assert_private(&rehearsal);

    let write = format!("{url}/receita/gravar");
    let review = form(addr, &write, &leo, &args);
    assert_status(&review, 200);
    assert_private(&review);
    // Row 5 names a category the library does not have; the page skips it.
    assert!(review.contains(
        "<th scope=\"row\">5</th><td>The category is missing, not in its map or does not exist</td>"
    ));
    assert!(review.contains("<dt>New patrons</dt><dd>2</dd>"));
    let stamp = approval(&review).unwrap().to_owned();
    assert_eq!(patrons(data), 0);
    let stale = form(
        addr,
        &write,
        &leo,
        &format!(
            "{args}&approval={}",
            stamp.replace(char::is_alphanumeric, "0")
        ),
    );
    assert_status(&stale, 409);
    assert_eq!(patrons(data), 0);

    let written = form(addr, &write, &leo, &format!("{args}&approval={stamp}"));
    assert_status(&written, 200);
    assert_private(&written);
    assert!(approval(&written).is_none());
    assert!(written.contains("<dt>Patrons created</dt><dd>2</dd>"));
    assert_eq!(patrons(data), 2);
    assert_status(&form(addr, &write, &leo, &args), 409);
    assert_eq!(patrons(data), 2);
}
