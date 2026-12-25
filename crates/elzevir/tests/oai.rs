// SPDX-License-Identifier: GPL-3.0-or-later
//! The OAI-PMH repository over the real store, with the 200 records of the staff export
//! (docs/specs/opac/oai-pmh.md): a harvester gets every record visible in the OPAC, and a
//! hidden one only as deleted.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

#[path = "common/bin.rs"]
mod bin;
mod common;
mod oai_client;

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::catalog::InstanceId;
use elzevir_store::ElzevirStore;
use elzevir_web::router;

use common::imported;
use oai_client::{app, empty_index, get, send, settings, state, token};

/// The text between `open` and the next `close`, for every occurrence.
fn between<'a>(xml: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    xml.split(open)
        .skip(1)
        .map(|rest| rest.split(close).next().unwrap())
        .collect()
}

fn first_instance(store: &ElzevirStore) -> InstanceId {
    use elzevir_app::oai::OaiCatalog;
    store.headers(0, None, None, None, 1).unwrap()[0].instance
}

fn hide(store: &ElzevirStore, instance: InstanceId) {
    let version = store.instance(instance).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(true)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn identify_and_the_formats_describe_the_repository() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let (app, events) = app(&store, empty_index(), 50);

    let identify = get(&app, &[("verb", "Identify")]);
    assert!(identify.contains("<repositoryName>Biblioteca de exemplo</repositoryName>"));
    assert!(identify.contains("<baseURL>https://biblioteca.example/oai</baseURL>"));
    assert!(identify.contains("<protocolVersion>2.0</protocolVersion>"));
    assert!(identify.contains("<adminEmail>admin@biblioteca.example</adminEmail>"));
    assert!(identify.contains("<deletedRecord>persistent</deletedRecord>"));
    assert!(identify.contains("<granularity>YYYY-MM-DDThh:mm:ssZ</granularity>"));
    assert!(!identify.contains("0001-01-01"));

    let formats = get(&app, &[("verb", "ListMetadataFormats")]);
    for prefix in ["oai_dc", "marc21", "marcxml", "bibframe"] {
        assert!(formats.contains(&format!("<metadataPrefix>{prefix}</metadataPrefix>")));
    }
    let events = events.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event.outcome == "answered"));
}

#[test]
fn get_record_writes_dublin_core_and_marcxml_without_the_items() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 50);
    let instance = first_instance(&store);
    let identifier = format!("biblioteca.example:{}", instance.0);

    let dc = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", &identifier),
            ("metadataPrefix", "oai_dc"),
        ],
    );
    assert!(dc.contains(&format!("<identifier>{identifier}</identifier>")));
    assert!(dc.contains("<oai_dc:dc"));
    assert!(dc.contains("<dc:title>"));
    assert!(!dc.contains("status=\"deleted\""));

    let marcxml = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", &identifier),
            ("metadataPrefix", "marcxml"),
        ],
    );
    assert!(marcxml.contains("<metadata><record"));
    assert!(marcxml.contains("xmlns=\"http://www.loc.gov/MARC21/slim\""));
    assert!(marcxml.contains("tag=\"245\""));
    assert!(!marcxml.contains("tag=\"952\""));
    assert!(!marcxml.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<record"));

    let missing = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", "biblioteca.example:999999"),
            ("metadataPrefix", "oai_dc"),
        ],
    );
    assert!(missing.contains("<error code=\"idDoesNotExist\">"));
    let foreign = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", &format!("other.example:{}", instance.0)),
            ("metadataPrefix", "oai_dc"),
        ],
    );
    assert!(foreign.contains("<error code=\"idDoesNotExist\">"));
}

