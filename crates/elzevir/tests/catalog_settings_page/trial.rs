// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-14 through the running server: the number an unsaved profile gives a book of the
//! library, found by its barcode, and why a part does not show. Nothing is written.
use super::preferred_title::marc;
use super::*;

/// Three books with barcodes `B1`, `B2` and `B3`: one with a volume and a number on its
/// spine, one with two classification numbers, and one with none.
pub(super) fn books(data: &Path) {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (title, classes) in [
        ("Tratado", vec!["340"]),
        ("Duas classes", vec!["340", "869.3"]),
        ("Sem classe", vec![]),
    ] {
        let mut fields = vec![("001", title.to_owned())];
        fields.extend(
            classes
                .iter()
                .map(|c| ("082", format!("04\u{1f}a{c}\u{1f}223"))),
        );
        fields.push(("100", "1 \u{1f}aAssis, Machado de".to_owned()));
        fields.push(("245", format!("10\u{1f}a{title}")));
        fields.push(("250", "  \u{1f}a1. ed.".to_owned()));
        let fields: Vec<(&str, &str)> = fields.iter().map(|(tag, f)| (*tag, f.as_str())).collect();
        file.extend(marc(&fields));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Centro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode)
             SELECT id, 1, 1, 1, CASE title WHEN 'Tratado' THEN 'B1'
                 WHEN 'Duas classes' THEN 'B2' ELSE 'B3' END FROM instances;
         UPDATE items SET call_number = '340 OLD', copy_number = '1' WHERE barcode = 'B1';
         INSERT INTO item_issues (item_id, enumeration, statement)
             SELECT id, '2', 'v. 2' FROM items WHERE barcode = 'B1';",
    )
    .unwrap();
}

#[test]
fn an_unsaved_profile_is_tried_with_a_book_of_the_library() {
    let data = tempfile::tempdir().unwrap();
    books(data.path());
    // The tasks the server runs by itself after it starts are audited with no actor.
    let written = || -> (i64, i64, String) {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.query_row(
            "SELECT (SELECT count(*) FROM call_number_profiles),
                    (SELECT count(*) FROM audit_log
                      WHERE actor IS NOT NULL AND kind NOT LIKE 'staff%'),
                    (SELECT group_concat(coalesce(call_number, '-'), '|') FROM items)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    };
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    let token = csrf(&page);
    let before = written();
    let ask = |session: &str, token: &str, barcode: &str, layout: &str| {
        let fields = [
            ("csrf", token),
            ("row_version", "1"),
            ("name", ""),
            ("action", "trial"),
            ("trial", barcode),
            ("scheme", "ddc"),
            ("method", "letters"),
            ("mark", "none"),
            ("edition", "later"),
            ("copy", "later"),
            ("layout", layout),
            ("separator", " "),
        ];
        post(address, session, "/equipe/admin/catalogo/chamada", &fields)
    };
    let full = "{class};{notation};{edition}. ed.;v. {volume};{year};ex. {copy}";

    let answered = |barcode: &str, layout: &str| -> (String, serde_json::Value) {
        let response = ask(&chief, &token, barcode, layout);
        assert_status(&response, 200);
        let body = response.split_once("\r\n\r\n").unwrap().1;
        let answer: serde_json::Value = serde_json::from_str(body).unwrap();
        (
            answer["said"].as_str().unwrap().to_owned(),
            answer["label"].clone(),
        )
    };
    let (said, label) = answered(" b1 ", full);
    assert!(
        said.contains("Tratado\nWith this profile: 340 ASS v. 2\nOn the book today: 340 OLD\n"),
        "{said}"
    );
    assert!(
        said.contains("does not have it: year of publication."),
        "{said}"
    );
    assert!(
        said.contains("rules of this profile: edition, copy number."),
        "{said}"
    );

    // Two classification numbers: the first is used, and the person reads which.
    let (several, _) = answered("B2", "{class};{notation}");
    assert!(
        several.contains("(340, 869.3). This example uses 340."),
        "{several}"
    );
    assert!(several.contains("With this profile: 340 ASS"), "{several}");
    assert!(
        several.contains("The book has no call number today."),
        "{several}"
    );

    // The label is the library's, with the number proposed and not the one saved.
    assert_eq!(label["alt"], "Lines of the label: 340 | ASS | v. | 2");
    assert!(
        label["svg"].as_str().unwrap().starts_with("<svg"),
        "{label}"
    );
    assert_eq!(label["note"], serde_json::Value::Null);
    let (_, long) = answered("B1", "{class};SUPERCALIFRAGILISTICEXPIALIDOCIOUS{notation}");
    assert!(
        long["note"].as_str().unwrap().contains("does not fit"),
        "{long}"
    );

    let (none, label) = answered("B3", full);
    assert_eq!(label, serde_json::Value::Null);
    assert!(none.contains("lacks the selected classification"), "{none}");
    assert!(!none.contains("With this profile"), "{none}");

    for (barcode, reason) in [
        ("B9", "No book has the barcode “B9”"),
        (" ", "Scan or type"),
    ] {
        let refused = ask(&chief, &token, barcode, full);
        assert_status(&refused, 422);
        assert!(refused.contains(reason), "{refused}");
    }
    assert_status(&ask(&chief, &token, "B1", "{nothing}"), 422);
    assert_status(&ask(&chief, "wrong", "B1", full), 403);
    let editor = sign_in(address, "editor");
    assert_status(&ask(&editor, &token, "B1", full), 403);
    assert_eq!(written(), before);
}
