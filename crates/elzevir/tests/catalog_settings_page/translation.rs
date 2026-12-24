// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-09 part 1 through the running server: a translation gets the letters of its language,
//! from the list of the profile, and a record that is not clear waits for a person.
use super::preferred_title::marc;
use super::*;
use serde_json::{Value, json};

/// The Instance ids of a Portuguese translation, a Danish one and the English original.
fn books(data: &Path) -> [i64; 3] {
    library(data);
    let path = data.join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut file = Vec::new();
    for (id, languages, title) in [
        ("t1", "1 \x1fapor\x1fheng", "Barco verde"),
        ("t2", "1 \x1fadan\x1fheng", "Den båd"),
        ("t3", "0 \x1faeng", "Green boat"),
    ] {
        file.extend(marc(&[
            ("001", id),
            ("041", languages),
            ("100", "1 \x1faSilva, Ana"),
            ("240", "10\x1faGreen boat"),
            ("245", &format!("10\x1fa{title}")),
            ("700", "1 \x1faLemos, Rui\x1fetradutor"),
        ]));
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    ["Barco verde", "Den båd", "Green boat"].map(|title| {
        db.query_row("SELECT id FROM instances WHERE title = ?1", [title], |r| {
            r.get(0)
        })
        .unwrap()
    })
}

/// The answer of the preview of one row, with the profile `Shelf`.
fn preview(
    address: SocketAddr,
    chief: &str,
    token: &str,
    instance: i64,
    language: &Value,
) -> Value {
    let body = json!({"name":"Shelf","choice":"","volume":"",
        "adjustment":{"source":"","local":"","mark":null,"title":null,"language":language},
        "rows":[{"copy":"","inventory":""}]});
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada");
    let response = request(address, "POST", &path, &headers, &body.to_string());
    assert_status(&response, 200);
    serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn a_profile_adds_the_language_letters_and_keeps_its_own_list() {
    let data = tempfile::tempdir().unwrap();
    let [portuguese, danish, original] = books(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    // A new profile starts with the most widespread practice and a list to change.
    assert!(page.contains("value=\"point\" selected>"), "{page}");
    assert!(page.contains("name=\"language_letters\""), "{page}");
    assert!(page.contains("value=\"por P; eng E;"), "{page}");
    let token = csrf(&page);
    let save_with = |version: &str, action: &str, rule: &str, letters: &str, by: &str| {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("name", "Shelf"),
            ("action", action),
            ("scheme", "primary"),
            ("method", "letters"),
            ("mark", "one"),
            ("title", "preferred"),
            ("translation", rule),
            ("language_letters", letters),
            ("translator", by),
            ("edition", "never"),
            ("copy", "never"),
            ("layout", "{notation}"),
            ("separator", " "),
        ];
        post(address, &chief, "/equipe/admin/catalogo/chamada", &fields)
    };
    let save = |version: &str, action: &str, rule: &str, letters: &str| {
        save_with(version, action, rule, letters, "never")
    };
    for mistake in ["", "por", "por P; por Q", "pt P"] {
        let refused = save("1", "create", "point", mistake);
        assert_status(&refused, 422);
        assert!(refused.contains("Check the letters"), "{refused}");
    }
    assert_status(&save("1", "create", "colon", "por Pt; eng I"), 303);
    let shown = |instance, language: Value| preview(address, &chief, &token, instance, &language);
    let answer = shown(portuguese, Value::Null);
    assert_eq!(answer["values"][0], "SILg:Pt");
    let why = answer["sources"][0]["why"].as_str().unwrap();
    assert!(why.contains("The letters Pt stand for"), "{why}");
    assert!(why.contains("Portuguese"), "{why}");
    // The original has the same author number and title mark, without letters.
    assert_eq!(shown(original, Value::Null)["values"][0], "SILg");
    // The profile has no letters for Danish: a person types them or leaves them out.
    let refused = shown(danish, Value::Null);
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.contains("no letters for this language"),
        "{message}"
    );
    assert!(message.contains("dan"), "{message}");
    assert_eq!(shown(danish, json!({"typed":"D"}))["values"][0], "SILg:D");
    assert_eq!(shown(danish, json!("left_out"))["values"][0], "SILg");
    let refused = shown(danish, json!({"typed":""}));
    assert!(refused["message"].as_str().unwrap().contains("one to four"));
    // The translator's initial, when the profile asks. The original never has it.
    assert_status(&save_with("2", "save", "point", "por P", "always"), 303);
    let answer = shown(portuguese, Value::Null);
    assert_eq!(answer["values"][0], "SILg.Pl");
    let why = answer["sources"][0]["why"].as_str().unwrap();
    assert!(why.contains("the translator, Lemos, Rui"), "{why}");
    assert_eq!(shown(original, Value::Null)["values"][0], "SILg");
    // Without the rule the list on the form is not saved, and the profile is as before.
    assert_status(&save_with("3", "save", "none", "por P", "always"), 303);
    assert_eq!(shown(portuguese, Value::Null)["values"][0], "SILg");
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let saved: String = db
        .query_row("SELECT profile FROM call_number_profiles", [], |r| r.get(0))
        .unwrap();
    assert!(!saved.contains("language") && !saved.contains("transla"));
}