#[test]
fn a_harvest_in_pages_gets_every_record_and_a_hidden_one_as_deleted() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let hidden = first_instance(&store);
    hide(&store, hidden);
    let (app, events) = app(&store, empty_index(), 60);

    let mut identifiers = BTreeSet::new();
    let mut deleted = Vec::new();
    let mut page = get(
        &app,
        &[("verb", "ListRecords"), ("metadataPrefix", "oai_dc")],
    );
    let mut pages = 1;
    loop {
        for record in between(&page, "<record>", "</record>") {
            let identifier = between(record, "<identifier>", "</identifier>")[0];
            assert!(
                identifiers.insert(identifier.to_owned()),
                "{identifier} twice"
            );
            if record.contains("<header status=\"deleted\">") {
                assert!(!record.contains("<metadata>"));
                deleted.push(identifier.to_owned());
            } else {
                assert!(record.contains("<metadata>"));
            }
        }
        match token(&page) {
            Some(next) if !next.is_empty() => {
                page = get(&app, &[("verb", "ListRecords"), ("resumptionToken", &next)]);
                pages += 1;
            }
            _ => break,
        }
    }
    assert_eq!(pages, 4);
    assert_eq!(identifiers.len(), 200);
    assert_eq!(deleted, vec![format!("biblioteca.example:{}", hidden.0)]);
    // The last page of a resumed list closes it with an empty token.
    assert!(page.contains("<resumptionToken cursor=\"180\"/>"));
    let harvested: usize = events
        .lock()
        .unwrap()
        .iter()
        .map(|event| event.records)
        .sum();
    assert_eq!(harvested, 200);

    // GetRecord of the hidden one: the header alone.
    let record = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", &format!("biblioteca.example:{}", hidden.0)),
            ("metadataPrefix", "marc21"),
        ],
    );
    assert!(record.contains("<header status=\"deleted\">"));
    assert!(!record.contains("<metadata>"));
}

/// A deleted record goes out as deleted, with the date of its deletion, and whole again with
/// the date of its return (oai-pmh.md, item 8a; record-bin.md, item 59).
#[test]
fn a_deleted_record_stays_in_the_harvest_as_deleted_until_it_is_restored() {
    let (dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 1000);
    let instance = bin::delete_one(&store);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "UPDATE deleted_instances SET deleted_at = '2031-05-06T07:08:09Z'",
            [],
        )
        .unwrap();
    let identifier = format!("biblioteca.example:{}", instance.0);
    let header = format!(
        "<header status=\"deleted\"><identifier>{identifier}</identifier>\
         <datestamp>2031-05-06T07:08:09Z</datestamp></header>"
    );
    let one = [
        ("verb", "GetRecord"),
        ("identifier", identifier.as_str()),
        ("metadataPrefix", "oai_dc"),
    ];
    let record = get(&app, &one);
    assert!(record.contains(&header), "{record}");
    assert!(!record.contains("<metadata>"));

    // In its place in the list, and the only one that changed since.
    let list = [("verb", "ListRecords"), ("metadataPrefix", "oai_dc")];
    let all = get(&app, &list);
    assert_eq!(between(&all, "<record>", "</record>").len(), 200);
    assert_eq!(all.matches("status=\"deleted\"").count(), 1);
    let numbers: Vec<i64> = between(&all, "<identifier>", "</identifier>")
        .iter()
        .map(|found| found.rsplit(':').next().unwrap().parse().unwrap())
        .collect();
    assert!(numbers.is_sorted());
    let since = get(&app, &[list[0], list[1], ("from", "2031-05-06")]);
    assert_eq!(between(&since, "<record>", "</record>").len(), 1);
    assert!(since.contains(&header));

    // For ever: what nothing can bring back is still told.
    let kept: (Option<String>, String) = connection
        .query_row("SELECT image, marcxml FROM deleted_instances", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    connection
        .execute(
            "UPDATE deleted_instances SET image = NULL, marcxml = '', purged_at = deleted_at",
            [],
        )
        .unwrap();
    assert!(get(&app, &one).contains(&header));
    connection
        .execute(
            "UPDATE deleted_instances SET image = ?1, marcxml = ?2, purged_at = NULL",
            rusqlite::params![kept.0, kept.1],
        )
        .unwrap();

    bin::restore_all(&store);
    let back = get(&app, &one);
    assert!(back.contains("<metadata>"), "{back}");
    assert!(!back.contains("2031-05-06"));
    let all = get(&app, &list);
    assert_eq!(between(&all, "<record>", "</record>").len(), 200);
    assert!(!all.contains("status=\"deleted\""));
}

