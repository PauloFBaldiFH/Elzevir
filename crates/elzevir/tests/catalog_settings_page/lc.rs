// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-07 through the running server: the Cutter of the Library of Congress in a library
//! without an author table, and the one that fits between the authors on the shelf. Nothing
//! is written.
use super::preferred_title::marc;
use super::*;
use serde_json::{Value, json};

/// Title, class, book number and author of each imported record.
const BOOKS: [(&str, &str, &str, &str); 6] = [
    ("Compiladores", "QA76.73", ".X99", "Cobblestone, Ana"),
    ("Linguagens", "QA76.73", ".C66 1998", "Cobblestone, Ana"),
    ("Receitas", "TX749.5.B43", "", "Clark, Rui"),
    ("100 receitas", "TX749", "", ""),
    ("Inteiro", "QA76.73.J38 C66", "", "Campbell, Eva"),
    ("Mundo", "D21", "", "Толстой, Лев"),
];

#[test]
fn a_library_without_an_author_table_gets_the_cutter_of_the_library_of_congress() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let path = data.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (title, class, book, author) in BOOKS {
        let mut class = format!(" 4\x1fa{class}");
        if !book.is_empty() {
            class = format!("{class}\x1fb{book}");
        }
        let heading = format!("1 \x1fa{author}");
        let title = format!("10\x1fa{title}");
        let mut fields = vec![("001", title.as_str()), ("050", class.as_str())];
        if !author.is_empty() {
            fields.push(("100", &heading));
        }
        fields.push(("245", &title));
        fields.push(("264", " 1\x1fc2020"));
        file.extend(marc(&fields));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let instance = |title: &str| -> i64 {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.query_row("SELECT id FROM instances WHERE title = ?1", [title], |r| {
            r.get(0)
        })
        .unwrap()
    };
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Congress"),
        ("action", "create"),
        ("scheme", "lcc"),
        ("method", "lc"),
        ("mark", "none"),
        ("shelf", "library"),
        ("edition", "never"),
        ("copy", "never"),
        ("layout", "{class};{notation};{year}"),
        ("separator", " "),
    ];
    let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
    assert_status(&saved, 303);
    let page = request(address, "GET", PAGE, &chief, "");
    assert!(page.contains("value=\"lc\" selected>"), "{page}");

    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let preview = |title: &str| {
        let body = json!({"name":"Congress","choice":"","volume":"",
            "rows":[{"copy":"","inventory":"","home":"1","item":null}]});
        let path = format!(
            "/equipe/acervo/instancia/{}/exemplares/chamada",
            instance(title)
        );
        request(address, "POST", &path, &headers, &body.to_string())
    };
    for (title, number, why) in [
        // The imported book number, unless it starts with another letter.
        ("Linguagens", "QA76.73 .C66 2020", "came with the record"),
        ("Compiladores", "QA76.73 .C63 2020", "so it was not used"),
        (
            "Receitas",
            "TX749.5.B43 C58 2020",
            "leaves out one of the first letters",
        ),
        ("100 receitas", "TX749 .A15 2020", "starts with a numeral"),
    ] {
        let response = preview(title);
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        let answer: Value = serde_json::from_str(body).unwrap();
        assert_eq!(answer["values"], json!([number]), "{answer}");
        let said = answer.pointer("/sources/0/why").unwrap().to_string();
        assert!(said.contains(why), "{said}");
        let offered = answer.pointer("/sources/0/alternatives").unwrap();
        if title == "Compiladores" {
            assert_eq!(offered["options"][0]["number"], "QA76.73 .X99 2020");
            let heading = offered["heading"].as_str().unwrap();
            assert!(heading.contains("another book number"), "{heading}");
        } else {
            assert_eq!(*offered, Value::Null, "{answer}");
        }
    }
    let whole = preview("Inteiro");
    assert!(whole.contains("already has two Cutters"), "{whole}");
    let other = preview("Mundo");
    assert!(!other.contains("\"values\""), "{other}");

    let db = rusqlite::Connection::open(&path).unwrap();
    let items: i64 = db
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(items, 0);
}

/// Three saved books of one class and the one to number, whose author comes second.
const SHELF: [(&str, &str, &str); 4] = [
    ("Primeiro", "Cobb, Rui", "QA76.73 .C63 2001"),
    ("Novo", "Cobblestone, Ana", ""),
    ("Terceiro", "Costa, Eva", "QA76.73 .C66 2003"),
    ("Outra classe", "Coa, Ana", "QA76.76 .C9 2004"),
];

#[test]
fn a_cutter_out_of_order_gets_one_that_fits_between_the_authors() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let path = data.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (title, author, _) in SHELF {
        file.extend(marc(&[
            ("001", title),
            ("050", " 4\x1faQA76.73"),
            ("100", &format!("1 \x1fa{author}")),
            ("245", &format!("10\x1fa{title}")),
            ("264", " 1\x1fc2020"),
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
    for (title, _, number) in SHELF {
        if !number.is_empty() {
            db.execute(
                "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, call_number)
                 SELECT id, 1, 1, 1, ?2 FROM instances WHERE title = ?1",
                [title, number],
            )
            .unwrap();
        }
    }
    let new: i64 = db
        .query_row("SELECT id FROM instances WHERE title = 'Novo'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Congress"),
        ("action", "create"),
        ("scheme", "lcc"),
        ("method", "lc"),
        ("mark", "none"),
        ("shelf", "library"),
        ("edition", "never"),
        ("copy", "never"),
        ("layout", "{class};{notation};{year}"),
        ("separator", " "),
    ];
    let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
    assert_status(&saved, 303);
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let preview = || -> Value {
        let body = json!({"name":"Congress","choice":"","volume":"",
            "rows":[{"copy":"","inventory":"","home":"1","item":null}]});
        let route = format!("/equipe/acervo/instancia/{new}/exemplares/chamada");
        let response = request(address, "POST", &route, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        serde_json::from_str(body).unwrap()
    };

    // The table gives C63, which another author has with another year.
    let answer = preview();
    assert_eq!(answer["values"], json!(["QA76.73 .C63 2020"]), "{answer}");
    let offered = &answer["sources"][0]["alternatives"];
    let heading = offered["heading"].as_str().unwrap();
    assert!(heading.contains("out of alphabetical order"), "{answer}");
    let options = offered["options"].as_array().unwrap();
    assert_eq!(options.len(), 1, "{answer}");
    assert_eq!(options[0]["number"], "QA76.73 .C64 2020");

    // Authors that are not in order themselves: a person decides.
    db.execute(
        "UPDATE items SET call_number = 'QA76.73 .C7 2001' WHERE call_number LIKE '%C63%'",
        [],
    )
    .unwrap();
    let answer = preview();
    assert_eq!(
        answer["sources"][0]["alternatives"],
        Value::Null,
        "{answer}"
    );
    let note = answer["sources"][0]["place"]["note"].as_str().unwrap();
    assert!(note.contains("not in alphabetical order"), "{answer}");
}
