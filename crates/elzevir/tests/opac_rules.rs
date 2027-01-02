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

mod branch_portal;
mod closed_catalog;
mod public_copy;
mod restricted_pages;
mod running_server;

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, ItemData,
    ItemNotes, ItemStatus, NewInstance, NewItem, NewNote, NewRecord, NoteVisibility, RecordItems,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::covers::{CoverCommand, CoverSource, prepare};
use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, OpacRulesStore, RuleStatus};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::record_lists::{LibraryListChange, LibraryListCommand, LibraryListOutput};
use elzevir_app::staff::hash_password;
use elzevir_domain::catalog::{InstanceId, Money, NoteKind};
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_domain::statement::{Description, Resource, Statement, Value};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};
use jiff::Timestamp;
use running_server::{between, header, request, routed_addresses, start};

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
/// What only the staff may read of the copy the public sees (item 11a).
const STAFFS: [&str; 5] = ["recado da equipe", "43.21", "43,21", "87.65", "87,65"];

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
        price: (!hidden).then_some(Money(4321)),
        replacement_price: (!hidden).then_some(Money(8765)),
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
            staff: (!hidden).then(|| "recado da equipe".to_owned()),
            parts: None,
        },
        origin: elzevir_app::catalog::ItemOrigin::default(),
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
    // A course that asks for both, in the edition and in any edition; the record nobody
    // sees goes by the name the course gives it.
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    database
        .execute_batch(
            "INSERT INTO module_settings (module, is_on, row_version)
                 VALUES ('course_reserves', 1, 1)
                 ON CONFLICT (module) DO UPDATE SET is_on = 1;
             INSERT INTO courses (id, name) VALUES (1, 'Leituras fictícias');
             INSERT INTO course_offerings (id, course_id, first_day) VALUES (1, 1, '2026-01-01');
             INSERT INTO course_entries
                 (offering_id, position, instance_id, work_id, title, had_record)
                 SELECT 1, 2 * id, id, NULL, 'Pedido ' || id, 1 FROM instances
                 UNION ALL
                 SELECT 1, 2 * id + 1, NULL, work_id, 'Qualquer ' || id, 1 FROM instances;",
        )
        .unwrap();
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
fn leaks(
    address: SocketAddr,
    session: &str,
    asked: &BTreeSet<String>,
) -> BTreeMap<String, &'static str> {
    said(address, session, asked, &HIDDEN)
}