/// A record merged into another is told as deleted, and the one that stayed as changed; the
/// undoing tells both again (record-merge.md, item 43).
#[test]
fn a_merged_record_is_told_as_deleted_until_the_merge_is_undone() {
    let (dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 1000);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut two = connection
        .prepare("SELECT id FROM instances ORDER BY id LIMIT 2")
        .unwrap();
    let two: Vec<i64> = two
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let [kept, absorbed] = [two[0], two[1]].map(InstanceId);
    let long_ago = "UPDATE instance_datestamps SET changed_at = '2001-01-01T00:00:00Z'";
    connection.execute(long_ago, []).unwrap();
    let get_one = |id: InstanceId| {
        let identifier = format!("biblioteca.example:{}", id.0);
        let asked = [
            ("verb", "GetRecord"),
            ("identifier", identifier.as_str()),
            ("metadataPrefix", "oai_dc"),
        ];
        get(&app, &asked)
    };
    let batch = bin::merge(&store, absorbed, kept);
    let gone = get_one(absorbed);
    assert!(gone.contains("<header status=\"deleted\">"), "{gone}");
    assert!(!gone.contains("<metadata>"));
    let stays = get_one(kept);
    assert!(stays.contains("<metadata>") && !stays.contains("2001-01-01"));

    connection.execute(long_ago, []).unwrap();
    bin::unmerge(&store, batch);
    for id in [kept, absorbed] {
        let back = get_one(id);
        assert!(back.contains("<metadata>"), "{back}");
        assert!(!back.contains("2001-01-01"), "{back}");
    }
}

/// BIBFRAME goes out as the catalog holds it, without the Items and without a link to a
/// record the public does not see (oai-pmh.md, item 16a).
#[test]
fn bibframe_goes_out_without_what_the_public_does_not_see() {
    let (dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 1000);
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let four: Vec<i64> = connection
        .prepare(
            "SELECT id FROM instances WHERE id IN (SELECT instance_id FROM items)
             ORDER BY id LIMIT 4",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let [host, shown, hidden, lonely] = [four[0], four[1], four[2], four[3]];
    for part in [shown, hidden] {
        connection
            .execute(
                "INSERT INTO instance_hosts (part_id, entry, host_id) VALUES (?1, 90, ?2)",
                [part, host],
            )
            .unwrap();
    }
    hide(&store, InstanceId(hidden));
    let iri = |id: i64| format!("\"https://biblioteca.example/bibframe/instances/{id}\"");
    let get_one = |id: i64| {
        let identifier = format!("biblioteca.example:{id}");
        let asked = [
            ("verb", "GetRecord"),
            ("identifier", identifier.as_str()),
            ("metadataPrefix", "bibframe"),
        ];
        get(&app, &asked)
    };

    let record = get_one(host);
    assert!(record.contains("<metadata><rdf:RDF"), "{record}");
    assert!(record.contains("</rdf:RDF></metadata>"));
    assert_eq!(record.matches("<?xml").count(), 1);
    assert!(record.contains(
        "xsi:schemaLocation=\"http://www.w3.org/1999/02/22-rdf-syntax-ns# \
         http://www.openarchives.org/OAI/2.0/rdf.xsd\""
    ));
    assert!(record.contains(&format!("rdf:about={}", iri(host))));
    assert!(record.contains("<bf:mainTitle>"));
    assert!(record.contains(&format!("<bf:hasPart rdf:resource={}", iri(shown))));
    assert!(!record.contains(&iri(hidden)), "{record}");

    // No Item, though the staff's export of the same record has them.
    let staff = elzevir_app::rdf::export_rdf(
        &*store,
        InstanceId(host),
        elzevir_app::rdf::RdfFormat::RdfXml,
        &settings(1).resources,
    )
    .unwrap()
    .unwrap();
    assert!(staff.contains("<bf:Item ") && staff.contains(&iri(hidden)));
    assert!(!record.contains("bf:Item") && !record.contains("bf:hasItem"));

    let gone = get_one(hidden);
    assert!(gone.contains("<header status=\"deleted\">"), "{gone}");
    assert!(!gone.contains("rdf:RDF"));

    // A record with no Item at all is a record like the others.
    connection
        .execute("DELETE FROM items WHERE instance_id = ?1", [lonely])
        .unwrap();
    assert!(get_one(lonely).contains(&format!("rdf:about={}", iri(lonely))));

    // The whole harvest: everything visible, in one document per record.
    let all = get(
        &app,
        &[("verb", "ListRecords"), ("metadataPrefix", "bibframe")],
    );
    assert_eq!(all.matches("<rdf:RDF").count(), 199);
    assert_eq!(all.matches("status=\"deleted\"").count(), 1);
}

#[test]
fn identifiers_follow_the_dates_asked_for() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 1000);

    let all = get(
        &app,
        &[
            ("verb", "ListIdentifiers"),
            ("metadataPrefix", "marcxml"),
            ("from", "2000-01-01"),
            ("until", "2999-12-31"),
        ],
    );
    assert_eq!(all.matches("<header>").count(), 200);
    assert!(!all.contains("<resumptionToken"));
    assert!(!all.contains("<metadata>"));

    for (name, day) in [("from", "2999-01-01"), ("until", "2000-01-01")] {
        let none = get(
            &app,
            &[
                ("verb", "ListIdentifiers"),
                ("metadataPrefix", "oai_dc"),
                (name, day),
            ],
        );
        assert!(none.contains("<error code=\"noRecordsMatch\">"), "{name}");
    }
}

