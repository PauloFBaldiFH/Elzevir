// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the record templates on the running server
//! (docs/specs/catalog/record-templates.md, items 13 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/admin/modelos-de-cadastro";
const PASSWORD: &str = "synthetic-password";

fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("chefe", Permission::CatalogPolicy),
        ("catalogo", Permission::Cataloguing),
    ] {
        let create = StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password(PASSWORD).unwrap(),
            permissions: [Permission::StaffInterface, permission].into(),
        };
        store
            .submit(WriteCommand::Staff(create))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
}

struct Desk {
    address: SocketAddr,
    session: String,
    csrf: String,
}

impl Desk {
    fn new(address: SocketAddr, login: &str) -> Self {
        let (session, csrf) = sign_in(address, login, PASSWORD);
        Self {
            address,
            session,
            csrf,
        }
    }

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

    /// Posts, and opens the page the answer sends to.
    fn follow(&self, path: &str, body: &str) -> String {
        let answer = self.post(path, body);
        assert!(has_status(&answer, 303), "{answer}");
        let to = answer
            .lines()
            .find_map(|line| line.to_lowercase().starts_with("location:").then_some(line))
            .and_then(|line| line.split_once(": "))
            .unwrap_or_else(|| panic!("{answer}"));
        self.get(to.1.trim())
    }
}

fn has_status(response: &str, status: u16) -> bool {
    response.starts_with(&format!("HTTP/1.0 {status} "))
}

/// The fields and sections of the form, in order, as a post names them.
fn order(page: &str) -> Vec<&str> {
    ["name=\"secao\" value=\"", "name=\"campo\" value=\""]
        .iter()
        .flat_map(|start| {
            page.match_indices(*start)
                .map(|(at, found)| at + found.len())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|at| {
            page.get(at..)
                .and_then(|rest| rest.split('"').next())
                .unwrap()
        })
        .collect()
}

/// A form with the titles and the authors.
const FORM: &str = "nome=Tese&descricao=&uso=conteudo%3Atxt&secao=Primeiros&campo=obra%3Atitle\
    &campo=instancia%3Atitle&secao=Pessoas&campo=obra%3Acontribution&exigencia=required&rotulo=Autoria";

/// The button of the page that takes the focus. The dialogs of the shell have their own.
fn focused(page: &str) -> &str {
    let mut buttons = page.lines().filter(|line| line.contains("name=\"acao\""));
    buttons.find(|line| line.contains("autofocus")).unwrap()
}

#[test]
fn a_template_is_prepared_saved_and_told_in_the_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "chefe");

    let empty = desk.get(PAGE);
    assert!(has_status(&empty, 200), "{empty}");
    assert!(empty.contains("There are no templates yet"), "{empty}");
    assert!(empty.contains("does not use the templates yet"));

    let created = desk.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    assert!(
        created.contains("Template created, turned off."),
        "{created}"
    );
    assert_eq!(
        order(&created),
        [
            "Work: Title",
            "obra:title",
            "Instance: Title",
            "instancia:title"
        ]
    );
    let page = format!("{PAGE}/1");

    // A button changes the form, writes nothing and keeps the focus.
    let moved = desk.post(
        &page,
        &format!("row_version=1&{FORM}&acao=campo-sobe%2Fobra%3Acontribution"),
    );
    assert!(has_status(&moved, 200), "{moved}");
    assert_eq!(
        order(&moved),
        [
            "Primeiros",
            "obra:title",
            "instancia:title",
            "obra:contribution",
            "Pessoas"
        ]
    );
    assert!(moved.contains("data-unsaved=\"true\""));
    assert!(moved.contains("Autoria"));
    assert!(focused(&moved).contains("campo-sobe/obra:contribution"));
    assert_eq!(order(&desk.get(&page)).len(), 4);

    let preview = desk.post(&page, &format!("row_version=1&{FORM}&acao=previa"));
    assert!(
        preview.contains("Preview, not saved: today no record is of the kinds marked."),
        "{preview}"
    );

    let saved = desk.follow(&page, &format!("row_version=1&{FORM}&acao=salvar"));
    assert!(saved.contains("Template saved."), "{saved}");
    assert!(saved.contains("data-unsaved=\"false\""));
    // The second of two people is told, and what was typed stays on the page.
    let stale = desk.post(&page, &format!("row_version=1&{FORM}&acao=salvar"));
    assert!(has_status(&stale, 422), "{stale}");
    assert!(stale.contains("somebody changed or deleted this template meanwhile"));

    let on = desk.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    assert!(on.contains("The template is on."), "{on}");
    let history = desk.get(&format!("{PAGE}/historico"));
    for told in ["created", "changed", "turned on"] {
        assert!(
            history.contains(&format!("Template “Tese” {told}")),
            "{told}: {history}"
        );
    }
    let gone = desk.follow(&page, "row_version=3&acao=apagar");
    assert!(gone.contains("Template deleted."), "{gone}");
    assert!(has_status(&desk.get(&page), 404));
}

#[test]
fn a_copy_is_another_template_and_a_clash_is_told() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "chefe");
    // The form of today, whole: nothing is left out of it.
    let whole = desk.follow(PAGE, "nome=Livro&base=completo&acao=novo");
    assert!(whole.contains(", 0 not shown."), "{whole}");
    let page = format!("{PAGE}/1");
    let named = FORM.replace("nome=Tese", "nome=Livro");
    desk.follow(&page, &format!("row_version=1&{named}&acao=salvar"));

    let copy = desk.follow(PAGE, "modelo=1&row_version=2&acao=copia");
    assert!(copy.contains("This is the copy, turned off."), "{copy}");
    assert!(copy.contains("Copy of Livro"));
    desk.follow(PAGE, "modelo=1&row_version=2&acao=copia");
    let list = desk.get(PAGE);
    assert!(list.contains("Copy of Livro (2)"), "{list}");
    assert!(!list.contains("More than one template is on"));

    let up = desk.follow(PAGE, "modelo=3&row_version=1&acao=sobe");
    assert!(focused(&up).contains("Move “Copy of Livro (2)” up"));

    desk.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    let both = desk.follow(PAGE, "modelo=2&row_version=1&acao=liga");
    assert!(
        both.contains("More than one template is on for “text”: Livro, Copy of Livro.")
            || both.contains("More than one template is on for “Text”: Livro, Copy of Livro."),
        "{both}"
    );

    let taken = desk.post(PAGE, "nome=livro&base=titulos&acao=novo");
    assert!(has_status(&taken, 422), "{taken}");
    assert!(taken.contains("there is another template called “livro”"));
}

#[test]
fn only_who_keeps_the_catalog_policy_changes_the_templates() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let other = Desk::new(address, "catalogo");
    assert!(has_status(&other.get(PAGE), 403));
    let refused = other.post(PAGE, "nome=Tese&base=titulos&acao=novo");
    assert!(has_status(&refused, 403), "{refused}");
    let desk = Desk::new(address, "chefe");
    assert!(desk.get(PAGE).contains("There are no templates yet"));
    // What the form does not send is no template.
    desk.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let unknown = desk.post(
        &format!("{PAGE}/1"),
        "row_version=1&secao=A&campo=obra%3A245",
    );
    assert!(has_status(&unknown, 400), "{unknown}");
    let forged = Desk {
        csrf: "outro".to_owned(),
        ..desk
    };
    let refused = forged.post(PAGE, "nome=Livro&base=titulos&acao=novo");
    assert!(has_status(&refused, 403), "{refused}");
}
