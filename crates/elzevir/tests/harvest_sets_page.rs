// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets offered for harvest under Administration, through the running server
//! (docs/specs/opac/oai-pmh.md, item 11i).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::oai::OaiSetStore;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::statement::Description;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const LIST: &str = "/equipe/admin/coleta";
const NEW: &str = "/equipe/admin/coleta/novo";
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

/// Two fictional records, one of them with a copy at the branch.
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
    for (title, copies) in [("O farol de vidro", &["F1"][..]), ("Cartas do cais", &[])] {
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
        for barcode in copies {
            let mut item = ItemData::new("Central", "Livros");
            item.barcode = Some((*barcode).to_owned());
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

    fn post(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            self.session
        );
        let body = format!("csrf={}&{body}", self.csrf);
        request(self.address, "POST", path, &headers, &body)
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

fn desk(address: SocketAddr, login: &str) -> Desk {
    let (session, csrf) = sign_in(address, login, PASSWORD);
    Desk {
        address,
        session,
        csrf,
    }
}

#[test]
fn a_set_is_previewed_saved_changed_and_deleted_with_its_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = desk(address, "chefe");

    let page = desk.get(LIST);
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("No set yet."), "{page}");
    assert!(page.contains("Nobody can harvest now"), "{page}");
    let page = desk.get(NEW);
    assert!(
        page.contains("<option value=\"f=branch%3A1\">Central<"),
        "{page}"
    );

    // A preview writes nothing and keeps what was typed.
    let typed = "nome=Livros+da+Central&codigo=central&descricao=&origem=f%3Dbranch%253A1&busca=";
    let preview = desk.post(NEW, &format!("{typed}&acao=previa"));
    assert!(has_status(&preview, 200), "{preview}");
    for part in [
        "Not saved yet. 1 record would be in this set now.",
        "href=\"/search?f=branch%3A1\"",
        "value=\"f=branch%3A1\" selected",
        "value=\"Livros da Central\"",
        "data-unsaved=\"true\"",
    ] {
        assert!(preview.contains(part), "{part}: {preview}");
    }
    assert!(desk.get(LIST).contains("No set yet."));

    let saved = desk.post(NEW, &format!("{typed}&acao=salvar"));
    assert!(has_status(&saved, 303), "{saved}");
    let page = desk.get(&format!("{LIST}?feito=salvo"));
    for part in [
        "Set saved.",
        "1 set<",
        "Livros da Central",
        "<code>central</code>",
        "Branch: Central",
        "1 record<",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }

    // The address of a search of the OPAC, pasted whole.
    let one = format!("{LIST}/1");
    let changed = desk.post(
        &one,
        "row_version=1&nome=Cartas&codigo=cartas&origem=\
         &busca=https%3A%2F%2Fbiblioteca.example%2Fsearch%3Fq%3Dcartas%26page%3D2&acao=salvar",
    );
    assert!(has_status(&changed, 303), "{changed}");
    let page = desk.get(&one);
    assert!(page.contains("name=\"busca\" value=\"q=cartas\""), "{page}");
    assert!(page.contains("data-unsaved=\"false\""), "{page}");

    // Someone else saved meanwhile: nothing is written, and what was typed stays.
    let stale = desk.post(
        &one,
        "row_version=1&nome=Outras&codigo=outras&busca=farol&acao=salvar",
    );
    assert!(has_status(&stale, 422), "{stale}");
    for part in [
        "someone changed this set meanwhile",
        "value=\"Outras\"",
        "value=\"q=farol\"",
        "name=\"row_version\" value=\"2\"",
    ] {
        assert!(stale.contains(part), "{part}: {stale}");
    }
    let stale = desk.post(&one, "row_version=1&acao=apagar");
    assert!(has_status(&stale, 422), "{stale}");

    let deleted = desk.post(&one, "row_version=2&acao=apagar");
    assert!(has_status(&deleted, 303), "{deleted}");
    assert!(desk.get(LIST).contains("No set yet."));
    assert!(has_status(&desk.get(&one), 404));
    let late = desk.post(&one, "row_version=2&nome=a&codigo=a&busca=a&acao=salvar");
    assert!(late.contains("feito=sumiu"), "{late}");

    let history = desk.get(&format!("{LIST}/historico"));
    for line in [
        "Set “Livros da Central” (central) added, with the search f=branch:1",
        "Set “Cartas” (cartas) saved, with the search q=cartas",
        "Set “Cartas” deleted",
        "3 entries",
        "chefe",
    ] {
        assert!(history.contains(line), "{line}: {history}");
    }
}

