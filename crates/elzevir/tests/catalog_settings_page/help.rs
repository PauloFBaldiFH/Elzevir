// SPDX-License-Identifier: GPL-3.0-or-later
//! CN-19 through the running server: the procedures of the call numbers, each to who may use its
//! screen (docs/specs/catalog/call-number.md, section 48).
use super::*;

const CATALOG: [(&str, &str); 4] = [
    ("call-generate", "/equipe/acervo"),
    ("call-check", "/equipe/acervo/exemplares"),
    ("call-batch", "/equipe/acervo/exemplares/numeros"),
    ("call-labels", "/equipe/etiquetas/trocar"),
];
const SETTINGS: [(&str, &str); 2] = [
    ("call-profiles", "/equipe/admin/catalogo#call-profiles"),
    ("call-tables", "/equipe/admin/catalogo#table-preview"),
];

#[test]
fn each_procedure_of_the_call_numbers_opens_its_screen_to_who_may_use_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let ask = |session: &str, topic: &str| {
        let bar = request(address, "GET", "/equipe/barra", session, "");
        let headers = format!("{session}x-elzevir-csrf: {}\r\n", csrf(&bar));
        let path = format!("/equipe/ia/ajuda/{topic}");
        request(address, "GET", &path, &headers, "")
    };
    let (chief, admin, editor) = (
        sign_in(address, "chief"),
        sign_in(address, "admin"),
        sign_in(address, "editor"),
    );
    let mut texts = std::collections::BTreeSet::new();
    for (topic, link) in CATALOG.into_iter().chain(SETTINGS) {
        let answer = ask(&chief, topic);
        assert_status(&answer, 200);
        let body = answer.split_once("\r\n\r\n").unwrap().1;
        let reply: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(reply["href"], link, "{topic}");
        let text = reply["text"].as_str().unwrap();
        assert!(!text.starts_with("help-"), "{topic} has no text");
        assert!(texts.insert(text.to_owned()), "{topic} repeats another");
        let screen = link.split('#').next().unwrap();
        assert_status(&request(address, "GET", screen, &chief, ""), 200);
        assert_status(&ask(&editor, topic), 403);
    }
    for (topic, _) in CATALOG {
        assert_status(&ask(&admin, topic), 403);
    }
    for (topic, _) in SETTINGS {
        assert_status(&ask(&admin, topic), 200);
    }
}
