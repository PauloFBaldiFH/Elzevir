// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related terms of an authority through the running server: in
//! its block and above the results of the OPAC (docs/specs/catalog/authorities.md, items 77
//! to 80; docs/specs/opac/search-and-record.md, item 27a; evolution roadmap item W3-13).
//! Every term is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

#[path = "authority_relatives_page/what_records_say.rs"]
mod what_records_say;

#[path = "authority_relatives_page/public_page.rs"]
mod public_page;

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const CHOICES: &str = "/equipe/admin/escolhas";
const PASSWORD: &str = "synthetic-password";

fn topic(authid: u64, heading: &str, broader: Option<(&str, u64)>) -> KohaAuthorityRow {
    let broader = broader.map_or_else(String::new, |(heading, target)| {
        format!(
            "<datafield tag=\"550\" ind1=\" \" ind2=\" \"><subfield code=\"w\">g</subfield>\
             <subfield code=\"a\">{heading}</subfield><subfield code=\"9\">{target}</subfield>\
             </datafield>"
        )
    });
    let xml = format!(
        "<record xmlns=\"http://www.loc.gov/MARC21/slim\"><leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{authid}</controlfield>\
         <datafield tag=\"150\" ind1=\" \" ind2=\" \"><subfield code=\"a\">{heading}</subfield>\
         </datafield>{broader}</record>"
    );
    KohaAuthorityRow {
        authid,
        xml: Some(xml.into_bytes()),
    }
}

/// A fictional record about `subject`, by `author` when it names one.
fn about(title: &str, author: Option<&str>, subject: &str) -> Record {
    let field = |tag: [u8; 3], indicators: [u8; 2], text: &str| Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: vec![Subfield {
            code: b'a',
            value: text.as_bytes().to_vec(),
        }],
    };
    let author = author.map(|author| field(*b"100", *b"1 ", author));
    let described = [
        field(*b"245", *b"00", title),
        field(*b"650", *b" 4", subject),
    ];
    Record {
        leader: *b"00000nam a2200000 i 4500",
        fields: author.into_iter().chain(described).collect(),
    }
}

/// Living beings, over animals, over birds, and the `titles`, each with its author and its
/// subject.
fn library(data: &Path, titles: &[(&str, Option<&str>, &str)]) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    let permissions = [
        Permission::StaffInterface,
        Permission::Cataloguing,
        Permission::CatalogPolicy,
    ];
    submit(WriteCommand::Staff(StaffCommand::Create {
        login: "chefe".to_owned(),
        password_hash: hash_password(PASSWORD).unwrap(),
        permissions: permissions.into(),
    }));
    let plan = koha_authorities(
        &[
            topic(1, "Seres vivos", None),
            topic(2, "Animais", Some(("Seres vivos", 1))),
            topic(3, "Aves", Some(("Animais", 2))),
        ],
        Some("XX-Lib"),
    );
    let origin = "koha-dump".to_owned();
    for batch in [
        KohaAuthorityBatch::Records {
            origin: origin.clone(),
            units: plan.units,
        },
        KohaAuthorityBatch::SeeAlso {
            origin,
            links: plan.see_also,
        },
    ] {
        submit(WriteCommand::MigrateKohaAuthorities(Box::new(batch)));
    }
    let mut file = Vec::new();
    for (title, author, subject) in titles {
        about(title, *author, subject)
            .write_iso2709(&mut file)
            .unwrap();
    }
    let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.failures.len(), 0, "{report:?}");
    store.shutdown().unwrap();
}

/// The subject of `heading` that titles name.
fn subject(data: &Path, heading: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT s.id FROM subjects s JOIN work_subjects w ON w.subject_id = s.id \
             WHERE s.heading = ?1",
            [heading],
            |row| row.get(0),
        )
        .unwrap()
}

/// Turns the choice on.
fn turn_on(address: SocketAddr, session: &str, csrf: &str, choice: &str) {
    save(address, session, csrf, choice, "&value=yes");
}