#[test]
fn a_set_that_cannot_be_is_refused_with_its_reason() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let desk = desk(address, "chefe");
    let good = "nome=Farol&codigo=farol&busca=farol&acao=salvar";
    assert!(has_status(&desk.post(NEW, good), 303));
    for (body, said, field) in [
        (good, "another set already has the code farol", "codigo"),
        (
            "nome=A&codigo=a+b&busca=farol&acao=salvar",
            "the code has 1 to 80 characters",
            "codigo",
        ),
        (
            "nome=&codigo=a&busca=farol&acao=salvar",
            "the name has 1 to 200 characters",
            "nome",
        ),
        // Nothing chosen, the whole catalog, and a filter only the staff has.
        (
            "nome=A&codigo=a&busca=&acao=salvar",
            "say what is in the set",
            "busca",
        ),
        (
            "nome=A&codigo=a&busca=q%3Dfarol%26f%3Dstatus%3Alost&acao=previa",
            "the OPAC would not make this search whole",
            "busca",
        ),
    ] {
        let answer = desk.post(NEW, body);
        assert!(has_status(&answer, 422), "{body}: {answer}");
        assert!(answer.contains(said), "{body}: {answer}");
        let (_, input) = answer.split_once(&format!("name=\"{field}\"")).unwrap();
        let input = input.lines().next().unwrap();
        assert!(input.contains("aria-invalid=\"true\" "), "{body}: {input}");
    }
    assert!(has_status(&desk.post(NEW, "acao=apagar"), 400));
    let forged = Desk {
        csrf: "other".to_owned(),
        session: desk.session.clone(),
        address,
    };
    assert!(has_status(&forged.post(NEW, good), 403));

    // Without the permission, the page that explains; without a session, the sign-in.
    let (session, _) = sign_in(address, "balcao", PASSWORD);
    let headers = format!("{session}Accept: text/html\r\n");
    let refused = request(address, "GET", LIST, &headers, "");
    assert!(has_status(&refused, 403), "{refused}");
    assert!(refused.contains("Catalog policy"), "{refused}");
    assert!(has_status(&request(address, "GET", LIST, "", ""), 303));
    drop(server);

    let store = open(data.path());
    assert_eq!(store.sets().unwrap().len(), 1);
    store.shutdown().unwrap();
}

/// The choice of sending the Items: its reach, its undo and its History (items 15a, 15b).
#[test]
fn sending_the_items_is_chosen_undone_and_told_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let clerk = desk(address, "balcao");
    let desk = desk(address, "chefe");
    let items = format!("{LIST}/exemplares");
    let marked = |page: &str, value: &str| {
        page.contains(&format!("name=\"exemplares\" value=\"{value}\" checked"))
    };

    let page = desk.get(LIST);
    assert!(marked(&page, "nao") && !marked(&page, "sim"), "{page}");
    assert!(
        page.contains("1 record of the OPAC has items now."),
        "{page}"
    );
    assert!(!page.contains("value=\"desfazer\""), "{page}");

    let version = |page: &str| {
        let (_, form) = page.split_once("id=\"exemplares\"").unwrap();
        let (_, rest) = form.split_once("name=\"row_version\" value=\"").unwrap();
        rest.split_once('"').unwrap().0.to_owned()
    };
    let first = version(&page);
    let saved = desk.post(
        &items,
        &format!("row_version={first}&exemplares=sim&acao=salvar"),
    );
    assert!(
        saved.contains(&format!("{LIST}?feito=exemplares")),
        "{saved}"
    );
    let page = desk.get(&format!("{LIST}?feito=exemplares"));
    assert!(marked(&page, "sim"), "{page}");
    assert!(
        page.contains("The next harvest already follows it."),
        "{page}"
    );

    // Another person's version: refused, over what is kept now.
    let stale = desk.post(
        &items,
        &format!("row_version={first}&exemplares=nao&acao=salvar"),
    );
    assert!(has_status(&stale, 422), "{stale}");
    assert!(stale.contains("someone changed the catalog settings meanwhile"));
    assert!(marked(&stale, "sim"), "{stale}");

    let undone = desk.post(
        &items,
        &format!("row_version={}&acao=desfazer", version(&page)),
    );
    assert!(has_status(&undone, 303), "{undone}");
    assert!(marked(&desk.get(LIST), "nao"));
    assert!(has_status(
        &desk.post(&items, "row_version=1&acao=outra"),
        400
    ));

    let history = desk.get("/equipe/admin/catalogo/historico");
    assert!(
        history.contains("Send the items with the records that other catalogs harvest?"),
        "{history}"
    );
    let forged = Desk {
        csrf: "other".to_owned(),
        session: desk.session.clone(),
        address,
    };
    let body = "row_version=1&exemplares=sim&acao=salvar";
    assert!(has_status(&forged.post(&items, body), 403));
    assert!(has_status(&clerk.post(&items, body), 403));
}