/// The addresses that answer with one of `texts`, each with the first one said.
fn said(
    address: SocketAddr,
    session: &str,
    asked: &BTreeSet<String>,
    texts: &[&'static str],
) -> BTreeMap<String, &'static str> {
    asked
        .iter()
        .filter_map(|path| {
            let answer = request(address, "GET", path, session, "");
            let found = texts.iter().find(|text| answer.contains(**text))?;
            Some((path.clone(), *found))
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
    save(data, rules, Vec::new());
}

fn save(data: &Path, rules: Vec<ItemRule>, exempt_categories: Vec<PatronCategoryId>) {
    let store = open(data);
    let row_version = store.opac_rules().unwrap().row_version;
    submit(
        &store,
        WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules,
            hide_emptied_records: None,
            exempt_categories,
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
        ItemRule::HoldingBranch(hidden.home_branch),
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
    assert_eq!(
        leaks(address, "", asked),
        BTreeMap::new(),
        "{rule:?}, pending"
    );
    indexed(address, "VISIVEL-2");
    assert_eq!(
        leaks(address, "", asked),
        BTreeMap::new(),
        "{rule:?}, indexed"
    );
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
    let open_catalog = leaks(address, "", &asked);
    for known in [
        "/",
        "/record/1",
        "/record/2",
        "/search?q=memorial",
        "/search/sugestoes?q=memorial",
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
    // What is the staff's in a copy the public sees is nowhere, rule or no rule.
    assert_eq!(said(address, "", &asked, &STAFFS), BTreeMap::new());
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

/// A patron of a category of their own, who signs in to the OPAC with `card`.
fn patron(store: &ElzevirStore, card: &str) -> PatronCategoryId {
    let change = CategoryChange::Create {
        name: format!("Categoria {card}"),
        enrolment: Enrolment::Until(jiff::civil::date(2099, 12, 31)),
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(change)),
    ) else {
        panic!("no category");
    };
    let fields = PatronFields {
        cardnumber: card.to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some("Ana".to_owned()),
        preferred_name: None,
        cpf: None,
        external_id: None,
        date_of_birth: None,
        email: None,
        second_email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: store.codes().unwrap().branches.first().unwrap().id,
        category,
        enrolled: jiff::civil::date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(fields))),
    ) else {
        panic!("no patron");
    };
    submit(
        store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    category
}

/// Saves `values` as the switch from Koha does.
fn choose(store: &ElzevirStore, values: Vec<(ChoiceKey, ChoiceValue)>) {
    let values = values
        .into_iter()
        .map(|(choice, value)| (Choice(choice), value))
        .collect();
    submit(
        store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values }),
    );
}

/// The `Cookie:` line of the patron of `card`, signed in to the OPAC.
fn signed_in(address: SocketAddr, card: &str) -> String {
    let session = |response: &str, name: &str| -> String {
        let cookie = format!("{name}=");
        let line = response
            .lines()
            .filter_map(|line| line.split_once(": "))
            .find(|(header, value)| {
                header.eq_ignore_ascii_case("set-cookie") && value.starts_with(&cookie)
            });
        let (value, _) = line.unwrap().1.split_once(';').unwrap();
        value.to_owned()
    };
    let form = request(address, "GET", "/conta/entrar", "", "");
    let headers = format!(
        "Cookie: {}\r\nContent-Type: application/x-www-form-urlencoded\r\n",
        session(&form, "elzevir_patron_csrf")
    );
    let token = between(&form, "name=\"csrf\" value=\"", '"');
    let body = format!("csrf={token}&card={card}&password=leitura-segura");
    let signed = request(address, "POST", "/conta/entrar", &headers, &body);
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!("Cookie: {}\r\n", session(&signed, "elzevir_patron"))
}

#[test]
fn a_patron_of_an_exempt_category_sees_what_the_rules_hide_and_nobody_else_does() {
    // docs/specs/catalog/opac-visibility.md, items 26 to 28.
    const FLAGGED: &str = "Dossiê retirado do farol";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    let (exempt, _) = (patron(&store, "000001"), patron(&store, "000002"));
    // Hidden by its own flag, with a copy the rule hides too: no category sees it.
    let flagged = record(&store, FLAGGED);
    copy(&store, flagged, "RETIRADO-3", "RET 3", true);
    let row_version = store.instance(flagged).unwrap().unwrap().version;
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: flagged,
            row_version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    store.shutdown().unwrap();
    let lost = ItemRule::Status {
        status: RuleStatus::Lost,
        number: None,
    };
    save(data.path(), vec![lost], vec![exempt]);

    let (_server, address) = start(data.path());
    let (insider, other) = (signed_in(address, "000001"), signed_in(address, "000002"));
    let asked = public_requests();
    // The pages an exempt patron opens come between the ones of everyone else, so that
    // nothing one of them renders or counts is served to the other.
    let exempt_view = || {
        let seen = leaks(address, &insider, &asked);
        for known in [
            "/record/1",
            "/record/2",
            "/record/1/export?format=ris",
            "/search?q=memorial",
            "/search/sugestoes?q=memorial",
        ] {
            assert!(seen.contains_key(known), "{known} in {seen:#?}");
        }
        // The home, the lists, the API and the protocols answer as to anyone.
        for path in seen.keys() {
            assert!(
                path.starts_with("/record/") || path.starts_with("/search"),
                "{path}"
            );
        }
        for path in [
            "/record/1",
            "/record/2",
            "/search?q=memorial",
            "/search/sugestoes?q=memorial",
            "/capa/1",
        ] {
            let answer = request(address, "GET", path, &insider, "");
            assert!(answer.starts_with("HTTP/1.0 200 "), "{path}: {answer}");
            assert_eq!(header(&answer, "cache-control"), Some("no-store"), "{path}");
        }
        let page = request(address, "GET", "/record/2", &insider, "");
        assert!(page.contains("OCU 2") && page.contains("VIS 2"), "{page}");
        // The counts of the search panel are of what this patron finds.
        let counted = request(address, "GET", "/search/contagem?q=memorial", &insider, "");
        let anyone = request(address, "GET", "/search/contagem?q=memorial", "", "");
        assert_ne!(
            counted.split_once("\r\n\r\n").unwrap().1,
            anyone.split_once("\r\n\r\n").unwrap().1
        );
    };
    for stage in ["pending", "indexed"] {
        if stage == "indexed" {
            indexed(address, "VISIVEL-2");
        }
        for session in ["", other.as_str()] {
            assert_eq!(leaks(address, session, &asked), BTreeMap::new(), "{stage}");
        }
        if stage == "indexed" {
            exempt_view();
            for session in ["", other.as_str()] {
                assert_eq!(leaks(address, session, &asked), BTreeMap::new(), "after");
            }
        }
        for session in ["", &insider, &other] {
            let page = request(address, "GET", "/record/3", session, "");
            assert!(page.starts_with("HTTP/1.0 404 "), "{stage}: {page}");
            for text in ["dossi%C3%AA", "RETIRADO-3"] {
                let found = request(address, "GET", &format!("/search?q={text}"), session, "");
                assert!(!found.contains(FLAGGED), "{stage}: {found}");
            }
        }
        for session in ["", &other] {
            let refused = request(address, "GET", "/capa/1", session, "");
            assert!(refused.starts_with("HTTP/1.0 404 "), "{stage}");
        }
    }
}

#[test]
fn a_computer_the_library_names_shows_the_records_hidden_by_their_own_flag() {
    // docs/specs/catalog/opac-visibility.md, item 31.
    const FLAGGED: &str = "Memorial retirado da vista";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    let flagged = record(&store, FLAGGED);
    copy(&store, flagged, "RETIRADO-3", "RET 3", true);
    copy(&store, flagged, "RETIRADO-4", "RET 4", false);
    let row_version = store.instance(flagged).unwrap().unwrap().version;
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: flagged,
            row_version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    let networks = |text: &str| {
        let value = ChoiceValue::Text(text.to_owned());
        vec![(ChoiceKey::HiddenRecordsNetworks, value)]
    };
    choose(&store, networks("127.0.0.0/8"));
    store.shutdown().unwrap();
    let lost = ItemRule::Status {
        status: RuleStatus::Lost,
        number: None,
    };
    save_rules(data.path(), vec![lost]);

    let asked = public_requests();
    let forwarded = "X-Forwarded-For: 127.0.0.1\r\n";
    {
        let (_server, address) = start(data.path());
        indexed(address, "VISIVEL-2");
        // Between two readings of everyone else, so that nothing rendered or counted for
        // that computer is served to another.
        for _ in 0..2 {
            assert_eq!(
                said(address, forwarded, &asked, &[FLAGGED]),
                BTreeMap::new()
            );
            let page = request(address, "GET", "/record/3", forwarded, "");
            assert!(page.starts_with("HTTP/1.0 404 "), "{page}");

            let seen = said(address, "", &asked, &[FLAGGED]);
            assert!(seen.contains_key("/search?q=memorial"), "{seen:#?}");
            // The home, the lists, the API and the protocols answer as to anyone.
            for path in seen.keys() {
                assert!(path.starts_with("/search"), "{path}");
            }
            for path in ["/record/3", "/search?q=RETIRADO-4", "/search?q=memorial"] {
                let answer = request(address, "GET", path, "", "");
                assert!(answer.starts_with("HTTP/1.0 200 "), "{path}: {answer}");
                assert_eq!(header(&answer, "cache-control"), Some("no-store"), "{path}");
                assert!(answer.contains(FLAGGED), "{path}: {answer}");
                assert!(!answer.contains("RET 3"), "{path}: {answer}");
            }
            // What the rules hide stays hidden there.
            assert_eq!(leaks(address, "", &asked), BTreeMap::new());
            let hidden_copy = request(address, "GET", "/search?q=RETIRADO-3", "", "");
            assert!(!hidden_copy.contains(FLAGGED), "{hidden_copy}");
        }
    }

    // Another network: the mark a visitor writes in the request says nothing.
    let store = open(data.path());
    choose(&store, networks("10.1.0.0/16"));
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let page = request(
        address,
        "GET",
        "/record/3",
        "X-Elzevir-Sees-Hidden: 1\r\n",
        "",
    );
    assert!(page.starts_with("HTTP/1.0 404 "), "{page}");
}

#[test]
fn the_kinds_of_note_the_library_marks_stay_with_the_staff() {
    // docs/specs/catalog/opac-visibility.md, item 30.
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    let instance = record(&store, "Tratado das notas");
    let note = |kind: &str, text: &str| Statement {
        property: "note".to_owned(),
        value: Value::Resource(Resource {
            class: "Note".to_owned(),
            label: Some(text.to_owned()),
            statements: vec![Statement {
                property: "noteType".to_owned(),
                value: Value::Literal {
                    text: kind.to_owned(),
                    language: None,
                },
            }],
        }),
    };
    let stored = store.instance(instance).unwrap().unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance,
            row_version: stored.version,
            changes: vec![
                InstanceChange::Notes(vec![NewNote {
                    visibility: Some(NoteVisibility::Public),
                    kind: NoteKind::General,
                    text: "Exemplar numerado a mao.".to_owned(),
                }]),
                InstanceChange::Statements {
                    property: "note".to_owned(),
                    statements: vec![
                        note("bibliography", "Inclui bibliografia ficticia."),
                        note("index", "Inclui indice ficticio."),
                        note("a type of its own", "Nota de tipo proprio."),
                    ],
                },
            ],
        }))),
    );
    store.shutdown().unwrap();
    let texts = |address, path: &str| {
        let answer = request(address, "GET", path, "", "");
        assert!(answer.starts_with("HTTP/1.0 200 "), "{path}: {answer}");
        [
            "Exemplar numerado",
            "Inclui bibliografia",
            "Inclui indice",
            "Nota de tipo proprio",
        ]
        .map(|text| answer.contains(text))
    };
    let (page, api) = ("/record/3", "/api/v1/instances/3");
    {
        let (_server, address) = start(data.path());
        assert_eq!(texts(address, page), [true; 4]);
        assert!(texts(address, api)[0]);
    }
    let store = open(data.path());
    let kinds = OptionSet::of(["general", "biblio"]).unwrap();
    choose(
        &store,
        vec![(ChoiceKey::HiddenNotes, ChoiceValue::OptionSet(kinds))],
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    assert_eq!(texts(address, page), [false, false, true, true]);
    assert!(!texts(address, api)[0]);
}