/// Marks these options of the choice.
fn mark(address: SocketAddr, session: &str, csrf: &str, choice: &str, options: &[&str]) {
    let marked = options
        .iter()
        .fold(String::new(), |marked, option| marked + "&value=" + option);
    save(address, session, csrf, choice, &marked);
}

/// Saves `value` in the choice, at the version the page shows.
fn save(address: SocketAddr, session: &str, csrf: &str, choice: &str, value: &str) {
    let page = request(address, "GET", CHOICES, session, "");
    let (_, form) = page
        .split_once(&format!("name=\"choice\" value=\"{choice}\""))
        .unwrap_or_else(|| panic!("{choice}: {page}"));
    let (_, rest) = form.split_once("name=\"row_version\" value=\"").unwrap();
    let version = rest.split('"').next().unwrap();
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={csrf}&choice={choice}&row_version={version}&action=save{value}");
    let saved = request(address, "POST", CHOICES, &headers, &body);
    assert!(saved.starts_with("HTTP/1.0 303 "), "{saved}");
}

/// Links the authorities the titles name to the authority records of the same heading.
fn link(address: SocketAddr, session: &str, csrf: &str) {
    let page = request(
        address,
        "GET",
        "/equipe/acervo/autoridades/ligar",
        session,
        "",
    );
    assert!(page.contains("by name, from A to Z"), "{page}");
    let field = |name: &str| {
        let (_, rest) = page
            .split_once(&format!("name=\"{name}\" value=\""))
            .unwrap_or_else(|| panic!("{name}: {page}"));
        rest.split('"').next().unwrap().to_owned()
    };
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={csrf}&stamp={}", field("stamp"));
    let linked = request(
        address,
        "POST",
        "/equipe/acervo/autoridades/ligar",
        &headers,
        &body,
    );
    assert!(linked.starts_with("HTTP/1.0 303 "), "{linked}");
}

/// The page at `path` once it holds `text`, or as it is after 20 seconds.
fn once(address: SocketAddr, path: &str, text: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let page = request(address, "GET", path, "", "");
        if page.contains(text) || Instant::now() > deadline {
            return page;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_terms_around_an_authority_show_in_its_block_and_in_the_opac() {
    let data = tempfile::tempdir().unwrap();
    // Living beings have no title.
    library(
        data.path(),
        &[
            ("Ninhos", None, "Aves"),
            ("Bichos do quintal", None, "Animais"),
        ],
    );
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    link(address, &session, &csrf);
    let block = format!(
        "/equipe/acervo/assunto/{}/campos",
        subject(data.path(), "Animais")
    );

    // The block says them in every library; the tree and the OPAC, where it chose so.
    let page = request(address, "GET", &block, &session, "");
    for label in ["Broader</span>", "Narrower</span>"] {
        assert!(page.contains(label), "{label}: {page}");
    }
    assert!(!page.contains("In the tree under"), "{page}");
    let found = once(address, "/search?q=animais", "Bichos do quintal");
    assert!(found.contains("Bichos do quintal"), "{found}");
    assert!(!found.contains("Ninhos"), "{found}");
    assert!(!found.contains("see-reference"), "{found}");

    turn_on(
        address,
        &session,
        &csrf,
        "technical.cataloging.authority_hierarchy",
    );
    let page = request(address, "GET", &block, &session, "");
    let (_, tree) = page.split_once("In the tree under").unwrap();
    assert!(tree.contains("Seres vivos</a>"), "{page}");
    let found = once(address, "/search?q=animais", "see-reference");
    // Living beings have no title: the notice would lead nowhere.
    assert_eq!(found.matches("see-reference").count(), 1, "{found}");
    let (_, line) = found.split_once("Narrower than “animais”:").unwrap();
    assert!(line.split("</p>").next().unwrap().contains(">Aves</a>"));

    turn_on(
        address,
        &session,
        &csrf,
        "technical.cataloging.related_terms_in_search",
    );
    let found = once(address, "/search?q=animais", "Ninhos");
    assert!(found.contains("Ninhos"), "{found}");
    assert!(found.contains("Bichos do quintal"));
}
