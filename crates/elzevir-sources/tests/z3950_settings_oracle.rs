// SPDX-License-Identifier: GPL-3.0-or-later
//! The query a Z39.50 server with attributes of its own is asked, against the messages
//! Koha 26.05 sent for the same servers and the same words
//! (docs/specs/catalog/copy-cataloging.md, items 10b and 12), the greeting of those with a
//! login, and the query of an SRU server for each field of Koha's form (item 16c). Recorded
//! with
//! `tools/koha-parity/record_server_settings.pl`.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test over a recording"
)]

use std::collections::{BTreeMap, HashMap};

use elzevir_app::drafts::{DraftField, DraftQuery, TypedQuery};
use elzevir_app::source_servers::{
    PasswordState, QueryAttributes, QuerySettings, ServerLogin, ServerPassword,
};
use elzevir_sources::Credentials;
use elzevir_sources::ber::{self, Element};
use elzevir_sources::cql;
use elzevir_sources::z3950::{init_request, search_request_of};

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
        "issn" => (DraftField::Issn, "0000-0019"),
        "publicationyear" => (DraftField::Year, "1899"),
        "subject" => (DraftField::Subject, "Ciume"),
        "lccall" => (DraftField::LcCallNumber, "PQ9697.M18"),
        "controlnumber" => (DraftField::ControlNumber, "000123"),
        "dewey" => (DraftField::Dewey, "869.3"),
        "stdid" => (DraftField::StandardIdentifier, "9788535902771"),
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

/// The part `tag` of a message, element by element, whatever way its lengths were written.
fn part(message: &[u8], tag: u32) -> Option<String> {
    fn shown(element: &Element<'_>) -> String {
        if element.constructed {
            let children = element.children().unwrap();
            let children: Vec<String> = children.iter().map(shown).collect();
            format!("{}[{}]", element.number, children.join(" "))
        } else {
            format!("{}={:02x?}", element.number, element.content)
        }
    }
    let (message, rest) = ber::read(message).unwrap();
    assert!(rest.is_empty());
    let parts = message.children().unwrap();
    parts.iter().find(|part| part.is_context(tag)).map(shown)
}

/// The query of a Search.
fn query(message: &[u8]) -> String {
    part(message, 21).unwrap()
}

#[test]
fn each_server_is_greeted_as_koha_greeted_it() {
    let login = |name: &str, password: Option<&str>| {
        let login = ServerLogin {
            name: name.to_owned(),
            password: PasswordState::None,
            ..ServerLogin::default()
        };
        Credentials::new(&login, password.and_then(ServerPassword::new))
    };
    let mut compared = Vec::new();
    for line in RECORDED.lines().filter(|line| line.starts_with("init\t")) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [_, server, message] = cells[..] else {
            panic!("{line}");
        };
        let credentials = match server {
            "user" => login("ficticio", None),
            "both" => login("ficticio", Some("segredo-ficticio")),
            "password" => login("", Some("segredo-ficticio")),
            _ => Credentials::default(),
        };
        let ours = part(&init_request("test", &credentials), 7);
        assert_eq!(ours, part(&bytes(message), 7), "{server}");
        compared.extend(ours.map(|_| server));
    }
    compared.sort_unstable();
    assert_eq!(compared, ["both", "password", "user"]);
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
    assert_eq!(compared, 31);
}

/// The indexes each fictional SRU server had in Koha.
fn indexes(server: &str) -> HashMap<DraftField, String> {
    let named: &[(DraftField, &str)] = match server {
        "some" => &[
            (DraftField::Isbn, "bath.isbn"),
            (DraftField::Any, "cql.anywhere"),
            (DraftField::Year, "dc.date"),
            (DraftField::Subject, "dc.subject"),
        ],
        "short" => &[
            (DraftField::Title, "dc.title"),
            (DraftField::StandardIdentifier, "dc.identifier"),
        ],
        "none" => &[],
        other => panic!("{other} was not asked"),
    };
    named
        .iter()
        .map(|(field, index)| (*field, (*index).to_owned()))
        .collect()
}

#[test]
fn each_sru_server_is_asked_the_words_koha_wrote() {
    let mut compared = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("cql\t")) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [_, server, names, koha] = cells[..] else {
            panic!("{line}");
        };
        let words: Vec<_> = names.split(',').map(typed).collect();
        let word = |field| {
            let mut words = words.iter();
            words
                .find(|(other, _)| *other == field)
                .map_or("", |(_, word)| word)
        };
        let query = DraftQuery::new(&TypedQuery {
            isbn: word(DraftField::Isbn),
            issn: word(DraftField::Issn),
            title: word(DraftField::Title),
            author: word(DraftField::Author),
            any: word(DraftField::Any),
            year: word(DraftField::Year),
            subject: word(DraftField::Subject),
            lc_call_number: word(DraftField::LcCallNumber),
            dewey: word(DraftField::Dewey),
            control_number: word(DraftField::ControlNumber),
            standard_identifier: word(DraftField::StandardIdentifier),
        })
        .unwrap();
        assert_eq!(cql(&query, &indexes(server)), koha, "{server}: {names}");
        compared += 1;
    }
    assert_eq!(compared, 33);
}
