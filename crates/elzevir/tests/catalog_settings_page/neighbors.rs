// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-12 through the running server: the preview of one call number shows the saved
//! Items on each side of it, in the area of the profile, and writes nothing.
use super::preferred_title::marc;
use super::*;
use serde_json::{Value, json};

/// Five Dewey books, one Item each: (title, class, call number, branch, withdrawn).
const BOOKS: [(&str, &str, &str, i64, i64); 5] = [
    ("Alfa", "100", "100 ALF", 1, 0),
    ("Beta", "869.3", "869.3 BET", 1, 0),
    ("Gama", "900", "900 GAM", 2, 0),
    ("Delta", "869.9", "869.9 DEL", 1, 1),
    ("Zeta", "990", "Caixa 9", 1, 0),
];

/// The Instance and Item of `Beta`.
fn shelf(data: &Path) -> [i64; 2] {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (title, class, ..) in BOOKS {
        file.extend(marc(&[
            ("001", title),
            ("082", &format!("04\x1fa{class}")),
            ("245", &format!("10\x1fa{title}")),
        ]));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro'), (2, 'Norte');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');",
    )
    .unwrap();
    for (title, _, number, branch, withdrawn) in BOOKS {
        db.execute(
            "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id,
                 call_number, withdrawn)
             SELECT id, ?2, ?2, 1, ?3, ?4 FROM instances WHERE title = ?1",
            rusqlite::params![title, branch, number, withdrawn],
        )
        .unwrap();
    }
    db.query_row(
        "SELECT i.instance_id, i.id FROM items i JOIN instances n ON n.id = i.instance_id
         WHERE n.title = 'Beta'",
        [],
        |row| Ok([row.get(0)?, row.get(1)?]),
    )
    .unwrap()
}

#[test]
fn a_preview_shows_the_books_on_each_side_without_writing() {
    let data = tempfile::tempdir().unwrap();
    let [instance, item] = shelf(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    for (version, name, area) in [
        ("1", "Here", "branch"),
        ("2", "All", "library"),
        ("3", "None", "off"),
    ] {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("name", name),
            ("action", "create"),
            ("scheme", "primary"),
            ("method", "letters"),
            ("mark", "none"),
            ("shelf", area),
            ("edition", "never"),
            ("copy", "never"),
            ("layout", "{class};{notation}"),
            ("separator", " "),
        ];
        let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
        assert_status(&saved, 303);
    }
    let preview = |name: &str, rows: Value| {
        let body = json!({"name":name,"choice":"","volume":"","rows":rows});
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada");
        let response = request(address, "POST", &path, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        serde_json::from_str::<Value>(body).unwrap()
    };
    let row = |item: Option<i64>| json!({"copy":"","inventory":"","home":"1","item":item});
    let lines = |answer: &Value| {
        let place = answer.pointer("/sources/0/place").unwrap();
        let lines = place["lines"].as_array().unwrap().iter();
        lines
            .map(|line| {
                let text = |key: &str| line[key].as_str().unwrap().to_owned();
                format!("{} {}", text("number"), text("text"))
            })
            .collect::<Vec<_>>()
    };

    // The saved Item is not its own neighbor. The withdrawn one and the other branch are
    // out, and the number that is no Dewey number is counted.
    let answer = preview("Here", json!([row(Some(item))]));
    assert_eq!(answer["values"], json!(["869.3 BET"]), "{answer}");
    assert_eq!(
        lines(&answer),
        [
            "100 ALF Alfa",
            "869.3 BET This number",
            " Nothing after: it would be the last one"
        ]
    );
    let note = answer.pointer("/sources/0/place/note").unwrap().as_str();
    assert!(note.unwrap().starts_with("1 saved Item is not"), "{answer}");

    // A new copy stands right after the one that has its number; the whole library adds
    // the other branch.
    let answer = preview("All", json!([row(None)]));
    assert_eq!(
        lines(&answer),
        ["869.3 BET Beta", "869.3 BET This number", "900 GAM Gama"]
    );

    // Nothing is said for a batch, or when the profile compares nothing.
    let batch = preview("All", json!([row(None), row(None)]));
    let off = preview("None", json!([row(None)]));
    for answer in [&batch, &off] {
        assert_eq!(
            answer.pointer("/sources/0/place"),
            Some(&Value::Null),
            "{answer}"
        );
    }

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let saved: Vec<String> = db
        .prepare("SELECT call_number FROM items ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(saved, BOOKS.map(|(_, _, number, ..)| number));
}
