// SPDX-License-Identifier: GPL-3.0-or-later
//! A catalog of one table whose authors and subjects are columns of the title,
//! from the proposal to the records, with every choice made on the screen
//! (spec `import-recipe.md`, "Writing links", point 11).
use super::*;

/// Fictional titles; each cell of `assuntos` holds several subjects.
const TITLES: &str = "mfn,titulo,autor,assuntos\n\
1,Dom Casmurro,Assis Machado de,ciume;casamento\n\
2,Iracema,Alencar José de,romance;indigenas\n";

/// The value of the recipe's text in a page, encoded for a form.
fn recipe_in(page: &str) -> String {
    let between = |before: &str, after: &str| {
        let (_, rest) = page.split_once(before)?;
        rest.split_once(after).map(|(text, _)| text)
    };
    let text = between("name=\"recipe\" rows=\"20\" required>", "</textarea>")
        .or_else(|| between("name=\"recipe\" value=\"", "\""))
        .unwrap();
    let text = text.replace("&#34;", "\"").replace("&#38;", "&");
    elzevir_web_templates::url_encode(&text)
}

/// Each title with the headings `table` links to its work.
fn linked(data: &Path, sql: &str) -> Vec<String> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut query = db.prepare(sql).unwrap();
    query
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn staff_link_the_authors_and_subjects_of_one_table_without_writing_a_recipe() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (id, _) = writable_rows(dir.path(), TITLES).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&page).to_owned();
    let t = elzevir_web_templates::I18n::english().unwrap();
    let post = |route: &str, extra: &str| {
        let fields = format!("csrf={token}&revision=1{extra}");
        form(address, &format!("{url}/receita{route}"), &bia, &fields)
    };

    // One table has nothing to be compared with and still gets a draft.
    let proposal = post("/propor", "");
    assert_status(&proposal, 200);
    let draft = post("", &format!("&recipe={}", recipe_in(&proposal)));
    assert_status(&draft, 200);
    assert!(draft.contains(&t.get("import-recipe-draft")));
    assert!(draft.contains("<option value=\"link.main.person\">"));
    assert!(draft.contains("<select id=\"recipe-key\" name=\"key\""));
    assert!(draft.contains("<option value=\"1\">mfn</option>"));
    for value in ["Casmurro", "Alencar", "romance"] {
        assert!(!draft.contains(value), "{value}");
    }

    let chosen = "&key=1&target-1=preserve&separator-1=&target-2=Work.title&separator-2=\
                  &target-3=link.main.person&separator-3=\
                  &target-4=link.subject.topic.uncontrolled&separator-4=%3B";
    let recipe = recipe_in(&draft);
    let ready = post("", &format!("&recipe={recipe}{chosen}"));
    assert_status(&ready, 200);

    // This library has no branch and no policy yet, and the page says where
    // they are created.
    let copies = chosen.replace("link.main.person", "Item.catalog.inventory_number");
    let bare = post("", &format!("&recipe={recipe}{copies}"));
    assert_status(&bare, 200);
    assert!(bare.contains(&t.get("import-recipe-copies-none")));
    assert!(bare.contains("<a href=\"/equipe/admin/cadastros\" target=\"_blank\""));

    assert!(ready.contains(&t.get("import-recipe-offerable")), "{ready}");
    assert!(ready.contains("value=\"link.main.person\" required>"));
    assert!(ready.contains("<option value=\"1\" selected>mfn</option>"));
    assert!(ready.contains("name=\"separator-4\" value=\";\""));
    let words = [
        "import-recipe-own-subject",
        "staff-subject-topic",
        "import-recipe-own-uncontrolled",
    ];
    assert!(ready.contains(&format!(
        "<span>{}</span>",
        words.map(|key| t.get(key)).join(" · ")
    )));

    // A separator is one character, and a second main author is no choice.
    let long = chosen.replace("separator-4=%3B", "separator-4=%3B%3B");
    assert_status(&post("", &format!("&recipe={recipe}{long}")), 422);
    let twice = chosen.replace("link.subject.topic.uncontrolled", "link.main.family");
    assert_status(&post("", &format!("&recipe={recipe}{twice}")), 422);

    let recipe = recipe_in(&ready);
    let review = post("/gravar", &format!("&recipe={recipe}"));
    let stamp = approval(&review).unwrap();
    let written = post("/gravar", &format!("&recipe={recipe}&approval={stamp}"));
    assert!(written.contains(&t.get("import-recipe-written")));
    assert_eq!(
        linked(
            dir.path(),
            "SELECT w.title || ': ' || a.heading FROM contributions c
             JOIN agents a ON a.id = c.agent_id JOIN works w ON w.id = c.work_id
             WHERE c.is_primary ORDER BY w.title, c.position",
        ),
        ["Dom Casmurro: Assis Machado de", "Iracema: Alencar José de"]
    );
    assert_eq!(
        linked(
            dir.path(),
            "SELECT w.title || ': ' || s.heading FROM work_subjects c
             JOIN subjects s ON s.id = c.subject_id JOIN works w ON w.id = c.work_id
             ORDER BY w.title, c.position",
        ),
        [
            "Dom Casmurro: ciume",
            "Dom Casmurro: casamento",
            "Iracema: romance",
            "Iracema: indigenas"
        ]
    );
}

