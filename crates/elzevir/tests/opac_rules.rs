// SPDX-License-Identifier: GPL-3.0-or-later
//! What a rule hides leaves every public address of the running server
//! (docs/specs/catalog/opac-visibility.md, items 8 to 16; evolution roadmap item W3-16).
//! The addresses are the ones the web crate declares, so a new public route is probed
//! without being added here. The same walk without the rule finds what is looked for, so
//! an empty answer is not taken for a hidden one.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance, NewItem,
    NewRecord, RecordItems,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::covers::{CoverCommand, CoverSource, prepare};
use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, OpacRulesStore, RuleStatus};
use elzevir_app::record_lists::{LibraryListChange, LibraryListCommand, LibraryListOutput};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_domain::statement::Description;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;
use running_server::{request, routed_addresses, start};

/// The record whose only copy the rule hides: its title is on no page of the public's.
const EMPTIED: &str = "Memorial do farol secreto";
/// The record that keeps one copy the public sees.
const MIXED: &str = "Anais da enseada clara";
/// What the hidden copies alone say, and the title of the record left without copies.
const HIDDEN: [&str; 7] = [
    EMPTIED,
    "OCULTO-1",
    "OCULTO-2",
    "OCU 1",
    "OCU 2",
    "TOMBO-OCULTO",
    "nota do exemplar oculto",
];

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn record(store: &ElzevirStore, title: &str) -> InstanceId {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
            work_description: Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    instance
}

/// A copy; a `hidden` one differs from the others in everything a rule reads.
fn copy(
    store: &ElzevirStore,
    instance: InstanceId,
    barcode: &str,
    call_number: &str,
    hidden: bool,
) {
    let branch = if hidden { "Anexo" } else { "Central" };
    let item = ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some(barcode.to_owned()),
        inventory_number: hidden.then(|| "TOMBO-OCULTO".to_owned()),
        home_branch: branch.to_owned(),
        holding_branch: branch.to_owned(),
        item_type: if hidden { "Obras raras" } else { "Livros" }.to_owned(),
        call_number: Some(call_number.to_owned()),
        location: hidden.then(|| "Cofre".to_owned()),
        collection: hidden.then(|| "Reserva".to_owned()),
        price: None,
        replacement_price: None,
        copy_number: None,
        status: if hidden {
            ItemStatus {
                not_for_loan: 5,
                damaged: 2,
                lost: 1,
                withdrawn: 3,
                restricted: 4,
            }
        } else {
            ItemStatus::default()
        },
        acquired_on: None,
        notes: ItemNotes {
            public: hidden.then(|| "nota do exemplar oculto".to_owned()),
            ..ItemNotes::default()
        },
    };
    let added = NewItem { instance, item };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(added))),
    );
}

