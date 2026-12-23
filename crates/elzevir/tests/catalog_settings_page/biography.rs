// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-09 parts 3 to 5 and CN-10 part 1 through the running server: two branches with opposite
//! rules for the same biography, book of criticism, organized collection and papers of an
//! event, and a person chosen for one preview.
use super::preferred_title::marc;
use super::*;
use serde_json::{Value, json};

/// The Instance ids of a biography of one person, of one with two people as subjects,
/// of a study of a person's work, of a collection she organized, and of the papers of an event.
fn books(data: &Path) -> [i64; 5] {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (id, title, second) in [("b1", "Vida breve", false), ("b2", "Duas vidas", true)] {
        let title = format!("10\x1fa{title}");
        let mut fields = vec![
            ("001", id),
            ("100", "1 \x1faBraga, Eva"),
            ("245", title.as_str()),
            ("600", "14\x1faSouza, Ana"),
        ];
        if second {
            fields.push(("600", "14\x1faLima, Rui"));
        }
        fields.push(("655", " 4\x1faBiografia"));
        file.extend(marc(&fields));
    }
    file.extend(marc(&[
        ("001", "b3"),
        ("100", "1 \x1faBraga, Eva"),
        ("245", "10\x1faLer Souza"),
        ("600", "14\x1faSouza, Ana\x1fxCrítica e interpretação"),
    ]));
    file.extend(marc(&[
        ("001", "b4"),
        ("100", "1 \x1faBraga, Eva\x1feorg."),
        ("245", "10\x1faContos do norte"),
    ]));
    file.extend(marc(&[
        ("001", "b5"),
        (
            "111",
            "2 \x1faCongresso Brasileiro\x1fn(25. :\x1fd2013 :\x1fcRecife)",
        ),
        ("245", "10\x1faAnais do congresso"),
        ("260", "  \x1fc2015"),
    ]));
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Centro'), (2, 'Norte');")
        .unwrap();
    let titles = [
        "Vida breve",
        "Duas vidas",
        "Ler Souza",
        "Contos do norte",
        "Anais do congresso",
    ];
    titles.map(|title| {
        db.query_row("SELECT id FROM instances WHERE title = ?1", [title], |r| {
            r.get(0)
        })
        .unwrap()
    })
}

#[test]
fn each_branch_files_a_biography_by_its_own_rule() {
    let data = tempfile::tempdir().unwrap();
    let [one, two, study, tales, papers] = books(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    // Only the form of a new profile is on the page, and it starts with the practice.
    assert!(page.contains("value=\"subject\" selected>"), "{page}");
    assert!(page.contains("value=\"author\" selected>"), "{page}");
    let token = csrf(&page);
    for (version, name, scope, rule, criticism, compiled, event) in [
        ("1", "Centro", "1", "subject", "author", "title", "year"),
        ("2", "Norte", "2", "writer", "critic", "organizer", "usual"),
    ] {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("name", name),
            ("action", "create"),
            ("scope", scope),
            ("scheme", "primary"),
            ("method", "letters"),
            ("mark", "one"),
            ("biography", rule),
            ("criticism", criticism),
            ("compiled", compiled),
            ("event", event),
            ("edition", "never"),
            ("copy", "never"),
            ("layout", "{notation}"),
            ("separator", " "),
        ];
        let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
        assert_status(&saved, 303);
    }
    let preview = |instance: i64, source: &str| -> Value {
        let row = |home: &str| json!({"copy":"","inventory":"","home":home,"collection":""});
        let body = json!({"name":"","choice":"","volume":"",
            "adjustment":{"source":source,"local":"","mark":null},
            "rows":[row("1"), row("2")]});
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada");
        let response = request(address, "POST", &path, &headers, &body.to_string());
        assert_status(&response, 200);
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let answer = preview(one, "");
    assert_eq!(answer["values"], json!(["SOUb", "BRAv"]));
    let why = |answer: &Value, row: usize| {
        let why = answer["sources"][row]["why"].as_str().unwrap();
        why.to_owned()
    };
    let said = why(&answer, 0);
    assert!(said.contains("the person the book is about"), "{said}");
    assert!(said.contains("the writer, Braga, Eva"), "{said}");
    assert!(!why(&answer, 1).contains("biography"));
    // Two people: the main entry, with the reason, until a person is chosen.
    let answer = preview(two, "");
    assert_eq!(answer["values"], json!(["BRAd", "BRAd"]));
    let said = why(&answer, 0);
    assert!(said.contains("Souza, Ana; Lima, Rui"), "{said}");
    let answer = preview(two, "subject:Lima, Rui");
    assert_eq!(answer["values"], json!(["LIMb", "LIMb"]));
    let grid = format!("/equipe/acervo/instancia/{two}/exemplares");
    let grid = request(address, "GET", &grid, &chief, "");
    assert!(grid.contains("value=\"subject:Lima, Rui\""), "{grid}");
    // Criticism stands after the author's books, or under the critic.
    let answer = preview(study, "");
    assert_eq!(answer["values"], json!(["SOUZ", "BRAl"]));
    let said = why(&answer, 0);
    assert!(said.contains("criticism of this author's work"), "{said}");
    // A collection stands under its title, or under who organized it.
    let answer = preview(tales, "");
    assert_eq!(answer["values"], json!(["CON", "BRAc"]));
    let said = why(&answer, 0);
    assert!(said.contains("only organized the collection"), "{said}");
    // The papers of an event take the year of the event, not the year they were published.
    let answer = preview(papers, "");
    assert_eq!(answer["values"], json!(["CON 2013", "CONa"]));
    let said = why(&answer, 0);
    assert!(said.contains("the year 2013 in its name"), "{said}");
}
