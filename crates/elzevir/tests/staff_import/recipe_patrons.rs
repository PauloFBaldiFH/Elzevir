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
    stage_rows(addr, cookie, READERS)
}

/// Uploads `rows` as the patrons file and returns the set's page address.
pub(super) fn stage_rows(addr: SocketAddr, cookie: &str, rows: &str) -> String {
    let root = "/equipe/importar/leitores";
    let home = request(addr, "GET", root, &format!("Cookie: {cookie}\r\n"), "");
    assert_status(&home, 200);
    let body = format!(
        "--B\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n--B\r\nContent-Disposition: form-data; name=\"origin\"\r\n\r\nbiblioteca-ficticia\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"leitores.csv\"\r\n\r\n{rows}\r\n--B--\r\n",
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
pub(super) fn recipe(page: &str) -> String {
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

/// Stages fictional titles and the patrons as Bia, a mixed set, and returns
/// the batch with its version 4 recipe.
fn mixed_source(data: &Path) -> (String, String) {
    use sha2::Digest;
    let titles = "id,titulo\n1,Dom Casmurro\n2,Iracema\n";
    let titles_path = data.join("obras.csv");
    let readers_path = data.join("leitores.csv");
    std::fs::write(&titles_path, titles).unwrap();
    std::fs::write(&readers_path, READERS).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "biblioteca-ficticia"])
        .arg(&titles_path)
        .arg(&readers_path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap().to_owned();
    let digest = |bytes: &str| format!("{:x}", sha2::Sha256::digest(bytes.as_bytes()));
    let numbered = |key: &str, values: &[&str]| -> Vec<serde_json::Value> {
        values
            .iter()
            .enumerate()
            .map(|(i, value)| serde_json::json!({"position": i + 1, key: value}))
            .collect()
    };
    let recipe = serde_json::json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": elzevir_app::import::recipe::Engine::current(),
        "source": {"members": [
            {"sha256": digest(titles), "reader": "columns-csv",
             "columns": numbered("header", &["id", "titulo"]), "primary_key": [1]},
            {"sha256": digest(READERS), "reader": "columns-csv",
             "columns": numbered("header", &["matricula", "cartao", "nome", "cpf", "tipo"]),
             "primary_key": [1]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": numbered("target", &["ignore", "Work.title"]),
            "patrons": {
                "member": 2,
                "agency": "cadastro-ficticio",
                "branch": 1,
                "category": {"column": 5, "map": {"A": 2, "I": 3, "Z": 9}},
                "enrolled": "2026-01-01",
                "columns": numbered("target", &["ignore", "cardnumber", "surname", "cpf", "category"])
            }
        }
    });
    (id, recipe.to_string())
}

#[test]
fn staff_write_the_patrons_of_a_mixed_set_after_its_catalog_pages() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    library(data);
    let (id, recipe) = mixed_source(data);
    let (_server, addr) = start(data);
    let bia = sign_in(addr, "bia");
    let ana = sign_in(addr, "ana");
    let url = format!("{IMPORT}/{id}");
    let page = request(addr, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let args = format!(
        "csrf={token}&revision=1&recipe={}",
        elzevir_web_templates::url_encode(&recipe)
    );

    // The rehearsal shows the patron part after the catalog columns, and a
    // decision posted for a patron column replaces the recipe's own.
    let rehearsal = form(addr, &format!("{url}/receita"), &bia, &args);
    assert_status(&rehearsal, 200);
    assert!(
        rehearsal.contains("Read from column 5 · 3 source values"),
        "{rehearsal}"
    );
    assert!(rehearsal.contains(&format!("action=\"{url}/receita/leitores\"")));
    assert!(rehearsal.contains("name=\"patron-target-4\" list=\"patron-targets\" value=\"cpf\""));
    assert_private(&rehearsal);
    let changed = form(
        addr,
        &format!("{url}/receita"),
        &bia,
        &format!("{args}&patron-target-4=ignore"),
    );
    assert_status(&changed, 200);
    assert!(changed.contains("name=\"patron-target-4\" list=\"patron-targets\" value=\"ignore\""));

    // Patron pages wait for the catalog pages, and a cataloguer without the
    // patrons permission never reaches them.
    let patron_route = format!("{url}/receita/leitores");
    assert_status(&form(addr, &patron_route, &bia, &args), 409);
    assert_status(&form(addr, &patron_route, &ana, &args), 403);

    let catalog_route = format!("{url}/receita/gravar");
    let catalog = form(addr, &catalog_route, &bia, &args);
    assert_status(&catalog, 200);
    assert!(!catalog.contains(&format!("action=\"{patron_route}\"")));
    let stamp = approval(&catalog).unwrap().to_owned();
    let written = form(
        addr,
        &catalog_route,
        &bia,
        &format!("{args}&approval={stamp}"),
    );
    assert_status(&written, 200);
    // The last catalog page offers the patron pages next.
    assert!(
        written.contains(&format!("action=\"{patron_route}\"")),
        "{written}"
    );

    let review = form(addr, &patron_route, &bia, &args);
    assert_status(&review, 200);
    assert_private(&review);
    assert!(review.contains("<dt>New patrons</dt><dd>2</dd>"));
    assert!(review.contains(&format!("href=\"{url}\"")));
    // A catalog stamp does not confirm a patron page.
    assert_status(
        &form(
            addr,
            &patron_route,
            &bia,
            &format!("{args}&approval={stamp}"),
        ),
        409,
    );
    let stamp = approval(&review).unwrap().to_owned();
    let done = form(
        addr,
        &patron_route,
        &bia,
        &format!("{args}&approval={stamp}"),
    );
    assert_status(&done, 200);
    assert!(done.contains("<dt>Patrons created</dt><dd>2</dd>"));
    assert_eq!(patrons(data), 2);
}

/// The "Propose recipe" button drafts a recipe from the staged patrons,
/// rehearses and keeps it, and shows what it wrote without a cell (spec
/// `import-recipe.md`, "Writing patrons", point 13).
#[test]
fn staff_propose_a_patron_recipe_from_the_staged_set() {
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
    let propose = format!("{url}/receita/propor");
    assert!(page.contains(&format!("action=\"{propose}\"")));
    assert!(page.contains("Propose recipe"));
    let args = format!("csrf={}&revision=1", csrf(&page));

    // A cataloguer without the patrons permission never reaches the members.
    let refused = form(addr, &propose, &ana, &args);
    assert!(!refused.starts_with("HTTP/1.0 200"), "{refused}");
    assert_status(&form(addr, &propose, &leo, "csrf=wrong&revision=1"), 403);
    assert_status(
        &form(
            addr,
            &propose,
            &leo,
            &format!("csrf={}&revision=9", csrf(&page)),
        ),
        409,
    );

    let proposal = form(addr, &propose, &leo, &args);
    assert_status(&proposal, 200);
    assert_private(&proposal);
    assert!(proposal.contains("Proposed from the files"));
    // The header names the card number, the surname and the CPF; "cartao"
    // would repeat the card number, so it stays pending.
    for (position, target) in [(1, "cardnumber"), (3, "surname"), (4, "cpf")] {
        assert!(
            proposal.contains(&format!(
                "<tr><th scope=\"row\">{position}</th><td>{target}</td><td>The column name</td></tr>"
            )),
            "{position} {target} in {proposal}"
        );
    }
    assert!(proposal.contains("Other columns that can be the key: 2, 3, 5"));
    // The branch and the category wait for the operator, so nothing can be
    // written yet.
    assert!(proposal.contains("Draft recipe"));
    assert!(!proposal.contains(&format!("action=\"{url}/receita/gravar\"")));
    assert!(proposal.contains("patron-target-2"));

    // The draft is kept as the set's recipe, ready to be edited and
    // rehearsed again on the same page.
    let canonical = proposal
        .split_once("<textarea id=\"patron-canonical\" name=\"recipe\" rows=\"20\" required>")
        .unwrap()
        .1
        .split_once("</textarea>")
        .unwrap()
        .0;
    let canonical = canonical.replace("&#34;", "\"");
    let draft: serde_json::Value = serde_json::from_str(&canonical).unwrap();
    assert_eq!(draft["version"], 4);
    assert_eq!(
        draft["source"]["members"][0]["primary_key"],
        serde_json::json!([1])
    );
    assert_eq!(draft["mapping"]["patrons"]["branch"], "pending");
    assert_eq!(patrons(data), 0);
}

/// A set where no column is filled and unique on every row gets no draft,
/// and the page says why without a cell.
#[test]
fn staff_proposal_refuses_a_set_without_a_key() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    account(data);
    let (_server, addr) = start(data);
    let leo = sign_in(addr, "leo");
    let url = stage_rows(
        addr,
        &leo,
        "nome,tipo\r\nLima Ficticia,A\r\nLima Ficticia,A\r\nSouza Inventada,\r\n",
    );
    let page = request(addr, "GET", &url, &format!("Cookie: {leo}\r\n"), "");
    let refused = form(
        addr,
        &format!("{url}/receita/propor"),
        &leo,
        &format!("csrf={}&revision=1", csrf(&page)),
    );
    assert_status(&refused, 422);
    assert!(refused.contains("no member has a column that can identify each patron"));
    assert!(!refused.contains("Lima Ficticia") && !refused.contains("Souza Inventada"));
}