/// The two records, a cover for each, and a published list that holds both.
fn library(data: &Path) {
    std::fs::write(
        data.join("elzevir.toml"),
        "[oai]\nenabled = true\nrepository_identifier = \"biblioteca.example\"\n\
         base_url = \"https://biblioteca.example/oai\"\nrepository_name = \"Exemplo\"\n\
         admin_email = [\"admin@biblioteca.example\"]\n\
         [sru]\nenabled = true\nbase_url = \"https://biblioteca.example/sru\"\ntitle = \"Exemplo\"\n",
    )
    .unwrap();
    let store = open(data);
    for (table, name) in [
        (CodeTable::Branch, "Central"),
        (CodeTable::Branch, "Anexo"),
        (CodeTable::ItemType, "Livros"),
        (CodeTable::ItemType, "Obras raras"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let emptied = record(&store, EMPTIED);
    let mixed = record(&store, MIXED);
    assert_eq!((emptied.0, mixed.0), (1, 2), "the walk asks for 1 and 2");
    copy(&store, emptied, "OCULTO-1", "OCU 1", true);
    copy(&store, mixed, "OCULTO-2", "OCU 2", true);
    copy(&store, mixed, "VISIVEL-2", "VIS 2", false);
    let mut png = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(90, 140, Rgb([120, 40, 70])))
        .write_with_encoder(PngEncoder::new(&mut png))
        .unwrap();
    let at = Timestamp::from_second(1_800_000_000).unwrap();
    for instance in [emptied, mixed] {
        submit(
            &store,
            WriteCommand::Cover(CoverCommand::Add {
                instance,
                cover: Box::new(prepare(&png).unwrap()),
                source: CoverSource::Local,
                first: true,
                author: None,
                at,
            }),
        );
    }
    let list = |change| {
        submit(
            &store,
            WriteCommand::LibraryLists(LibraryListCommand { change, at }),
        )
    };
    let created = list(LibraryListChange::Create {
        name: ListName::parse("Novidades do farol").unwrap(),
        sort: ListSort::Title,
        instances: vec![emptied, mixed],
    });
    let WriteOutput::LibraryLists(LibraryListOutput::Saved(id)) = created else {
        panic!("no list: {created:?}");
    };
    list(LibraryListChange::Publish {
        list: id,
        published: true,
    });
    store.shutdown().unwrap();
}

/// Every public address, for each of the two records, asked in each way the public asks.
fn public_requests() -> BTreeSet<String> {
    const ASKED: [&str; 12] = [
        "",
        "?q=memorial",
        "?q=anais",
        "?q=farol&sort=title",
        "?format=ris",
        "?format=bibtex",
        "?format=mods",
        "?format=dc",
        "?campo=titulo&de=memorial",
        "?verb=ListRecords&metadataPrefix=marcxml",
        "?verb=ListRecords&metadataPrefix=oai_dc",
        "?version=1.1&operation=searchRetrieve&query=farol&recordSchema=marcxml",
    ];
    let private = ["/equipe", "/conta", "/api/v1/patron"];
    let mut asked = BTreeSet::new();
    for address in routed_addresses() {
        if private.iter().any(|area| address.starts_with(area)) {
            continue;
        }
        for path in [address.clone(), address.replace("/1", "/2")] {
            for query in ASKED {
                asked.insert(format!("{path}{query}"));
            }
        }
    }
    for id in [1, 2] {
        for prefix in ["marcxml", "oai_dc"] {
            asked.insert(format!(
                "/oai?verb=GetRecord&metadataPrefix={prefix}&identifier=biblioteca.example:{id}"
            ));
        }
    }
    asked.insert(
        "/sru?version=1.1&operation=searchRetrieve&query=enseada&recordSchema=marcxml".to_owned(),
    );
    asked
}

/// The addresses that answer with something of [`HIDDEN`], each with the first text said.
fn leaks(address: SocketAddr, asked: &BTreeSet<String>) -> BTreeMap<String, &'static str> {
    asked
        .iter()
        .filter_map(|path| {
            let answer = request(address, "GET", path, "", "");
            let said = HIDDEN.into_iter().find(|text| answer.contains(text))?;
            Some((path.clone(), said))
        })
        .collect()
}

/// The records the public's search finds for `text`.
fn found(address: SocketAddr, text: &str) -> usize {
    request(address, "GET", &format!("/api/v1/search?q={text}"), "", "")
        .matches("\"instance\":")
        .count()
}

/// Waits for the indexer: the record that keeps a copy is found by `barcode`.
fn indexed(address: SocketAddr, barcode: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while found(address, barcode) == 0 {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn save_rules(data: &Path, rules: Vec<ItemRule>) {
    let store = open(data);
    let row_version = store.opac_rules().unwrap().row_version;
    submit(
        &store,
        WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules,
            hide_emptied_records: None,
            row_version,
        }),
    );
    store.shutdown().unwrap();
}

