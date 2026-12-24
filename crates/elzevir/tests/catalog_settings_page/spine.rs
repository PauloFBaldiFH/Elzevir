// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-15 part 3 through the running server: the label in the preview of the item grid, for a
//! saved Item, a new one and several, and one applied number read the same in the grid, in
//! the public catalog and on the printed label.
use super::volumes::set;
use super::*;
use serde_json::{Value, json};

struct Desk {
    address: SocketAddr,
    chief: String,
    headers: String,
    grid: String,
}

impl Desk {
    /// The desk with two profiles: `Set`, with the volume, and `Inventory`.
    fn open(address: SocketAddr, instance: i64) -> Self {
        let chief = sign_in(address, "chief");
        let token = csrf(&request(address, "GET", PAGE, &chief, ""));
        for (version, name, layout) in [
            ("1", "Set", "{class};v. {volume}"),
            ("2", "Inventory", "{class};{inventory}"),
        ] {
            let fields = [
                ("csrf", token.as_str()),
                ("row_version", version),
                ("name", name),
                ("action", "create"),
                ("scheme", "primary"),
                ("method", "none"),
                ("mark", "none"),
                ("shelf", "off"),
                ("edition", "never"),
                ("copy", "never"),
                ("layout", layout),
                ("separator", " "),
            ];
            let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
            assert_status(&saved, 303);
        }
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let grid = format!("/equipe/acervo/instancia/{instance}/exemplares");
        Self {
            address,
            chief,
            headers,
            grid,
        }
    }

    /// The preview of `rows`, each a saved Item or a new one with its inventory number.
    fn preview(&self, name: &str, volume: &str, rows: &[(Option<i64>, &str)]) -> Value {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(item, inventory)| {
                json!({"copy": "", "inventory": inventory, "home": "1", "item": item})
            })
            .collect();
        let body = json!({"name": name, "choice": "", "volume": volume, "rows": rows});
        let path = format!("{}/chamada", self.grid);
        let response = request(
            self.address,
            "POST",
            &path,
            &self.headers,
            &body.to_string(),
        );
        assert_status(&response, 200);
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    }
}

#[test]
fn the_grid_preview_draws_the_label_of_one_item_and_names_the_rows_that_do_not_fit() {
    let data = tempfile::tempdir().unwrap();
    let (instance, items) = set(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address, instance);
    let long = "SUPERCALIFRAGILISTICEXPIALIDOCIOUS";

    // A saved Item and a new one, before either has a number.
    for (item, volume, lines) in [
        (Some(items[0]), "", "340 | v. | 2"),
        (None, "3", "340 | v. | 3"),
    ] {
        let answer = desk.preview("Set", volume, &[(item, "")]);
        let label = &answer["sources"][0]["label"];
        assert_eq!(label["alt"], format!("Lines of the label: {lines}"));
        assert!(
            label["svg"].as_str().unwrap().starts_with("<svg"),
            "{label}"
        );
        assert_eq!(label["note"], Value::Null);
    }
    let answer = desk.preview("Inventory", "", &[(None, long)]);
    let note = answer["sources"][0]["label"]["note"].as_str().unwrap();
    assert!(note.contains("does not fit"), "{note}");

    // Several rows have no drawing, and only the one that does not fit is named.
    let rows = [
        (Some(items[0]), "T-1"),
        (Some(items[1]), long),
        (None, "T-3"),
    ];
    let answer = desk.preview("Inventory", "", &rows);
    let sources = answer["sources"].as_array().unwrap();
    let fits: Vec<_> = sources
        .iter()
        .map(|source| source["fit"].as_str())
        .collect();
    let told = Some("This number does not fit the spine label.");
    assert_eq!(fits, [None, told, None]);
    assert!(sources.iter().all(|source| source["label"].is_null()));
}

#[test]
fn an_applied_number_reads_the_same_in_the_grid_the_public_catalog_and_the_label() {
    let data = tempfile::tempdir().unwrap();
    let (instance, items) = set(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::open(address, instance);
    let answer = desk.preview("Set", "", &[(Some(items[1]), "")]);
    let number = answer["values"][0].as_str().unwrap();
    assert_eq!(number, "340 v. 3 (indices)");

    // The grid saves every Item of the Instance; only this one gets the number.
    let version: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT row_version FROM instances WHERE id = ?1",
            [instance],
            |row| row.get(0),
        )
        .unwrap();
    let rows: Vec<Value> = items[..3]
        .iter()
        .map(|id| {
            let call = if *id == items[1] { number } else { "" };
            json!({"id": id, "home_branch": "1", "policy": "1", "call_number": call})
        })
        .collect();
    let body = json!({"version": version, "rows": rows}).to_string();
    let saved = request(address, "POST", &desk.grid, &desk.headers, &body);
    assert!(saved.starts_with("HTTP/1.0 2"), "{saved}");

    let grid = request(address, "GET", &desk.grid, &desk.chief, "");
    assert_eq!(grid.matches(number).count(), 1, "{grid}");
    let public = request(address, "GET", &format!("/record/{instance}"), "", "");
    assert_status(&public, 200);
    assert!(public.contains(number), "{public}");
    let label = format!("/equipe/etiquetas/impressao?item={}", items[1]);
    let label = request(address, "GET", &label, &desk.chief, "");
    assert_status(&label, 200);
    assert!(label.contains("Every label prints as the design asks."));
    let csv = format!("/equipe/etiquetas/impressao/csv?item={}", items[1]);
    let csv = request(address, "GET", &csv, &desk.chief, "");
    assert_status(&csv, 200);
    assert!(csv.contains(number), "{csv}");
}
