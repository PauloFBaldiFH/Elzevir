// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-10 parts 2 and 3 through the running server: the volume and the date saved with each
//! Item, a typed volume in its place, and one volume for each row of a set. Nothing is
//! written.
use super::preferred_title::marc;
use super::*;
use serde_json::{Value, json};

/// The Instance of a set and its Items: numbered `2` and dated 1998, `v. 3 (indices)` and
/// not numbered.
/// The last Item is of another book and has a volume too.
pub(super) fn set(data: &Path) -> (i64, [i64; 4]) {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for title in ["Tratado", "Outro"] {
        file.extend(marc(&[
            ("001", title),
            ("082", "04\x1fa340"),
            ("245", &format!("10\x1fa{title}")),
        ]));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');",
    )
    .unwrap();
    let instance = |title: &str| -> i64 {
        db.query_row("SELECT id FROM instances WHERE title = ?1", [title], |r| {
            r.get(0)
        })
        .unwrap()
    };
    let item = |title: &str, enumeration: Option<&str>, statement: Option<&str>| {
        db.execute(
            "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id)
             VALUES (?1, 1, 1, 1)",
            [instance(title)],
        )
        .unwrap();
        let id = db.last_insert_rowid();
        if enumeration.or(statement).is_some() {
            db.execute(
                "INSERT INTO item_issues (item_id, enumeration, statement) VALUES (?1, ?2, ?3)",
                rusqlite::params![id, enumeration, statement],
            )
            .unwrap();
        }
        id
    };
    let items = [
        item("Tratado", Some("2"), Some("v. 2")),
        item("Tratado", Some(" "), Some("v. 3 (indices)")),
        item("Tratado", None, None),
        item("Outro", Some("9"), None),
    ];
    db.execute(
        "UPDATE item_issues SET chronology = '1998' WHERE item_id = ?1",
        [items[0]],
    )
    .unwrap();
    (instance("Tratado"), items)
}

#[test]
fn each_row_takes_its_own_volume() {
    let data = tempfile::tempdir().unwrap();
    let (instance, items) = set(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    for (version, name, layout) in [
        ("1", "Set", "{class};v. {volume}"),
        ("2", "Plain", "{class}"),
        ("3", "Dated", "{class};v. {volume};({chronology})"),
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
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let preview = |name: &str, volume: &str, each: bool| -> Value {
        let row = |item: Option<i64>| json!({"copy":"","inventory":"","home":"1","item":item});
        let mut rows: Vec<Value> = items.iter().map(|&item| row(Some(item))).collect();
        rows.push(row(None));
        let body = json!({"name":name,"choice":"","volume":volume,"volume_each":each,"rows":rows});
        let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada");
        let response = request(address, "POST", &path, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(body).unwrap()
    };

    // The volume saved with each Item; none for an Item without one, of another book or new.
    let answer = preview("Set", "", false);
    let expected = json!(["340 v. 2", "340 v. 3 (indices)", "340", "340", "340"]);
    assert_eq!(answer["values"], expected, "{answer}");
    let why = |answer: &Value, row: usize| answer["sources"][row]["why"].clone();
    let said = why(&answer, 0).to_string();
    assert!(said.contains("the one saved with the item"), "{said}");
    assert_eq!(why(&answer, 2), Value::Null);

    // The date saved with an Item, where the layout has a place for it, also after a typed
    // volume; an Item without one leaves no brackets behind.
    assert!(!said.contains("date of the issue"), "{said}");
    let answer = preview("Dated", "", false);
    let expected = json!(["340 v. 2 (1998)", "340 v. 3 (indices)", "340", "340", "340"]);
    assert_eq!(answer["values"], expected, "{answer}");
    let said = why(&answer, 0).to_string();
    assert!(
        said.contains("The date of the issue is the one saved"),
        "{said}"
    );
    assert!(!why(&answer, 1).to_string().contains("date of the issue"));
    let answer = preview("Dated", "4", false);
    assert_eq!(answer["values"][0], json!("340 v. 4 (1998)"), "{answer}");

    // A typed one takes its place in every row, with or without the word before it.
    for typed in ["1-3", " v. 1-3 "] {
        let answer = preview("Set", typed, false);
        assert_eq!(answer["values"], json!(vec!["340 v. 1-3"; 5]), "{answer}");
        assert_eq!(why(&answer, 0), Value::Null);
    }

    // A set counts from the first one, and says what to type when there is no number.
    let answer = preview("Set", "III", true);
    let expected = json!([
        "340 v. III",
        "340 v. IV",
        "340 v. V",
        "340 v. VI",
        "340 v. VII"
    ]);
    assert_eq!(answer["values"], expected, "{answer}");
    for typed in ["", "1-3"] {
        let answer = preview("Set", typed, true);
        let message = answer["message"].as_str().unwrap();
        assert!(
            message.contains("type the first one as a number"),
            "{message}"
        );
        assert_eq!(answer.get("values"), None);
    }

    // A layout without a place for the volume says that the typed one was left out.
    let answer = preview("Plain", "1", false);
    assert_eq!(answer["values"], json!(vec!["340"; 5]), "{answer}");
    let said = why(&answer, 0).to_string();
    assert!(said.contains("has no place for it"), "{said}");
    assert_eq!(why(&preview("Plain", "", false), 0), Value::Null);

    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let written: i64 = db
        .query_row(
            "SELECT count(*) FROM items WHERE call_number IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(written, 0);
}