/// One rule for each thing a rule reads, each true of the hidden copies alone.
fn every_criterion(data: &Path) -> Vec<ItemRule> {
    let store = open(data);
    let hidden = store.items(InstanceId(1)).unwrap().remove(0);
    store.shutdown().unwrap();
    let status = |status, number| ItemRule::Status { status, number };
    vec![
        status(RuleStatus::Lost, None),
        status(RuleStatus::Damaged, Some(2)),
        status(RuleStatus::Withdrawn, None),
        status(RuleStatus::NotForLoan, Some(5)),
        status(RuleStatus::Restricted, None),
        ItemRule::HomeBranch(hidden.home_branch),
        ItemRule::HoldingBranch(hidden.holding_branch),
        ItemRule::Sublocation(hidden.location.unwrap()),
        ItemRule::Collection(hidden.collection.unwrap()),
        ItemRule::Policy(hidden.policy),
    ]
}

/// The answer to a cover's address, which carries no text to look for.
fn cover(address: SocketAddr, id: i64) -> String {
    request(address, "GET", &format!("/capa/{id}"), "", "")
}

/// Walks the public addresses with `rule` in force, first as the server starts, whatever
/// the indexer has done, and again once it has caught up.
fn hides(data: &Path, rule: ItemRule, asked: &BTreeSet<String>) {
    save_rules(data, vec![rule]);
    let (_server, address) = start(data);
    assert_eq!(leaks(address, asked), BTreeMap::new(), "{rule:?}, pending");
    indexed(address, "VISIVEL-2");
    assert_eq!(leaks(address, asked), BTreeMap::new(), "{rule:?}, indexed");
    for barcode in ["OCULTO-1", "OCULTO-2"] {
        assert_eq!(found(address, barcode), 0, "{rule:?}, {barcode}");
    }
    // The record that keeps a copy is still there, with that copy alone.
    let page = request(address, "GET", "/record/2", "", "");
    assert!(page.contains(MIXED) && page.contains("VIS 2"), "{page}");
    assert!(cover(address, 1).starts_with("HTTP/1.0 404 "));
    assert!(cover(address, 2).starts_with("HTTP/1.0 200 "));
    // The harvester learns that the record left.
    let harvested = request(
        address,
        "GET",
        "/oai?verb=ListRecords&metadataPrefix=oai_dc",
        "",
        "",
    );
    assert!(harvested.contains("status=\"deleted\""), "{harvested}");
}

#[test]
fn no_public_address_says_what_a_rule_hides() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let asked = public_requests();

    // Without the rule, the walk finds it: on the pages, the API, the lists, the exports
    // and the harvesting protocols.
    let (server, address) = start(data.path());
    indexed(address, "VISIVEL-2");
    let open_catalog = leaks(address, &asked);
    for known in [
        "/",
        "/record/1",
        "/record/2",
        "/search?q=memorial",
        "/api/v1/search?q=memorial",
        "/api/v1/instances/1",
        "/api/v1/instances/2",
        "/listas/1",
        "/record/1/export?format=ris",
        "/oai?verb=ListRecords&metadataPrefix=marcxml",
        "/sru?version=1.1&operation=searchRetrieve&query=farol&recordSchema=marcxml",
        "/sru?version=1.1&operation=searchRetrieve&query=enseada&recordSchema=marcxml",
    ] {
        assert!(
            open_catalog.contains_key(known),
            "{known} in {open_catalog:#?}"
        );
    }
    assert!(cover(address, 1).starts_with("HTTP/1.0 200 "));
    assert_eq!(found(address, "OCULTO-2"), 1);
    drop(server);

    let rules = every_criterion(data.path());
    // Each lane has its own library, so that the servers run side by side.
    std::thread::scope(|scope| {
        for rules in rules.chunks(4) {
            let asked = &asked;
            scope.spawn(move || {
                let data = tempfile::tempdir().unwrap();
                library(data.path());
                for (turn, rule) in rules.iter().enumerate() {
                    // The index of the turn before holds what this rule hides again.
                    if turn > 0 {
                        save_rules(data.path(), Vec::new());
                        let (_server, address) = start(data.path());
                        indexed(address, "OCULTO-2");
                    }
                    hides(data.path(), *rule, asked);
                }
            });
        }
    });
}
