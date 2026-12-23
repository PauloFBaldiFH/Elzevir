// SPDX-License-Identifier: GPL-3.0-or-later
//! The query a Z39.50 server with attributes of its own is asked, against the messages
//! Koha 26.05 sent for the same servers and the same words
//! (docs/specs/catalog/copy-cataloging.md, item 12). Recorded with
//! `tools/koha-parity/record_server_settings.pl`.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test over a recording"
)]

use std::collections::BTreeMap;

use elzevir_app::drafts::DraftField;
use elzevir_app::source_servers::{QueryAttributes, QuerySettings};
use elzevir_sources::ber::{self, Element};
use elzevir_sources::z3950::search_request_of;

const RECORDED: &str = include_str!("data/z3950-settings-oracle.tsv");

/// The `attributes` each fictional server had in Koha. The others had none.
const ATTRIBUTES: [(&str, &str); 4] = [
    ("phrase", "@attr 4=1"),
    ("several", "@attr 2=3 @attr 4=6 @attr 5=100"),
    ("use", "@attr 1=1016 @attr 3=3"),
    ("names", "@attr 4=1 @attr 1=1003"),
];

/// The word typed in a field of Koha, with the field of Elzevir it is.
fn typed(koha: &str) -> (DraftField, &'static str) {
    match koha {
        "title" => (DraftField::Title, "Dom Casmurro"),
        "isbn" => (DraftField::Isbn, "9788535902771"),
        "author" => (DraftField::Author, "Assis"),
        "srchany" => (DraftField::Any, "Capitu"),
        "authorpersonal" => (DraftField::PersonalName, "Assis"),
        "nameany" => (DraftField::Name, "Machado"),
        "uniformtitle" => (DraftField::UniformTitle, "Esau e Jaco"),
        other => panic!("{other} was not typed"),
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    let digits: Vec<char> = hex.chars().collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(&pair.iter().collect::<String>(), 16).unwrap())
        .collect()
}

/// The query of a Search, element by element, whatever way its lengths were written.
fn query(message: &[u8]) -> String {
    fn shown(element: &Element<'_>) -> String {
        if element.constructed {
            let children = element.children().unwrap();
            let children: Vec<String> = children.iter().map(shown).collect();
            format!("{}[{}]", element.number, children.join(" "))
        } else {
            format!("{}={:02x?}", element.number, element.content)
        }
    }
    let (search, rest) = ber::read(message).unwrap();
    assert!(rest.is_empty());
    let parts = search.children().unwrap();
    shown(parts.iter().find(|part| part.is_context(21)).unwrap())
}

#[test]
fn each_server_is_asked_the_query_koha_sent() {
    let attributes = BTreeMap::from(ATTRIBUTES);
    let mut compared = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("search\t")) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [_, server, fields, message] = cells[..] else {
            panic!("{line}");
        };
        let settings = QuerySettings {
            every: QueryAttributes::parse(attributes.get(server).unwrap_or(&"")).unwrap(),
            fields: BTreeMap::new(),
        };
        let words: Vec<_> = fields.split(',').map(typed).collect();
        let ours = search_request_of(&["livros".to_owned()], &words, &settings);
        assert_eq!(query(&ours), query(&bytes(message)), "{server}: {fields}");
        compared += 1;
    }
    assert_eq!(compared, 23);
}
