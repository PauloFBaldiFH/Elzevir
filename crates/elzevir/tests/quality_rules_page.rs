// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what the library expects of a record, through the running server
//! (docs/specs/catalog/quality-rules.md, items 11 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewRecord, RecordItems};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::quality_rules::QualityRulesStore;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::statement::Description;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/admin/qualidade";
const PASSWORD: &str = "synthetic-password";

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

/// Two fictional records, one of them with a date.
fn library(data: &Path) {
    let store = open(data);
    for (login, permission) in [
        ("chefe", Permission::CatalogPolicy),
        ("catalogo", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
    }
    for (title, date) in [("O farol de vidro", Some("1998")), ("Cartas do cais", None)] {
        submit(
            &store,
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
                    date: date.map(str::to_owned),
                    ..NewInstance::default()
                },
            }))),
        );
    }
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn new(address: SocketAddr) -> Self {
        let (session, csrf) = sign_in(address, "chefe", PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

    fn get(&self, path: &str) -> String {
        request(self.address, "GET", path, &self.session, "")
    }

    fn post(&self, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", PAGE, &headers, &body)
    }
}

/// The input of `value`, up to the end of its line.
fn mark<'a>(page: &'a str, value: &str) -> &'a str {
    let (_, rest) = page
        .split_once(&format!("value=\"{value}\""))
        .unwrap_or_else(|| panic!("{value}: {page}"));
    rest.lines().next().unwrap()
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

const DATE: &str = "instancia:provisionActivity.date";

#[test]
fn a_rule_says_how_many_records_miss_it_before_it_is_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);

    let page = desk.get(PAGE);
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("Nothing is expected of a record yet."));
    assert!(page.contains("data-unsaved=\"false\""));
    // Each property under its entity, by the name the form gives it, and none marked.
    for (value, name) in [
        ("obra:subject", "> Subject"),
        (DATE, "> Date of publication<"),
        ("instancia:extent", "> Extent<"),
        ("exemplar:shelfMark", "> Shelf mark<"),
    ] {
        let line = mark(&page, value);
        assert!(line.contains(name), "{value}: {line}");
        assert!(!line.contains("checked") && !line.contains('·'), "{line}");
    }
    assert!(!page.contains("value=\"obra:title\""), "always there");
    assert!(!page.contains("rule-group\" open"), "nothing is marked");

    // The preview counts, writes nothing and keeps the marks.
    let marks = "regra=instancia%3AprovisionActivity.date&regra=obra%3Asubject";
    let preview = desk.post(&format!("row_version=1&{marks}&acao=previa"));
    assert!(has_status(&preview, 200), "{preview}");
    assert!(
        preview
            .contains("Preview, not saved: with the marks below, 2 records of 2 are incomplete."),
        "{preview}"
    );
    assert!(mark(&preview, DATE).contains("checked"));
    assert!(mark(&preview, DATE).contains("· 1 record lacks it<"));
    assert!(mark(&preview, "obra:subject").contains("· 2 records lack it<"));
    assert!(preview.contains("data-unsaved=\"true\""));
    assert!(preview.contains("rule-group\" open"));
    let none = desk.post("row_version=1&acao=previa");
    assert!(none.contains("no record of 2 is incomplete."), "{none}");
    assert!(desk.get(PAGE).contains("Nothing is expected"));

    let saved = desk.post(&format!(
        "row_version=1&regra={}&acao=salvar",
        "instancia%3AprovisionActivity.date"
    ));
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(&format!("{PAGE}?feito=salvo"));
    assert!(page.contains("Rules saved. They are in force now."));
    assert!(page.contains("1 record is incomplete now."), "{page}");
    assert!(mark(&page, DATE).contains("· 1 record lacks it<"));
    assert!(!page.contains("still being read"));

    // Someone else saved meanwhile: nothing is written, and the marks stay.
    let stale = desk.post("row_version=1&regra=obra%3Asubject&acao=salvar");
    assert!(has_status(&stale, 422), "{stale}");
    assert!(stale.contains("someone changed these rules meanwhile"));
    assert!(mark(&stale, "obra:subject").contains("checked"));
    assert!(!mark(&stale, DATE).contains("checked"));
    assert!(stale.contains("name=\"row_version\" value=\"2\""));

    let saved = desk.post("row_version=2&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let history = desk.get(&format!("{PAGE}/historico"));
    for line in [
        "Rules saved: every record is expected to have 1 property.",
        "Rules saved: nothing is expected of a record.",
        "2 entries",
        "chefe",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn what_takes_no_rule_and_who_may_not_change_them_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let desk = Desk::new(address);
    for body in [
        "row_version=1&regra=obra%3Atitle&acao=salvar",
        "row_version=1&regra=obra%3Aextent&acao=salvar",
        "row_version=1&regra=hub%3Atitle&acao=salvar",
        "row_version=1&regra=subject&acao=salvar",
        "row_version=x&acao=salvar",
        "row_version=1&outro=1&acao=salvar",
    ] {
        let answer = desk.post(body);
        assert!(has_status(&answer, 400), "{body}: {answer}");
    }
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        desk.session
    );
    let forged = "csrf=other&row_version=1&regra=obra%3Asubject&acao=salvar";
    let forged = request(address, "POST", PAGE, &headers, forged);
    assert!(has_status(&forged, 403), "{forged}");

    // Who catalogs does not say what a record must have: the page that explains.
    let (session, _) = sign_in(address, "catalogo", PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let refused = request(address, "GET", PAGE, &headers, "");
    assert!(has_status(&refused, 403), "{refused}");
    assert!(refused.contains("Catalog policy"), "{refused}");
    assert!(has_status(&request(address, "GET", PAGE, "", ""), 303));
    drop(server);

    let store = open(data.path());
    let rules = store.quality_rules().unwrap();
    assert!(rules.rules.is_empty() && rules.row_version == 1);
    store.shutdown().unwrap();
}

#[test]
fn the_server_reads_the_rest_of_a_large_catalog_by_itself() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let raw = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    raw.execute(
        "WITH RECURSIVE n (id) AS (SELECT 1000 UNION ALL SELECT id + 1 FROM n WHERE id < 12999)
         INSERT INTO instances (id, work_id, title) SELECT id, 1, 'Volume ' || id FROM n",
        [],
    )
    .unwrap();
    drop(raw);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address);
    let saved = desk.post("row_version=1&regra=instancia%3Aextent&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        let page = desk.get(PAGE);
        if !page.contains("still being read") {
            assert!(page.contains("12002 records are incomplete now."), "{page}");
            break;
        }
        assert!(Instant::now() < limit, "never read whole: {page}");
        std::thread::sleep(Duration::from_millis(200));
    }
}