#[test]
fn bad_requests_get_the_protocol_errors() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let (app, events) = app(&store, empty_index(), 50);

    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[("verb", "Harvest")], "badVerb"),
        (&[], "badVerb"),
        (&[("verb", "Identify"), ("verb", "Identify")], "badVerb"),
        (&[("verb", "Identify"), ("extra", "1")], "badArgument"),
        (&[("verb", "ListRecords")], "badArgument"),
        (
            &[("verb", "ListRecords"), ("metadataPrefix", "mods")],
            "cannotDisseminateFormat",
        ),
        (
            &[
                ("verb", "ListRecords"),
                ("metadataPrefix", "oai_dc"),
                ("from", "2020-01-01"),
                ("until", "2020-01-01T00:00:00Z"),
            ],
            "badArgument",
        ),
        (
            &[("verb", "ListRecords"), ("resumptionToken", "nonsense")],
            "badResumptionToken",
        ),
        (
            &[
                ("verb", "ListRecords"),
                ("resumptionToken", "oai_dc/0////1"),
                ("metadataPrefix", "oai_dc"),
            ],
            "badArgument",
        ),
        (&[("verb", "ListSets")], "noSetHierarchy"),
    ];
    for (arguments, code) in cases {
        let body = get(&app, arguments);
        assert!(
            body.contains(&format!("<error code=\"{code}\">")),
            "{arguments:?}: {body}"
        );
    }
    // Arguments echo only when the request was valid enough.
    let bad_verb = get(&app, &[("verb", "Harvest")]);
    assert!(bad_verb.contains("<request>https://biblioteca.example/oai</request>"));
    assert_eq!(events.lock().unwrap().len(), cases.len() + 1);

    // POST carries the same arguments as a form.
    let (status, _, body) = send(
        &app,
        Request::post("/oai")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("verb=Identify"))
            .unwrap(),
    );
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<Identify>"));
}

#[test]
fn without_the_oai_section_there_is_no_repository() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let app = router(state(&store, empty_index()));
    let (status, _, _) = send(
        &app,
        Request::get("/oai?verb=Identify")
            .body(Body::empty())
            .unwrap(),
    );
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn a_change_moves_the_datestamp() {
    use elzevir_app::oai::OaiCatalog;
    let (_dir, store) = imported();
    let instance = first_instance(&store);
    let before = store.header(instance).unwrap().unwrap();
    assert!(!before.deleted);
    hide(&store, instance);
    let after = store.header(instance).unwrap().unwrap();
    assert!(after.deleted);
    assert!(after.datestamp >= before.datestamp);
    assert_eq!(store.earliest().unwrap().unwrap().as_str().len(), 20);
}

/// Two copies of one record, one of them hidden from the public by a rule; the other has
/// what only the staff may read.
fn copies(store: &ElzevirStore, instance: InstanceId) {
    use elzevir_app::catalog::{ItemData, NewItem};
    use elzevir_app::codes::{CodeTable, NamedCode};
    use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, RuleStatus};
    use elzevir_domain::catalog::Money;

    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    for (table, name) in [
        (CodeTable::Branch, "Unidade do Cais"),
        (CodeTable::ItemType, "Livros"),
    ] {
        submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            },
        ])));
    }
    for (barcode, lost) in [("CAIS-1", 0), ("CAIS-2", 1)] {
        let mut item = ItemData::new("Unidade do Cais", "Livros");
        item.barcode = Some(barcode.to_owned());
        item.call_number = Some("869.1 F225".to_owned());
        item.price = Some(Money(4321));
        item.replacement_price = Some(Money(8765));
        item.notes.staff = Some("Doado por pessoa sigilosa".to_owned());
        item.notes.public = Some("Com encarte".to_owned());
        item.status.lost = lost;
        submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem { instance, item },
        ))));
    }
    submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
        rules: vec![ItemRule::Status {
            status: RuleStatus::Lost,
            number: None,
        }],
        hide_emptied_records: None,
        exempt_categories: Vec::new(),
        row_version: 1,
    }));
}

