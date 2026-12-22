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

struct Session<'a> {
    address: SocketAddr,
    chief: &'a str,
    token: &'a str,
}

impl Session<'_> {
    fn post(&self, instance: i64, path: &str, body: &Value) -> Value {
        let Self {
            address,
            chief,
            token,
        } = self;
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada{path}");
        let response = request(*address, "POST", &path, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(body).unwrap()
    }

    fn preview(&self, instance: i64, name: &str, rows: &Value) -> Value {
        let body = json!({"name":name,"choice":"","volume":"","rows":rows});
        self.post(instance, "", &body)
    }

    /// The refusal to apply `number`, whose preview said `seen` other books had it.
    fn apply(&self, instance: i64, preview: &Value, number: &str, seen: &Value) -> Option<String> {
        let body = json!({"pin": preview["pin"], "names": preview["names"], "numbers": [
            {"number":number,"name":"Table","home":"1","collection":"","seen":seen}]});
        let answer = self.post(instance, "/vigente", &body);
        let current = answer.get("current").unwrap().as_bool().unwrap();
        (!current).then(|| answer.get("message").unwrap().as_str().unwrap().to_owned())
    }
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
    let session = Session {
        address,
        chief: &chief,
        token: &token,
    };
    let preview = |name: &str, rows: Value| session.preview(instance, name, &rows);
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
        assert_eq!(answer.pointer("/sources/0/place"), None, "{answer}");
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

/// Six books of one class, their authors, titles and years, and the saved call number.
const SHARED: [(&str, &str, &str, &str); 6] = [
    ("Silva, Ana", "Barco verde", "1990", "869.3 S586b"),
    ("Silva, Ana", "Bola", "1991", "869.3 S586bo"),
    ("Silva, Rui", "Bala", "1992", "869.3 S5865b"),
    ("Silva, Eva", "Bico", "1993", ""),
    ("Silva, Ana", "Barco azul", "1994", ""),
    ("Silva, Rui", "Bule", "1995", ""),
];

/// The library of `SHARED`, with an author table of one row.
fn authors(data: &Path) -> rusqlite::Connection {
    library(data);
    std::fs::write(
        data.join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(data.join("authors.txt"), "Sil 586\n").unwrap();
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (author, title, year, _) in SHARED {
        file.extend(marc(&[
            ("001", title),
            ("082", "04\x1fa869.3"),
            ("100", &format!("1 \x1fa{author}")),
            ("245", &format!("10\x1fa{title}")),
            ("260", &format!("  \x1fc{year}")),
        ]));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');",
    )
    .unwrap();
    for (_, title, _, number) in SHARED {
        db.execute(
            "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, call_number)
             SELECT id, 1, 1, 1, ?2 FROM instances WHERE title = ?1 AND ?2 <> ''",
            [title, number],
        )
        .unwrap();
    }
    db
}

#[test]
fn a_shared_number_comes_with_free_ones_and_their_reasons() {
    let data = tempfile::tempdir().unwrap();
    let db = authors(data.path());
    let instance = |title: &str| -> i64 {
        db.query_row(
            "SELECT id FROM instances WHERE title = ?1",
            [title],
            |row| row.get(0),
        )
        .unwrap()
    };
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Table"),
        ("action", "create"),
        ("scheme", "primary"),
        ("method", "table"),
        ("mark", "one"),
        ("shelf", "library"),
        ("edition", "never"),
        ("copy", "never"),
        ("layout", "{class};{notation}"),
        ("separator", " "),
    ];
    let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
    assert_status(&saved, 303);
    let session = Session {
        address,
        chief: &chief,
        token: &token,
    };
    let rows = json!([{"copy":"","inventory":"","home":"1"}]);
    let options = |title: &str| {
        let answer = session.preview(instance(title), "Table", &rows);
        assert_eq!(answer["values"], json!(["869.3 S586b"]), "{answer}");
        let options = answer.pointer("/sources/0/alternatives/options").cloned();
        options.map(|options| {
            let line = |option: &Value| {
                let here = option.pointer("/place/lines/1/number").unwrap();
                assert_eq!(here, &option["number"]);
                format!(
                    "{}: {}",
                    option["number"].as_str().unwrap(),
                    option["why"].as_str().unwrap()
                )
            };
            options.as_array().unwrap().iter().map(line).collect()
        })
    };
    // Another author: 5 is taken by a third one, so the next digit is offered.
    let another: Option<Vec<String>> = options("Bico");
    assert_eq!(
        another.unwrap(),
        [
            "869.3 S5863b: One more digit in the author number",
            "869.3 S586bi: More letters of the title"
        ]
    );
    // The same author keeps the number.
    assert_eq!(
        options("Barco azul").unwrap(),
        ["869.3 S586ba: More letters of the title"]
    );
    // An author told apart before keeps the number, with more of the title when another of
    // the author's books has it whole.
    assert_eq!(
        options("Bule").unwrap(),
        [
            "869.3 S5865bu: The number this author already has on the shelf",
            "869.3 S586bu: More letters of the title"
        ]
    );
    // The book that has the number shares it with nobody else.
    assert_eq!(options("Barco verde"), None);
    // Applying asks again: a book that got the number after the preview refuses it.
    let bico = instance("Bico");
    let pinned = session.preview(bico, "Table", &rows);
    let apply = |number: &str, seen: Value| session.apply(bico, &pinned, number, &seen);
    assert_eq!(apply("869.3 S586b", json!(1)), None);
    assert_eq!(apply("869.3 S5863b", json!(0)), None);
    assert_eq!(apply("869.3 S586b", Value::Null), None);
    let refused = apply("869.3 S586b", json!(0)).unwrap();
    assert!(
        refused.starts_with("Another book got the number 869.3 S586b after this preview."),
        "{refused}"
    );
    // Another edition of the same Work takes the year.
    db.execute(
        "UPDATE instances SET work_id = (SELECT work_id FROM instances WHERE title = 'Bico')
         WHERE title = 'Barco verde'",
        [],
    )
    .unwrap();
    assert_eq!(
        options("Bico").unwrap(),
        ["869.3 S586b 1993: With the year of publication"]
    );
}
