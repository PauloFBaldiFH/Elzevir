// SPDX-License-Identifier: GPL-3.0-or-later
//! What the authority records say of their headings and of a person, in the forms, in the
//! list of authorities and in the OPAC (docs/specs/catalog/authorities.md, items 81 to 88).

use super::*;

/// Two people whose names begin alike: one record is for names, the other for subjects.
fn people(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let person = |authid: u64, name: &str, uses: &str, more: &str| {
        KohaAuthorityRow {
        authid,
        xml: Some(
            format!(
                "<record xmlns=\"http://www.loc.gov/MARC21/slim\">\
                 <leader>00000nz  a2200000n  4500</leader>\
                 <controlfield tag=\"001\">{authid}</controlfield>\
                 <controlfield tag=\"008\">200101|| aznnn{uses}           |a aaa     d</controlfield>\
                 <datafield tag=\"100\" ind1=\"1\" ind2=\" \"><subfield code=\"a\">{name}</subfield>\
                 </datafield>{more}</record>"
            )
            .into_bytes(),
        ),
    }
    };
    let more = "<datafield tag=\"371\" ind1=\" \" ind2=\" \">\
                <subfield code=\"m\">iara@example.org</subfield></datafield>\
                <datafield tag=\"374\" ind1=\" \" ind2=\" \"><subfield code=\"a\">Escritora</subfield>\
                <subfield code=\"s\">1990</subfield></datafield>";
    let plan = koha_authorities(
        &[
            person(1, "Lagoa, Iara", "abb", more),
            person(2, "Lagoa, Rui", "bab", ""),
        ],
        Some("XX-Lib"),
    );
    let batch = KohaAuthorityBatch::Records {
        origin: "koha-dump".to_owned(),
        units: plan.units,
    };
    let command = WriteCommand::MigrateKohaAuthorities(Box::new(batch));
    store.submit(command).unwrap().wait().unwrap();
    store.shutdown().unwrap();
}

/// Links the author of the record that titles name to the authority record.
fn link(address: SocketAddr, session: &str, csrf: &str) {
    let page = request(
        address,
        "GET",
        "/equipe/acervo/autoridades/ligar",
        session,
        "",
    );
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

#[test]
fn the_records_uses_and_facts_show_where_the_library_chose() {
    let data = tempfile::tempdir().unwrap();
    library(
        data.path(),
        &[("Diário da serra", Some("Lagoa, Iara"), "Aves")],
    );
    people(data.path());
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    let suggested = |class: &str| {
        let path = format!("/equipe/acervo/sugestoes/{class}?q=lagoa");
        request(address, "GET", &path, &session, "")
    };
    // As before: both, with nothing of their uses.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !suggested("agentes").contains("Lagoa, Rui") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let both = suggested("agentes");
    assert!(
        both.contains("Lagoa, Iara") && both.contains("Lagoa, Rui"),
        "{both}"
    );
    assert!(
        !both.contains("for name") && !both.contains("for subject"),
        "{both}"
    );

    let on = |choice: &str| turn_on(address, &session, &csrf, choice);
    on("technical.cataloging.show_heading_use");
    let both = suggested("agentes");
    assert!(
        both.contains("for name") && both.contains("for subject"),
        "{both}"
    );
    let list = request(
        address,
        "GET",
        "/equipe/acervo/autoridades?q=lagoa",
        &session,
        "",
    );
    assert!(list.contains("· for name"), "{list}");

    on("technical.cataloging.consider_heading_use");
    let names = suggested("agentes");
    assert!(
        names.contains("Lagoa, Iara") && !names.contains("Lagoa, Rui"),
        "{names}"
    );
    let subjects = suggested("assuntos");
    assert!(
        subjects.contains("Lagoa, Rui") && !subjects.contains("Lagoa, Iara"),
        "{subjects}"
    );

    link(address, &session, &csrf);
    let record = request(address, "GET", "/record/1", "", "");
    assert!(!record.contains("About the authors"), "{record}");
    mark(
        address,
        &session,
        &csrf,
        "opac.portal.author_information",
        &["occupation"],
    );
    let record = request(address, "GET", "/record/1", "", "");
    let (_, authors) = record
        .split_once("About the authors")
        .unwrap_or_else(|| panic!("{record}"));
    assert!(authors.contains("Lagoa, Iara</h3>"), "{record}");
    assert!(authors.contains("Escritora (since 1990)"), "{record}");
    // The address of a living person shows only when marked by itself.
    assert!(!record.contains("iara@example.org"));
}