/// One branch and one policy for the copies of a catalog whose only table has
/// no column for them (spec `import-recipe.md`, "Values for every copy and
/// rows left out", point 1).
#[test]
fn staff_choose_the_branch_and_the_policy_of_the_copies_of_one_table() {
    use elzevir_app::catalog::CatalogCommand;
    use elzevir_app::commands::WriteCommand;
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for command in [
        CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        },
        CatalogCommand::CreateBranch {
            name: "Norte".to_owned(),
        },
        CatalogCommand::CreatePolicy {
            name: "Normal".to_owned(),
        },
    ] {
        let written = store.submit(WriteCommand::Catalog(command)).unwrap();
        written.wait().unwrap();
    }
    store.shutdown().unwrap();
    let rows = "id,titulo,tombo\n1,Dom Casmurro,T1 - T3\n2,Iracema,T2\n3,Sem exemplar,\n";
    let (id, _) = writable_rows(dir.path(), rows).unwrap();
    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&page).to_owned();
    let t = elzevir_web_templates::I18n::english().unwrap();
    let post = |route: &str, extra: &str| {
        let fields = format!("csrf={token}&revision=1{extra}");
        form(address, &format!("{url}/receita{route}"), &bia, &fields)
    };
    let draft = post("", &format!("&recipe={}", recipe_in(&post("/propor", ""))));
    assert!(draft.contains("<option value=\"Item.catalog.inventory_number\">"));
    assert!(!draft.contains("id=\"recipe-branch\""), "no copy yet");

    // A column that describes the copy brings the two lists, undecided.
    let columns = "&key=1&target-1=preserve&target-2=Work.title\
                   &target-3=Item.catalog.inventory_number";
    let open = post("", &format!("&recipe={}{columns}", recipe_in(&draft)));
    assert_status(&open, 200);
    assert!(open.contains(&t.get("import-recipe-copies-lack")));
    assert!(open.contains("<select id=\"recipe-branch\" name=\"branch\""));
    assert!(open.contains("<option value=\"Norte\">Norte</option>"));
    assert!(open.contains("<option value=\"Normal\">Normal</option>"));

    let chosen = "&branch=Norte&policy=Normal&separator-3=-";
    let ready = post(
        "",
        &format!("&recipe={}{columns}{chosen}", recipe_in(&open)),
    );
    assert_status(&ready, 200);
    assert!(ready.contains("<option value=\"Norte\" selected>Norte</option>"));
    assert!(ready.contains("<option value=\"Normal\" selected>Normal</option>"));
    assert!(!ready.contains(&t.get("import-recipe-copies-lack")));
    let found = t.get("import-recipe-copies-found");
    assert!(ready.contains(&format!("<dt>{found}</dt><dd>3</dd>")));

    let write = format!("&recipe={}&without_barcode=on", recipe_in(&ready));
    let review = post("/gravar", &write);
    let stamp = approval(&review).unwrap();
    let written = post("/gravar", &format!("{write}&approval={stamp}"));
    assert!(written.contains(&t.get("import-recipe-written")));
    assert_eq!(
        linked(
            dir.path(),
            "SELECT w.title || ': ' || i.inventory_number || ', ' || h.name || ', ' || o.name
                 || ', ' || p.name
             FROM items i JOIN instances n ON n.id = i.instance_id
             JOIN works w ON w.id = n.work_id JOIN branches h ON h.id = i.home_branch
             JOIN branches o ON o.id = i.holding_branch
             JOIN circulation_policies p ON p.id = i.policy_id ORDER BY i.id",
        ),
        [
            "Dom Casmurro: T1, Norte, Norte, Normal",
            "Dom Casmurro: T3, Norte, Norte, Normal",
            "Iracema: T2, Norte, Norte, Normal"
        ]
    );
}
