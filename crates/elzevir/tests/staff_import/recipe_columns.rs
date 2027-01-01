// SPDX-License-Identifier: GPL-3.0-or-later
//! The diagnosis per column on the recipe review and the cleaning step the
//! operator declares there (ADR 0036, step 5b; spec `import-recipe.md`,
//! "Column diagnosis and declared cleaning", point 8). Every record and
//! patron here is fictional.
use super::*;

const BOOKS: &str = "id,titulo,isbn\n1,Dom Casmurro,978.0.306.40615.7\n2,Iracema,\n";

/// Stages the titles and returns the batch and a recipe for them.
fn books(data: &Path) -> (String, String) {
    use sha2::Digest;
    let file = data.join("obras.csv");
    std::fs::write(&file, BOOKS).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "test-library"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap().to_owned();
    let recipe = serde_json::json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": elzevir_app::import::recipe::Engine::current(),
        "source": {"members": [{
            "sha256": format!("{:x}", sha2::Sha256::digest(BOOKS.as_bytes())),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"},
                {"position": 2, "header": "titulo", "trim": true},
                {"position": 3, "header": "isbn"}
            ],
            "primary_key": [1]
        }]},
        "mapping": {"subject": 1, "columns": [
            {"position": 1, "target": "preserve"},
            {"position": 2, "target": "Work.title"},
            {"position": 3, "target": "Instance.catalog.isbn"}
        ]}
    });
    (id, recipe.to_string())
}

#[test]
fn staff_sees_what_a_column_refuses_and_declares_a_step() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (id, recipe) = books(dir.path());
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let route = format!("{url}/receita");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&page).to_owned();
    let post = |extra: &str| {
        form(
            address,
            &route,
            &bia,
            &format!(
                "csrf={token}&revision=1&recipe={}{extra}",
                elzevir_web_templates::url_encode(&recipe)
            ),
        )
    };
    let t = elzevir_web_templates::I18n::english().unwrap();

    let review = post("");
    assert_status(&review, 200);
    assert!(review.contains(&t.get("import-recipe-diagnosis")));
    let first = t.get("import-recipe-column-first");
    let refused = t.get("import-recipe-column-refused");
    assert!(review.contains(&format!("{refused}: 1 ({first} 2)")));
    let left = t.get("import-recipe-step-left");
    assert!(review.contains(&format!(
        "<option value=\"identifier\">{} · {left} 0</option>",
        t.get("import-recipe-step-identifier")
    )));
    // A date step does not fit an ISBN, and nothing is chosen for it.
    let isbn = review.split_once("name=\"clean-1-3\"").unwrap().1;
    let isbn = isbn.split_once("</select>").unwrap().0;
    assert!(isbn.contains("value=\"none\" selected") && !isbn.contains("date-dmy"));
    assert!(!review.contains("receita/gravar"));
    assert!(!review.contains("978.0.306") && !review.contains("Iracema"));

    // The step is declared, rehearsed and kept with the recipe; a choice
    // sent back as it was shown changes nothing.
    let cleaned = post("&clean-1-1=none&clean-1-2=trim&clean-1-3=identifier");
    assert_status(&cleaned, 200);
    assert!(cleaned.contains("<option value=\"identifier\" selected>"));
    assert!(cleaned.contains("<option value=\"trim\" selected>"));
    let before = t.get("import-recipe-column-refused-before");
    assert!(cleaned.contains(&format!("{before}: 1 ({first} 2)")));
    assert!(!cleaned.contains(&format!("{refused}: ")));
    assert!(cleaned.contains("receita/gravar"));
    assert!(cleaned.contains("&#34;clean&#34;: &#34;identifier&#34;"));

    // The brackets of a title, offered there and not on the ISBN.
    assert!(!isbn.contains("value=\"brackets\""));
    let label = t.get("import-recipe-step-brackets");
    let label = label.replace('<', "&#60;").replace('>', "&#62;");
    let marked = post("&clean-1-2=brackets");
    assert_status(&marked, 200);
    assert!(marked.contains(&format!("value=\"brackets\" selected>{label}")));

    // A step that does not fit, an unknown one or an unknown column.
    for bad in [
        "&clean-1-3=date-dmy",
        "&clean-1-3=upper",
        "&clean-1-9=trim",
        "&clean-2-1=trim",
        "&clean-1-3=trim&clean-1-3=none",
    ] {
        assert_status(&post(bad), 422);
    }
}

#[test]
fn a_patron_set_shows_the_diagnosis_without_headers() {
    use super::recipe_patrons::{recipe, stage_rows};
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (_server, address) = start(dir.path());
    let leo = sign_in(address, "leo");
    let rows = "matricula,cartao,nome,cpf,tipo\r\n001,C-100,Lima Ficticia,111/444/777,A\r\n";
    let url = stage_rows(address, &leo, rows);
    let page = request(address, "GET", &url, &format!("Cookie: {leo}\r\n"), "");
    let text = recipe(&page);
    let post = |extra: &str| {
        form(
            address,
            &format!("{url}/receita"),
            &leo,
            &format!(
                "csrf={}&revision=1&recipe={}{extra}",
                csrf(&page),
                elzevir_web_templates::url_encode(&text)
            ),
        )
    };
    let review = post("");
    assert_status(&review, 200);
    let t = elzevir_web_templates::I18n::english().unwrap();
    let table = review
        .split_once("id=\"recipe-diagnosis\"")
        .unwrap()
        .1
        .split_once("</section>")
        .unwrap()
        .0;
    assert!(table.contains(&t.get("import-recipe-column-refused")));
    assert!(table.contains("<td>cardnumber</td>"));
    for private in ["matricula", "cartao", "C-100", "Lima"] {
        assert!(!table.contains(private), "{private}");
    }
    let cleaned = post("&clean-1-2=identifier");
    assert_status(&cleaned, 200);
    assert!(cleaned.contains("&#34;clean&#34;: &#34;identifier&#34;"));
    // The CPF column trims; a date step does not fit it.
    assert_status(&post("&clean-1-4=date-dmy"), 422);
}
