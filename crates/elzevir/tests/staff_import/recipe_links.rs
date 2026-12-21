// SPDX-License-Identifier: GPL-3.0-or-later
//! The recipe page's Links part and the write step's link counts and
//! refusals (spec `import-recipe.md`, Writing links, point 9).
use super::*;
use elzevir_app::import::recipe::{Engine, Recipe};
use serde_json::json;
use sha2::Digest;

/// Fictional titles with their contributors and roles on the same row.
const PAIRED: &str = "id,titulo,autores,funcoes\n\
1,Dom Casmurro,Assis Machado de|Lima Rui,aut|ilustrador\n\
2,Iracema,Alencar José de,aut\n";
/// The same, with a second title whose roles outnumber its contributors.
const UNPAIRED: &str = "id,titulo,autores,funcoes\n\
1,Dom Casmurro,Assis Machado de|Lima Rui,aut|ilustrador\n\
2,Iracema,Alencar José de,aut|edt\n";

/// Stages `titles` and returns the batch with its version 3 recipe, whose
/// contributions are read from the main table, and that recipe in
/// canonical form, encoded for a form.
fn link_source(data: &Path, titles: &str) -> (String, String) {
    let file = data.join(format!("obras-{}.csv", titles.len()));
    std::fs::write(&file, titles).unwrap();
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
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": Engine::current(),
        "source": {"members": [{
            "sha256": format!("{:x}", sha2::Sha256::digest(titles.as_bytes())),
            "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"},
                {"position": 2, "header": "titulo"},
                {"position": 3, "header": "autores", "separator": "|"},
                {"position": 4, "header": "funcoes", "separator": "|"}
            ],
            "primary_key": [1]
        }]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "ignore"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "link"},
                {"position": 4, "target": "link"}
            ],
            "links": [{
                "role": "contribution", "member": 1, "heading": 3, "kind": "person",
                "relator": {"member": 1, "column": 4}, "primary": true
            }]
        }
    });
    let canonical = Recipe::parse(recipe.to_string().as_bytes())
        .unwrap()
        .canonical()
        .unwrap();
    let canonical = String::from_utf8(canonical).unwrap();
    (id, elzevir_web_templates::url_encode(&canonical))
}

/// Headings of the contributions written, title by title.
fn contributions(data: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut query = db
        .prepare(
            "SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
             ORDER BY c.work_id, c.position",
        )
        .unwrap();
    query
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn staff_see_each_link_mapping_and_the_links_a_page_writes() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (paired, paired_recipe) = link_source(dir.path(), PAIRED);
    let (unpaired, unpaired_recipe) = link_source(dir.path(), UNPAIRED);
    let t = elzevir_web_templates::I18n::english().unwrap();

    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let page = request(
        address,
        "GET",
        &format!("{IMPORT}/{paired}"),
        &format!("Cookie: {bia}\r\n"),
        "",
    );
    let token = csrf(&page).to_owned();
    let post = |id: &str, step: &str, recipe: &str, extra: &str| {
        form(
            address,
            &format!("{IMPORT}/{id}/{step}"),
            &bia,
            &format!("csrf={token}&revision=1&recipe={recipe}{extra}"),
        )
    };

    // The rehearsal lists the mapping with its role, shape and columns, and
    // the main table's link columns keep the decision `link`.
    let rehearsal = post(&paired, "receita", &paired_recipe, "");
    assert_status(&rehearsal, 200);
    assert!(
        rehearsal.contains(&t.get("import-recipe-offerable")),
        "{rehearsal}"
    );
    assert!(rehearsal.contains(&t.get("import-recipe-links")));
    assert!(rehearsal.contains(&t.get("import-recipe-link-contribution")));
    assert!(rehearsal.contains(&t.get("import-recipe-link-on-subject")));
    assert!(rehearsal.contains(&format!(
        "{}: 1.3 (autores)",
        t.get("import-recipe-link-heading")
    )));
    assert!(rehearsal.contains(&format!(
        "{}: 1.4 (funcoes)",
        t.get("import-recipe-link-relator")
    )));
    assert!(rehearsal.contains("<option value=\"link\">"));
    assert!(rehearsal.contains("name=\"target-3\" list=\"recipe-targets\" value=\"link\""));

    // The write step counts the links of the page and writes them.
    let review = post(&paired, "receita/gravar", &paired_recipe, "");
    assert_status(&review, 200);
    assert!(
        review.contains(&format!(
            "<tr><th scope=\"row\">1</th><td>{}</td><td>3</td><td>0</td></tr>",
            t.get("import-recipe-link-contribution")
        )),
        "{review}"
    );
    let stamp = approval(&review).unwrap().to_owned();
    let written = post(
        &paired,
        "receita/gravar",
        &paired_recipe,
        &format!("&approval={stamp}"),
    );
    assert_status(&written, 200);
    assert_eq!(
        contributions(dir.path()),
        ["Assis Machado de", "Lima Rui", "Alencar José de"]
    );

    // A link row whose roles cannot be paired is named with its reason, and
    // the recipe is not offered for writing.
    let refused = post(&unpaired, "receita", &unpaired_recipe, "");
    assert_status(&refused, 200);
    assert!(!refused.contains(&t.get("import-recipe-offerable")));
    assert!(
        refused.contains(&format!(
            "<dt>{}</dt><dd>1.3: {}</dd>",
            t.get("import-recipe-link-first-refused"),
            t.get("import-recipe-link-refused-unpaired")
        )),
        "{refused}"
    );
}
