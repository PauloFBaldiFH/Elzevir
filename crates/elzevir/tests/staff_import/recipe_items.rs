// SPDX-License-Identifier: GPL-3.0-or-later
//! The recipe page's Items part and the write step's choice on barcodes
//! (spec `import-recipe.md`, Writing items, point 7).
use super::*;
use elzevir_app::import::recipe::{Engine, Recipe};
use serde_json::{Value, json};
use sha2::Digest;

/// Fictional titles.
const TITLES: &str = "id,titulo\n1,Dom Casmurro\n2,Iracema\n";
/// Fictional copies; the last has no barcode.
const COPIES: &str = "tombo,obra,barcode,casa,acervo,politica,estante\n\
T1,2,B-201,Central,Central,Normal,E2\n\
T2,1,B-101,Central,Central,Normal,E1\n\
T3,2,,Central,Central,Normal,E2\n";

fn numbered(key: &str, values: &[&str]) -> Value {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| json!({"position": index + 1, key: value}))
        .collect()
}

/// Adds the branch and policy the copies name, stages both tables and
/// returns the batch with a version 2 recipe whose Items are on the second.
fn item_source(data: &Path) -> (String, String) {
    use elzevir_app::catalog::CatalogCommand;
    use elzevir_app::commands::WriteCommand;
    use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for command in [
        CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        },
        CatalogCommand::CreatePolicy {
            name: "Normal".to_owned(),
        },
    ] {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();

    let titles = data.join("obras.csv");
    let copies = data.join("exemplares.csv");
    std::fs::write(&titles, TITLES).unwrap();
    std::fs::write(&copies, COPIES).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "stage-set", "--data-dir"])
        .arg(data)
        .args(["--operator", "2", "--origin", "test-library"])
        .arg(&titles)
        .arg(&copies)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let id = text.split_whitespace().nth(1).unwrap().to_owned();
    let digest = |bytes: &str| format!("{:x}", sha2::Sha256::digest(bytes.as_bytes()));
    let recipe = json!({
        "recipe": "elzevir-import",
        "version": 2,
        "engine": Engine::current(),
        "source": {"members": [
            {
                "sha256": digest(TITLES),
                "reader": "columns-csv",
                "columns": numbered("header", &["id", "titulo"]),
                "primary_key": [1]
            },
            {
                "sha256": digest(COPIES),
                "reader": "columns-csv",
                "columns": numbered("header", &[
                    "tombo", "obra", "barcode", "casa", "acervo", "politica", "estante"
                ]),
                "primary_key": [1],
                "foreign_keys": [{"columns": [2], "member": 1, "key": [1]}]
            }
        ]},
        "mapping": {
            "subject": 1,
            "columns": numbered("target", &["ignore", "Work.title"]),
            "items": {"member": 2, "columns": numbered("target", &[
                "ignore",
                "ignore",
                "Item.catalog.barcode",
                "Item.catalog.home_branch",
                "Item.catalog.holding_branch",
                "Item.catalog.policy",
                "preserve"
            ])}
        }
    });
    (id, recipe.to_string())
}

/// Items written, and how many have no barcode.
fn items(data: &Path) -> (i64, i64) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT count(*), count(*) - count(barcode) FROM items",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

#[test]
fn staff_see_the_item_member_and_choose_on_barcodes_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    account(dir.path());
    let (id, recipe) = item_source(dir.path());
    let canonical = String::from_utf8(
        Recipe::parse(recipe.as_bytes())
            .unwrap()
            .canonical()
            .unwrap(),
    )
    .unwrap();
    let encoded = elzevir_web_templates::url_encode(&canonical);
    let t = elzevir_web_templates::I18n::english().unwrap();

    let (_server, address) = start(dir.path());
    let bia = sign_in(address, "bia");
    let url = format!("{IMPORT}/{id}");
    let page = request(address, "GET", &url, &format!("Cookie: {bia}\r\n"), "");
    let token = csrf(&page).to_owned();

    // The rehearsal shows the item member's columns with their destinations,
    // and the write form offers the choice on barcodes.
    let rehearse = |extra: &str| {
        form(
            address,
            &format!("{url}/receita"),
            &bia,
            &format!("csrf={token}&revision=1&recipe={encoded}{extra}"),
        )
    };
    let rehearsal = rehearse("");
    assert_status(&rehearsal, 200);
    assert!(
        rehearsal.contains(&t.get("import-recipe-offerable")),
        "{rehearsal}"
    );
    assert!(rehearsal.contains(&t.get("import-recipe-item-columns")));
    assert!(rehearsal.contains(
        "name=\"item-target-3\" list=\"recipe-item-targets\" value=\"Item.catalog.barcode\""
    ));
    assert!(rehearsal.contains("name=\"without_barcode\""));
    // A destination posted for an item column replaces the recipe's own.
    let changed = rehearse("&item-target-7=ignore");
    assert_status(&changed, 200);
    assert!(
        changed.contains("name=\"item-target-7\" list=\"recipe-item-targets\" value=\"ignore\"")
    );

    let route = format!("{url}/receita/gravar");
    let post = |extra: &str| {
        form(
            address,
            &route,
            &bia,
            &format!("csrf={token}&revision=1&recipe={encoded}{extra}"),
        )
    };
    assert_status(&post("&without_barcode=yes"), 422);

    // Without the choice, the copy with no barcode is refused and the page
    // cannot be confirmed; the Items part offers the review again.
    let strict = post("");
    assert_status(&strict, 200);
    assert!(
        strict.contains(&t.get("import-recipe-items-refused-rows")),
        "{strict}"
    );
    assert!(strict.contains(&t.get("import-recipe-item-refused-missing-barcode")));
    assert!(approval(&strict).is_none());
    assert!(strict.contains(&t.get("import-recipe-items-again")));

    // With it, the page lists the Items it creates, and the stamp covers it.
    let lenient = post("&without_barcode=on");
    assert_status(&lenient, 200);
    assert!(
        lenient.contains("B-101") && lenient.contains(&t.get("import-recipe-items-no-barcode"))
    );
    assert!(lenient.contains("<input type=\"hidden\" name=\"without_barcode\" value=\"on\">"));
    let stamp = approval(&lenient).unwrap().to_owned();
    assert_status(&post(&format!("&approval={stamp}")), 409);
    assert_eq!(items(dir.path()), (0, 0));

    let written = post(&format!("&without_barcode=on&approval={stamp}"));
    assert_status(&written, 200);
    assert!(
        written.contains(&t.get("import-recipe-items-created")),
        "{written}"
    );
    assert!(!written.contains(&t.get("import-recipe-items-again")));
    assert_eq!(items(dir.path()), (3, 1));
}
