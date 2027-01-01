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

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewRecord, RecordItems};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::statement::{Description, Statement, Value};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use running_server::{request, sign_in, start};

const PAGE: &str = "/equipe/admin/modelos-de-cadastro";
const PASSWORD: &str = "synthetic-password";

/// A text with an author and a summary.
fn thesis() -> NewRecord {
    NewRecord {
        work_title: "O farol de vidro".to_owned(),
        work_description: Description {
            classes: vec!["Text".to_owned()],
            statements: vec![Statement {
                property: "content".to_owned(),
                value: Value::Concept {
                    scheme: "contentTypes".to_owned(),
                    code: "txt".to_owned(),
                },
            }],
        },
        hub: None,
        relations: Vec::new(),
        classification: Some("869.3".to_owned()),
        classification_scheme: None,
        summary: Some("Um farol que ninguém vê.".to_owned()),
        audience: None,
        languages: vec!["por".to_owned()],
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: "O farol de vidro".to_owned(),
            publisher: Some("Cais".to_owned()),
            ..NewInstance::default()
        },
    }
}

fn open(data: &Path) -> ElzevirStore {
    let (file, config) = (data.join("elzevir.db"), StoreConfig::default());
    ElzevirStore::open(&file, &config, ElzevirHandler).unwrap()
}

/// The library with [`thesis`] in its catalog.
fn library_with_a_thesis(data: &Path) {
    library(data);
    let store = open(data);
    let record = CatalogCommand::AddRecord(Box::new(thesis()));
    let added = store.submit(WriteCommand::Catalog(record)).unwrap().wait();
    added.unwrap();
    store.shutdown().unwrap();
}

