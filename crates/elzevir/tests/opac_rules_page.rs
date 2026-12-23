// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of what the public does not see, through the running server
//! (docs/specs/catalog/opac-visibility.md, items 18 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, ItemStatus, NewInstance, NewItem, NewRecord,
    RecordItems,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::opac_rules::OpacRulesStore;
use elzevir_app::patrons::{CategoryChange, PatronCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_domain::statement::Description;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/admin/visibilidade";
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

/// Two fictional records: one with a lost copy and a sound one, one with a lost copy.
fn library(data: &Path) {
    let store = open(data);
    for (login, permission) in [
        ("chefe", Permission::CatalogPolicy),
        ("balcao", Permission::CirculationBackOffice),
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
    for (table, name) in [
        (CodeTable::Branch, "Central"),
        (CodeTable::ItemType, "Livros"),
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
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Pesquisa".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    for (title, copies) in [
        ("O farol de vidro", &[("F1", 1), ("F2", 0)][..]),
        ("Cartas do cais", &[("C1", 2)]),
    ] {
        let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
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
                    ..NewInstance::default()
                },
            }))),
        ) else {
            panic!("no record");
        };
        for (barcode, lost) in copies {
            let mut item = ItemData::new("Central", "Livros");
            item.barcode = Some((*barcode).to_owned());
            item.status = ItemStatus {
                lost: *lost,
                ..ItemStatus::default()
            };
            submit(
                &store,
                WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                    instance,
                    item,
                }))),
            );
        }
    }
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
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

    fn is_public(&self, record: i64) -> bool {
        let page = request(self.address, "GET", &format!("/record/{record}"), "", "");
        page.starts_with("HTTP/1.0 200 ")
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

#[test]
fn the_marks_are_previewed_saved_and_kept_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };

    let page = desk.get(PAGE);
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("No rule hides anything now."), "{page}");
    // Each mark with how many Items it matches: any number, and each number in use.
    for (value, count) in [
        ("lost", "· 2 items<"),
        ("lost:1", "· 1 item<"),
        ("lost:2", "· 1 item<"),
        ("damaged", "· no item<"),
        ("home_branch:1", "· 3 items<"),
        ("policy:1", "· 3 items<"),
    ] {
        let line = mark(&page, value);
        assert!(line.contains(count), "{value}: {line}");
        assert!(!line.contains("checked"), "{value}: {line}");
    }
    assert!(mark(&page, "sai").contains("checked"), "Koha's default");
    assert!(page.contains("data-unsaved=\"false\""));

    // A preview writes nothing and keeps the marks.
    let preview = desk.post("row_version=1&regra=lost&vazio=sai&acao=previa");
    assert!(has_status(&preview, 200), "{preview}");
    let said = "Preview, not saved: the rules marked below hide 2 items, and 1 record leaves the OPAC with them.";
    assert!(preview.contains(said), "{preview}");
    assert!(mark(&preview, "lost").contains("checked"));
    assert!(preview.contains("data-unsaved=\"true\""));
    assert!(desk.is_public(2) && desk.get(PAGE).contains("No rule hides anything now."));
    let stays = desk.post("row_version=1&regra=lost&vazio=fica&acao=previa");
    assert!(stays.contains("hide 2 items, and no record leaves the OPAC"));

    let saved = desk.post("row_version=1&regra=lost&vazio=sai&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(&format!("{PAGE}?feito=salvo"));
    assert!(page.contains("Rules saved."), "{page}");
    let now = "The rules saved hide 2 items now, and 1 record leaves the OPAC with them.";
    assert!(page.contains(now), "{page}");
    // The default was not chosen by anyone: it is still named as the default.
    assert!(page.contains("This is the default"), "{page}");
    assert!(desk.is_public(1) && !desk.is_public(2));

    // Someone else saved meanwhile: nothing is written, and the marks stay.
    let stale = desk.post("row_version=1&regra=lost%3A1&vazio=fica&acao=salvar");
    assert!(has_status(&stale, 422), "{stale}");
    assert!(stale.contains("someone changed these rules meanwhile"));
    assert!(mark(&stale, "lost:1").contains("checked"));
    assert!(!mark(&stale, "lost").contains("checked"));
    assert!(
        stale.contains("name=\"row_version\" value=\"2\""),
        "{stale}"
    );
    assert!(!desk.is_public(2));

    // Saving again over the version shown replaces the rules.
    let saved = desk.post("row_version=2&regra=lost%3A1&vazio=fica&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    assert!(desk.is_public(2));
    assert!(desk.get(PAGE).contains("The library chose this."));

    // The patron categories that see them all the same (item 28).
    let page = desk.get(PAGE);
    assert!(page.contains("Patron categories that see these items all the same"));
    assert!(
        page.contains("name=\"categoria\" value=\"1\"> Pesquisa<"),
        "{page}"
    );
    let saved = desk.post("row_version=3&regra=lost%3A1&vazio=fica&categoria=1&acao=salvar");
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(PAGE);
    assert!(
        page.contains("name=\"categoria\" value=\"1\" checked"),
        "{page}"
    );

    let history = desk.get(&format!("{PAGE}/historico"));
    for line in [
        "Rules saved: 1 rule. A record left without items leaves the OPAC.",
        "Rules saved: 1 rule. A record left without items stays in the OPAC.",
        "Patrons of one category see what they hide.",
        "3 entries",
        "chefe",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn what_the_form_does_not_offer_is_refused_with_its_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    let desk = Desk {
        address,
        session,
        csrf,
    };
    for (body, status, said) in [
        ("row_version=1&regra=shelf%3A3&acao=salvar", 400, ""),
        ("row_version=1&regra=lost%3Ax&acao=salvar", 400, ""),
        ("row_version=1&outro=1&acao=salvar", 400, ""),
        (
            "row_version=1&regra=lost%3A0&acao=salvar",
            422,
            "number 0 of “Lost”",
        ),
        ("row_version=1&categoria=x&acao=salvar", 400, ""),
        (
            "row_version=1&regra=lost&categoria=99&acao=salvar",
            422,
            "a patron category you marked was deleted meanwhile",
        ),
        (
            "row_version=1&regra=collection%3A99&acao=salvar",
            422,
            "was deleted meanwhile",
        ),
    ] {
        let answer = desk.post(body);
        assert!(has_status(&answer, status), "{body}: {answer}");
        assert!(answer.contains(said), "{body}: {answer}");
    }
    let forged = request(
        address,
        "POST",
        PAGE,
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            desk.session
        ),
        "csrf=other&row_version=1&regra=lost&acao=salvar",
    );
    assert!(has_status(&forged, 403), "{forged}");

    // Without the permission, the page that explains; without a session, the sign-in.
    let (session, _) = sign_in(address, "balcao", PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let refused = request(address, "GET", PAGE, &headers, "");
    assert!(has_status(&refused, 403), "{refused}");
    assert!(refused.contains("Catalog policy"), "{refused}");
    assert!(has_status(&request(address, "GET", PAGE, "", ""), 303));
    drop(server);

    let store = open(data.path());
    let rules = store.opac_rules().unwrap();
    assert!(rules.rules.is_empty() && rules.row_version == 1);
    store.shutdown().unwrap();
}
