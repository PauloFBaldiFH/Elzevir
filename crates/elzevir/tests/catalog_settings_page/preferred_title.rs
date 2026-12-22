// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-08 part 3 through the running server: a translation files by its own title until
//! the profile, or one preview, asks for the preferred title of the Work.
use super::*;
use serde_json::{Value, json};

/// A MARC21 record of these fields, each with its indicators and subfields.
pub(super) fn marc(fields: &[(&str, &str)]) -> Vec<u8> {
    let (mut directory, mut body) = (String::new(), String::new());
    for (tag, data) in fields {
        let data = format!("{data}\x1e");
        write!(directory, "{tag}{:04}{:05}", data.len(), body.len()).unwrap();
        body.push_str(&data);
    }
    let base = 24 + directory.len() + 1;
    let total = base + body.len() + 1;
    format!("{total:05}nam a22{base:05} a 4500{directory}\x1e{body}\x1d").into_bytes()
}

/// The Instance ids of a translation with a uniform title and of a book without one.
fn books(data: &Path) -> [i64; 2] {
    library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut file = marc(&[
        ("001", "t1"),
        ("100", "1 \x1faSilva, Ana"),
        ("240", "10\x1faGreen boat"),
        ("245", "10\x1faBarco verde"),
    ]);
    file.extend(marc(&[
        ("001", "t2"),
        ("100", "1 \x1faSouza, Rui"),
        ("245", "10\x1faCasa azul"),
    ]));
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    ["Barco verde", "Casa azul"].map(|title| {
        db.query_row("SELECT id FROM instances WHERE title = ?1", [title], |r| {
            r.get(0)
        })
        .unwrap()
    })
}

#[test]
fn the_uniform_title_marks_a_translation_when_the_profile_asks() {
    let data = tempfile::tempdir().unwrap();
    let [translation, plain] = books(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    for (version, name, title) in [("1", "Own", "instance"), ("2", "Original", "preferred")] {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("name", name),
            ("action", "create"),
            ("scheme", "primary"),
            ("method", "letters"),
            ("mark", "one"),
            ("title", title),
            ("edition", "never"),
            ("copy", "never"),
            ("layout", "{notation}"),
            ("separator", " "),
        ];
        let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
        assert_status(&saved, 303);
    }
    let page = request(address, "GET", PAGE, &chief, "");
    assert!(page.contains("value=\"preferred\" selected>"), "{page}");
    let preview = |instance: i64, name: &str, title: Option<&str>| {
        let body = json!({"name":name,"choice":"","volume":"",
            "adjustment":{"source":"","local":"","mark":null,"title":title},
            "rows":[{"copy":"","inventory":""}]});
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let path = format!("/equipe/acervo/instancia/{instance}/exemplares/chamada");
        let response = request(address, "POST", &path, &headers, &body.to_string());
        assert_status(&response, 200);
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        let answer: Value = serde_json::from_str(body).unwrap();
        ["/values/0", "/sources/0/why"]
            .map(|at| answer.pointer(at).unwrap().as_str().unwrap().to_owned())
    };
    let uniform = "The title used is the uniform title, “Green boat”.";
    let [value, why] = preview(translation, "Own", None);
    assert_eq!(value, "SILb");
    assert!(!why.contains("The title used"), "{why}");
    for (name, title) in [("Original", None), ("Own", Some("preferred"))] {
        let [value, why] = preview(translation, name, title);
        assert_eq!(value, "SILg", "{name}");
        assert!(why.contains(uniform), "{why}");
    }
    assert_eq!(
        preview(translation, "Original", Some("instance"))[0],
        "SILb"
    );
    // A typed title replaces every recorded one, and an empty one is refused.
    let typed = |text: &str| {
        let body = json!({"name":"Original","choice":"","volume":"",
            "adjustment":{"source":"","local":"","mark":null,"title":null,"typed_title":text},
            "rows":[{"copy":"","inventory":""}]});
        let headers =
            format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
        let path = format!("/equipe/acervo/instancia/{translation}/exemplares/chamada");
        request(address, "POST", &path, &headers, &body.to_string())
    };
    assert!(typed("Mil barcos").contains("\"SILm\""));
    let refused = typed("");
    assert!(refused.contains("The typed title is empty"), "{refused}");
    // Without a uniform title the Work's own title is used, and the preview says so.
    let [value, why] = preview(plain, "Original", None);
    assert_eq!(value, "SOUc");
    assert!(
        why.contains("because the Work has no uniform title"),
        "{why}"
    );
}

#[test]
fn a_new_profile_starts_with_the_name_of_the_institution_and_a_saved_one_keeps_its_rule() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    let rules = |page: &str| -> Vec<String> {
        page.split("<select name=\"corporate\">")
            .skip(1)
            .map(|rest| {
                let (before, _) = rest.split_once(" selected>").unwrap();
                before.rsplit('"').nth(1).unwrap().to_owned()
            })
            .collect()
    };
    assert_eq!(rules(&page), ["base"]);
    // A profile without the rule, as every profile from before it.
    let token = csrf(&page);
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Before"),
        ("action", "create"),
        ("scheme", "primary"),
        ("method", "letters"),
        ("mark", "one"),
        ("edition", "never"),
        ("copy", "never"),
        ("layout", "{notation}"),
        ("separator", " "),
    ];
    let saved = post(address, &chief, "/equipe/admin/catalogo/chamada", &fields);
    assert_status(&saved, 303);
    let page = request(address, "GET", PAGE, &chief, "");
    assert_eq!(rules(&page), ["first", "base"]);
}