fn library(data: &Path) {
    let store = open(data);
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

    /// Sends what the script of the form sends.
    fn send(&self, path: &str, body: &str) -> String {
        let headers = format!(
            "{}Content-Type: application/json\r\nx-elzevir-csrf: {}\r\n",
            self.session, self.csrf
        );
        request(self.address, "POST", path, &headers, body)
    }

    /// Posts, and opens the page the answer sends to.
    fn follow(&self, path: &str, body: &str) -> String {
        let answer = self.post(path, body);
        assert!(has_status(&answer, 303), "{answer}");
        let to = answer
            .lines()
            .find(|line| line.to_lowercase().starts_with("location:"))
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
    assert!(empty.contains("opens with the templates that are on"));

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

const FIELDS: &str = "/equipe/acervo/instancia/1/campos?level=work";
const CHOICE: &str = "/equipe/acervo/instancia/1/modelo";

/// The headings of the form's sections that show, and how many are out of sight.
fn drawn(form: &str) -> (Vec<&str>, usize) {
    let sections = form.split("<section class=\"form-section").skip(1);
    let (mut shown, mut out) = (Vec::new(), 0);
    for section in sections {
        if section.starts_with(" form-section-out\" hidden>") {
            out += 1;
        } else {
            let heading = section.split("form-section-heading\">").nth(1).unwrap();
            shown.push(heading.split('<').next().unwrap());
        }
    }
    (shown, out)
}

fn chosen(form: &str) -> &str {
    let bar = form.split("form-lens-choice").nth(1).unwrap();
    let before = bar.split(" selected").next().unwrap();
    before
        .rsplit("value=\"")
        .next()
        .unwrap()
        .trim_end_matches('"')
}

#[test]
fn the_form_of_a_record_is_drawn_by_the_template() {
    let data = tempfile::tempdir().unwrap();
    library_with_a_thesis(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address, "chefe");
    let desk = Desk::new(address, "catalogo");
    let today = desk.get(FIELDS);
    // Without a template on there is no choice, and no field out of sight.
    assert!(!today.contains("form-lens"), "{today}");
    assert!(drawn(&today).0.len() > 3);
    assert_eq!(drawn(&today).1, 0);
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let page = format!("{PAGE}/1");
    chief.follow(&page, &format!("row_version=1&{FORM}&acao=salvar"));
    assert!(!desk.get(FIELDS).contains("form-lens"));
    chief.follow(PAGE, "modelo=1&row_version=2&acao=liga");

    let form = desk.get(FIELDS);
    let (shown, out) = drawn(&form);
    assert_eq!(shown, ["Primeiros", "Pessoas"]);
    assert!(out > 3, "{out}");
    assert_eq!(chosen(&form), "tipo");
    assert!(form.contains("By the kind of record: Tese"));
    // Every field is still there, and the ones with a value are named.
    let count = |page: &str| page.matches("<div class=\"form-field\"").count();
    assert_eq!(count(&form), count(&today));
    let notice = form.split("form-outside-list").nth(1).unwrap();
    let notice = notice.split("</div>").next().unwrap();
    for hidden in ["Summary", "Languages"] {
        assert!(notice.contains(hidden), "{hidden}: {notice}");
    }

    // Seen with every field without a word kept, then kept, for the Instance's form too.
    let whole = desk.get(&format!("{FIELDS}&modelo=completo"));
    assert_eq!((chosen(&whole), drawn(&whole).1), ("completo", 0));
    assert_eq!(chosen(&desk.get(FIELDS)), "tipo");
    let kept = desk.send(CHOICE, "{\"modelo\":\"completo\"}");
    assert!(has_status(&kept, 204), "{kept}");
    let version = |page: &str| {
        let version = page.split("data-version=\"").nth(1).unwrap();
        version.split('"').next().unwrap().to_owned()
    };
    for address in [FIELDS, "/equipe/acervo/instancia/1/campos?level=instance"] {
        assert_eq!(chosen(&desk.get(address)), "completo");
    }
    assert_eq!(version(&desk.get(FIELDS)), version(&today));

    // A new record opens by what it starts as, and a new Instance by its Work.
    for address in [
        "/equipe/acervo/nova",
        "/equipe/acervo/obra/1/nova-instancia",
    ] {
        let new = desk.get(address);
        assert_eq!(chosen(&new), "tipo", "{address}");
        assert!(drawn(&new).1 > 0, "{address}");
    }
    // A copy opens as the record it copies.
    let copy = desk.get("/equipe/acervo/instancia/1/nova?copiar=1");
    assert_eq!(chosen(&copy), "completo");

    for (body, status) in [
        ("{\"modelo\":\"9\"}", 404),
        ("{\"modelo\":\"livro\"}", 400),
        ("{\"modelo\":\"tipo\"}", 204),
    ] {
        let answer = desk.send(CHOICE, body);
        assert!(has_status(&answer, status), "{body}: {answer}");
    }
    let gone = desk.send("/equipe/acervo/instancia/99/modelo", "{\"modelo\":\"1\"}");
    assert!(has_status(&gone, 404), "{gone}");
    // Who does not catalog changes nothing, nor does a page of another place.
    assert!(has_status(&chief.send(CHOICE, "{\"modelo\":\"1\"}"), 403));
    let forged = Desk {
        csrf: "outro".to_owned(),
        ..desk
    };
    assert!(has_status(&forged.send(CHOICE, "{\"modelo\":\"1\"}"), 403));
}

/// The proof of item 6: fields out of sight, with values, are as they were after another
/// field is saved, and the exports with them. Koha loses them (`koha-frameworks-oracle.tsv`,
/// the lines `outside`; DEV-0104).
#[test]
fn a_save_changes_nothing_that_the_template_hides() {
    let data = tempfile::tempdir().unwrap();
    library_with_a_thesis(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address, "chefe");
    let desk = Desk::new(address, "catalogo");
    let body = |answer: String| answer.split_once("\r\n\r\n").unwrap().1.to_owned();
    let export = || body(desk.get("/equipe/acervo/instancia/1/marc"));
    let before = export();
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let page = format!("{PAGE}/1");
    chief.follow(&page, &format!("row_version=1&{FORM}&acao=salvar"));
    chief.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    desk.send(CHOICE, "{\"modelo\":\"1\"}");
    assert_eq!(export(), before);

    let saved = desk.send(
        "/equipe/acervo/obra/1",
        "{\"version\":1,\"changes\":[{\"Title\":\"O farol de sal\"}]}",
    );
    assert!(has_status(&saved, 200), "{saved}");
    let form = desk.get(FIELDS);
    assert!(form.contains("O farol de sal"));
    for value in ["Um farol que ninguém vê.", "869.3"] {
        assert!(form.contains(value), "{value}");
    }
    let instance = desk.get("/equipe/acervo/instancia/1/campos?level=instance");
    assert!(instance.contains("value=\"Cais\""), "{instance}");
}