fn choose_items(store: &ElzevirStore, on: bool) {
    use elzevir_app::catalog_settings::{
        CatalogChoice, CatalogSettingsCommand, CatalogSettingsStore,
    };
    let command = CatalogSettingsCommand::Choose {
        choice: CatalogChoice::HarvestItems(on),
        row_version: store.catalog_settings().unwrap().row_version,
    };
    store
        .submit(WriteCommand::CatalogSettings(command))
        .unwrap()
        .wait()
        .unwrap();
}

/// The library's choice (oai-pmh.md, item 15a): each Item the public sees goes out, with
/// what helps to find it and nothing that is the staff's.
#[test]
fn the_items_go_out_only_when_the_library_chooses_it() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let (app, _) = app(&store, empty_index(), 50);
    let instance = first_instance(&store);
    copies(&store, instance);
    let identifier = format!("biblioteca.example:{}", instance.0);
    let sent = |format| {
        let asked = [
            ("verb", "GetRecord"),
            ("identifier", identifier.as_str()),
            ("metadataPrefix", format),
        ];
        get(&app, &asked)
    };
    let formats = ["oai_dc", "marc21", "marcxml", "bibframe"];
    let before = formats.map(sent);
    for answer in &before {
        assert!(!answer.contains("CAIS-1"), "{answer}");
    }

    choose_items(&store, true);
    for format in formats {
        let answer = sent(format);
        assert_eq!(answer.contains("CAIS-1"), format != "oai_dc", "{answer}");
        for kept in ["CAIS-2", "sigilosa", "43.21", "87.65"] {
            assert!(!answer.contains(kept), "{format}, {kept}: {answer}");
        }
        if format != "oai_dc" {
            for part in ["869.1 F225", "Com encarte", "Unidade do Cais"] {
                assert!(answer.contains(part), "{format}, {part}: {answer}");
            }
        }
    }
    choose_items(&store, false);
    for (format, before) in formats.into_iter().zip(before) {
        let metadata = |answer: &str| answer.split_once("<metadata>").unwrap().1.to_owned();
        assert_eq!(metadata(&sent(format)), metadata(&before), "{format}");
    }
}

/// While the Items go out, what changes them changes the record (item 15b).
#[test]
fn the_datestamp_follows_the_items_only_while_they_go_out() {
    use elzevir_app::oai::{OaiCatalog, OaiSetEditor};
    const OLD: &str = "2001-01-01T00:00:00Z";
    let (dir, store) = imported();
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let instance = first_instance(&store);
    copies(&store, instance);
    // The rules move the date by themselves, whatever the choice.
    connection
        .execute_batch("DELETE FROM opac_item_rules")
        .unwrap();
    let run = |sql: &str| connection.execute(sql, []).unwrap();
    let age = || {
        run(&format!(
            "UPDATE instance_datestamps SET changed_at = '{OLD}'"
        ))
    };
    let moved = || store.header(instance).unwrap().unwrap().datestamp.as_str() != OLD;
    let old = || -> i64 {
        connection
            .query_row(
                "SELECT count(*) FROM instance_datestamps WHERE changed_at = ?1",
                [OLD],
                |row| row.get(0),
            )
            .unwrap()
    };
    let with_items: i64 = connection
        .query_row("SELECT count(DISTINCT instance_id) FROM items", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        store.records_with_items().unwrap(),
        u64::try_from(with_items).unwrap()
    );

    let all = i64::try_from(age()).unwrap();
    run("UPDATE items SET damaged = 1 WHERE barcode = 'CAIS-1'");
    assert!(!moved());

    // Turning it on reaches the records with Items and no other; saving it again, none.
    choose_items(&store, true);
    assert!(moved());
    assert_eq!(old(), all - with_items);
    age();
    choose_items(&store, true);
    assert_eq!(old(), all);

    run("UPDATE items SET last_seen = '2026-12-25', damaged = 1 WHERE barcode = 'CAIS-1'");
    assert!(!moved());
    run("UPDATE items SET damaged = 0 WHERE barcode = 'CAIS-1'");
    assert!(moved());
    assert_eq!(old(), all - 1);
    age();
    choose_items(&store, false);
    assert_eq!(old(), all - with_items);
}
