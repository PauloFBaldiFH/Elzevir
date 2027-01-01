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
    assert!(empty.contains("follows the templates that are on"));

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
/// the lines `outside`; DEV-0103).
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

/// A template for texts that requires the date and the summary and recommends the languages,
/// with names, a help and starting values.
const ASKS: &str = "nome=Tese&descricao=&uso=conteudo%3Atxt&secao=Tudo&campo=obra%3Atitle\
    &campo=instancia%3Atitle&campo=obra%3Asummary&exigencia=required&rotulo=Resumo+da+tese\
    &ajuda=At%C3%A9+300+palavras.&inicio=texto&inicio_valor=\
    &campo=obra%3Alanguage&exigencia=recommended&inicio_valor=por\
    &campo=instancia%3AprovisionActivity.date&exigencia=required&inicio=ano&inicio_valor=";

/// The catalog with [`thesis`], and the template [`ASKS`] on.
fn library_that_asks(data: &Path) -> (running_server::Server, Desk) {
    library_with_a_thesis(data);
    let (server, address) = start(data);
    let chief = Desk::new(address, "chefe");
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let page = format!("{PAGE}/1");
    let saved = chief.follow(&page, &format!("row_version=1&{ASKS}&acao=salvar"));
    assert!(saved.contains("Template saved."), "{saved}");
    chief.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    (server, Desk::new(address, "catalogo"))
}

/// The field of a form whose markup has `named`, up to the next one.
fn field<'a>(form: &'a str, named: &str) -> &'a str {
    let mut fields = form.split("<div class=\"form-field\"").skip(1);
    fields
        .find(|field| field.split('>').next().unwrap().contains(named))
        .unwrap_or_else(|| panic!("{named}: {form}"))
}

/// Items 8 and 8a: the record is refused on the server, which Koha does not do
/// (`koha-frameworks-oracle.tsv`, the lines `required`; DEV-0106).
#[test]
fn a_record_without_a_required_field_is_refused_with_the_field_and_the_template() {
    let data = tempfile::tempdir().unwrap();
    let (_server, desk) = library_that_asks(data.path());
    let text = r#"{"Statements": {"property": "content", "statements": [{"property": "content", "value":
        {"Concept": {"scheme": "contentTypes", "code": "txt"}}}]}}"#;
    let new = |more: &str, instance: &str, choice: &str| {
        let body = format!(
            "{{\"work\":[{{\"Title\":\"Cartas do cais\"}},{{\"Classes\":[{{\"class\":\"Text\"}}]}},{text}{more}],\
             \"instance\":[{{\"Title\":\"Cartas do cais\"}}{instance}],\"confirmed\":true{choice}}}"
        );
        desk.send("/equipe/acervo/nova", &body)
    };
    let summary = ",{\"Summary\":\"Cartas de um porto.\"}";
    let published = ",{\"Date\":\"1998\"}";
    let refused = new("", "", "");
    assert!(has_status(&refused, 422), "{refused}");
    for told in [
        "The record template “Tese” requires “Resumo da tese”.",
        "The record template “Tese” requires “Date of publication”.",
        "\"part\":\"Work\"",
        "\"part\":\"Instance\"",
    ] {
        assert!(refused.contains(told), "{told}: {refused}");
    }
    // Only recommended.
    assert!(!refused.contains("Language"), "{refused}");
    // "Complete" shows every field and asks for the same ones.
    let complete = new(summary, "", ",\"template\":\"completo\"");
    assert!(has_status(&complete, 422), "{complete}");
    assert!(!complete.contains("Resumo"), "{complete}");
    let created = new(summary, published, "");
    assert!(has_status(&created, 201), "{created}");

    // Another Instance of the Work is asked only for what is of an Instance.
    let instance = |more: &str| {
        let body = format!("{{\"changes\":[{{\"Title\":\"O farol\"}}{more}],\"confirmed\":true}}");
        desk.send("/equipe/acervo/obra/1/instancias", &body)
    };
    let refused = instance("");
    assert!(has_status(&refused, 422), "{refused}");
    assert!(refused.contains("“Date of publication”") && !refused.contains("Resumo"));
    assert!(has_status(&instance(published), 201));
}

/// Item 8: what a record lacked already is marked and never stops another change of it.
#[test]
fn an_edit_is_refused_only_when_it_empties_a_required_field() {
    let data = tempfile::tempdir().unwrap();
    let (_server, desk) = library_that_asks(data.path());
    let (work, instance) = ("/equipe/acervo/obra/1", "/equipe/acervo/instancia/1");
    let save = |path: &str, version: u32, change: &str| {
        let body = format!("{{\"version\":{version},\"instance\":1,\"changes\":[{change}]}}");
        desk.send(path, &body)
    };
    // The record has no date, and the form says so.
    let form = desk.get(&format!("{instance}/campos?level=instance"));
    let asked = field(&form, "data-change=\"Date\"");
    assert!(asked.contains("data-expected") && asked.contains("form-demand\">required"));
    let publisher = save(instance, 1, "{\"Publisher\":\"Barra\"}");
    assert!(has_status(&publisher, 200), "{publisher}");

    let emptied = save(work, 1, "{\"Summary\":null}");
    assert!(has_status(&emptied, 422), "{emptied}");
    assert!(
        emptied
            .contains("The record template “Tese” requires “Resumo da tese”, and it had a value."),
        "{emptied}"
    );
    assert!(desk.get(FIELDS).contains("Um farol que ninguém vê."));
    assert!(has_status(&save(work, 1, "{\"Languages\":[]}"), 200));
    assert!(has_status(&save(work, 2, "{\"Summary\":\"Outro.\"}"), 200));
    // With the template off, nothing is asked.
    let chief = Desk::new(desk.address, "chefe");
    chief.follow(PAGE, "modelo=1&row_version=3&acao=desliga");
    assert!(has_status(&save(work, 3, "{\"Summary\":null}"), 200));
}

/// Items 9b and 18 to 18c, and the lines `default` of the recording.
#[test]
fn the_form_says_the_names_and_helps_and_starts_with_the_values() {
    let data = tempfile::tempdir().unwrap();
    let (_server, desk) = library_that_asks(data.path());
    let new = desk.get("/equipe/acervo/nova");
    let summary = field(&new, "data-change=\"Summary\"");
    assert!(summary.contains("data-name=\"Resumo da tese\" data-official=\"Summary\""));
    assert!(summary.contains("<p class=\"form-help\">Até 300 palavras.</p>"));
    assert!(summary.contains("<small class=\"form-demand\">required</small>"));
    let languages = field(&new, "data-change=\"Languages\"");
    assert!(languages.contains("recommended</small>") && languages.contains("data-started"));
    assert!(languages.contains("value=\"por\" selected"), "{languages}");
    assert!(languages.contains("default value"), "{languages}");
    let published = field(&new, "data-change=\"Date\"");
    let year = published.split("value=\"").nth(1).unwrap();
    let year: i16 = year.split('"').next().unwrap().parse().unwrap();
    assert!(year > 2025, "{year}");

    // A record that exists and a copy get none, and "Complete" keeps what is asked alone.
    for address in [
        "/equipe/acervo/instancia/1/campos?level=instance",
        "/equipe/acervo/instancia/1/nova?copiar=1",
    ] {
        let form = desk.get(address);
        assert!(!form.contains("data-started"), "{address}");
        assert!(field(&form, "data-change=\"Date\"").contains("value=\"\""));
    }
    let complete = desk.get("/equipe/acervo/nova?modelo=completo");
    let summary = field(&complete, "data-change=\"Summary\"");
    assert!(summary.contains("data-name=\"Summary\"") && summary.contains("required</small>"));
    assert!(!complete.contains("data-started"));
}

#[test]
fn a_starting_value_that_is_not_of_the_list_is_not_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, "chefe");
    desk.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let page = format!("{PAGE}/1");
    let wrong = ASKS.replace("inicio_valor=por", "inicio_valor=zzz");
    let refused = desk.post(&page, &format!("row_version=1&{wrong}&acao=salvar"));
    assert!(has_status(&refused, 422), "{refused}");
    assert!(
        refused.contains("“Language information · Work” cannot start with this value."),
        "{refused}"
    );
    let saved = desk.follow(&page, &format!("row_version=1&{ASKS}&acao=salvar"));
    assert!(
        saved.contains("<option value=\"ano\" selected>The current year"),
        "{saved}"
    );
    assert!(saved.contains("<option value=\"por\" selected>"), "{saved}");
    // What only a template asks for is not on the page of the library's own rules.
    desk.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    let rules = desk.get("/equipe/admin/qualidade");
    let mut boxes = rules.split("name=\"regra\"").skip(1);
    assert!(rules.contains("name=\"regra\""));
    assert!(!boxes.any(|one| one.split('>').next().unwrap().contains(" checked")));
}

const LISTS: &str = "/equipe/admin/modelos-de-cadastro/listas";

/// The sources of a thesis: its publisher of a list, its content of the official list, its
/// one contributor a person.
const SOURCES: &str = "nome=Tese&descricao=&uso=conteudo%3Atxt&secao=Tudo&campo=obra%3Atitle\
    &campo=instancia%3Atitle&campo=obra%3Acontribution&exigencia=optional&unico=sim&tipo=person\
    &campo=obra%3Acontent&exigencia=optional&fonte=oficial\
    &campo=instancia%3AprovisionActivity.agent&exigencia=optional&fonte=lista%3A1";

/// Items 22 and 23: the lists are written a value on each line, and told in the History.
#[test]
fn a_list_of_values_is_written_used_and_kept_while_a_template_uses_it() {
    let data = tempfile::tempdir().unwrap();
    library_with_a_thesis(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address, "chefe");
    let other = Desk::new(address, "catalogo");
    assert!(has_status(&other.get(LISTS), 403));
    assert!(has_status(&other.post(LISTS, "nome=A&valores=B"), 403));

    let empty = chief.post(LISTS, "nome=Editoras&valores=+%0D%0A");
    assert!(has_status(&empty, 422), "{empty}");
    assert!(empty.contains("the list has no value") && empty.contains("value=\"Editoras\""));
    let made = chief.follow(
        LISTS,
        "nome=Editoras&valores=Aurora%0D%0AFarol%0D%0A%0D%0AAurora",
    );
    assert!(
        made.contains("List created.") && made.contains("2 values"),
        "{made}"
    );
    let page = format!("{LISTS}/1");
    assert!(chief.get(&page).contains(">Aurora\nFarol</textarea>"));

    // A starting value from outside the list is not saved, and one of it is.
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let template = format!("{PAGE}/1");
    let save =
        |starting: &str| format!("row_version=1&{SOURCES}&inicio_valor={starting}&acao=salvar");
    let refused = chief.post(&template, &save("Outra"));
    assert!(has_status(&refused, 422), "{refused}");
    assert!(
        refused.contains("cannot start with this value"),
        "{refused}"
    );
    let saved = chief.follow(&template, &save("Farol"));
    for kept in [
        "<option value=\"lista:1\" selected>List of the library: Editoras",
        "<option value=\"oficial\" selected>",
        "<option value=\"Farol\" selected>",
        "name=\"tipo\" value=\"person\" checked",
        "name=\"unico\" value=\"sim\" checked",
    ] {
        assert!(saved.contains(kept), "{kept}: {saved}");
    }
    let wrong = SOURCES.replace("fonte=oficial", "fonte=lista%3A1");
    let refused = chief.post(&template, &format!("row_version=2&{wrong}&acao=salvar"));
    assert!(has_status(&refused, 422));
    assert!(refused.contains("cannot come from there"), "{refused}");

    // Used, it stays; what two people change is told.
    assert!(chief.get(LISTS).contains("Used by: Tese"));
    let refused = chief.post(&page, "row_version=1&acao=apagar");
    assert!(has_status(&refused, 422));
    assert!(
        refused.contains("these record templates use it: Tese"),
        "{refused}"
    );
    let changed = "nome=Editoras&valores=Farol%0AMar%C3%A9&acao=salvar";
    let saved = chief.follow(&page, &format!("row_version=1&{changed}"));
    assert!(saved.contains("List saved. No record changed."), "{saved}");
    let late = chief.post(
        &page,
        "row_version=1&nome=Editoras&valores=Minha&acao=salvar",
    );
    assert!(has_status(&late, 422));
    assert!(
        late.contains(">Minha</textarea>") && late.contains("meanwhile"),
        "{late}"
    );

    chief.follow(PAGE, "nome=Outro&base=titulos&acao=novo");
    chief.follow(LISTS, "nome=Cursos&valores=Letras");
    let gone = chief.follow(&format!("{LISTS}/2"), "row_version=1&acao=apagar");
    assert!(
        gone.contains("List deleted.") && !gone.contains("Cursos</a>"),
        "{gone}"
    );
    let history = chief.get(&format!("{PAGE}/historico"));
    for told in [
        "“Editoras” created",
        "“Editoras” changed",
        "“Cursos” deleted",
    ] {
        assert!(history.contains(told), "{told}: {history}");
    }
}

/// Items 21 and 24 to 26.
#[test]
fn the_form_takes_the_values_of_the_source_and_keeps_what_the_record_had() {
    let data = tempfile::tempdir().unwrap();
    library_with_a_thesis(data.path());
    let (_server, address) = start(data.path());
    let chief = Desk::new(address, "chefe");
    chief.follow(LISTS, "nome=Editoras&valores=Aurora%0D%0AFarol");
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    chief.follow(
        &format!("{PAGE}/1"),
        &format!("row_version=1&{SOURCES}&acao=salvar"),
    );
    chief.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    let desk = Desk::new(address, "catalogo");

    // The publisher the record has is no longer offered to others, and stays in it.
    let form = desk.get("/equipe/acervo/instancia/1/campos?level=instance");
    let publisher = field(&form, "data-change=\"Publisher\"");
    assert!(publisher.contains("data-source=\"list:1\""), "{publisher}");
    assert!(publisher.contains("<option value=\"Cais\" selected>Cais (not on the list)"));
    let form = desk.get(FIELDS);
    let people = field(&form, "data-change=\"Contributions\"");
    assert!(people.contains("data-single") && people.contains("data-source=\"kinds:person\""));
    assert!(!people.contains("value=\"organization\""), "{people}");
    assert!(field(&form, "data-property=\"content\"").contains("data-source=\"official\""));

    let (work, instance) = ("/equipe/acervo/obra/1", "/equipe/acervo/instancia/1");
    let save = |path: &str, version: u32, change: &str| {
        let body = format!("{{\"version\":{version},\"instance\":1,\"changes\":[{change}]}}");
        desk.send(path, &body)
    };
    let untouched = save(
        instance,
        1,
        "{\"Publisher\":\"Cais\"},{\"Edition\":\"2. ed.\"}",
    );
    assert!(has_status(&untouched, 200), "{untouched}");
    let other = save(instance, 2, "{\"Publisher\":\"Outra\"}");
    assert!(has_status(&other, 422), "{other}");
    assert!(
        other.contains("“Outra” is not on the list that the record template “Tese” has"),
        "{other}"
    );
    assert!(has_status(
        &save(instance, 2, "{\"Publisher\":\"Farol\"}"),
        200
    ));

    let by = |kind: &str, name: &str| {
        format!("{{\"kind\":\"{kind}\",\"heading\":\"{name}\",\"role\":null,\"primary\":false}}")
    };
    let people = |rows: &[String]| format!("{{\"Contributions\":[{}]}}", rows.join(","));
    let refused = save(work, 1, &people(&[by("organization", "Cais")]));
    assert!(has_status(&refused, 422));
    assert!(refused.contains("“Cais” is not of a kind"), "{refused}");
    let two = [by("person", "Lima, Ana"), by("person", "Reis, Rui")];
    let refused = save(work, 1, &people(&two));
    assert!(has_status(&refused, 422));
    assert!(refused.contains("takes one value for"), "{refused}");
    assert!(has_status(&save(work, 1, &people(&two[..1])), 200));
}

/// [`library_with_a_thesis`] with a branch and a circulation type, and the template `posted`
/// on.
fn library_with_copies(data: &Path, posted: &str) -> (running_server::Server, Desk) {
    library_with_a_thesis(data);
    let store = open(data);
    let (branch, policy) = ("Sede".to_owned(), "Livros".to_owned());
    for setup in [
        CatalogCommand::CreateBranch { name: branch },
        CatalogCommand::CreatePolicy { name: policy },
    ] {
        let made = store.submit(WriteCommand::Catalog(setup)).unwrap().wait();
        made.unwrap();
    }
    store.shutdown().unwrap();
    let (server, address) = start(data);
    let chief = Desk::new(address, "chefe");
    chief.follow(PAGE, "nome=Tese&base=titulos&acao=novo");
    let page = format!("{PAGE}/1");
    chief.follow(&page, &format!("row_version=1&{posted}&acao=salvar"));
    chief.follow(PAGE, "modelo=1&row_version=2&acao=liga");
    (server, Desk::new(address, "catalogo"))
}

const TITLES: &str = "nome=Tese&descricao=&uso=conteudo%3Atxt&secao=Tudo&campo=obra%3Atitle\
    &campo=instancia%3Atitle";
const GRID: &str = "/equipe/acervo/instancia/1/exemplares";

/// Items 27, 28, 30 and 32.
#[test]
fn the_item_grid_follows_the_template_and_asks_what_it_requires() {
    let data = tempfile::tempdir().unwrap();
    let asks = format!(
        "{TITLES}&campo=exemplar%3AidentifiedBy&exigencia=optional\
         &campo=exemplar%3AshelfMark&exigencia=required&rotulo=Nota%C3%A7%C3%A3o&ajuda=Da+lombada."
    );
    let (_server, desk) = library_with_copies(data.path(), &asks);
    let grid = desk.get(GRID);
    for drawn in [
        "data-col=\"location\" data-out",
        "data-col=\"collection\" data-out",
        "<span class=\"grid-column-name\">Notação</span>",
        "<strong>Notação</strong>: Da lombada.",
        "Show all columns (11)",
    ] {
        assert!(grid.contains(drawn), "{drawn}: {grid}");
    }
    for always in ["home_branch", "policy", "price", "barcode"] {
        assert!(!grid.contains(&format!("data-col=\"{always}\" data-out")));
    }

    let save = |version: u32, row: &str| {
        let body = format!(
            "{{\"version\":{version},\"rows\":[{{\"home_branch\":\"1\",\"policy\":\"1\",{row}}}]}}"
        );
        desk.send(GRID, &body)
    };
    let refused = save(1, "\"barcode\":\"0001\"");
    assert!(has_status(&refused, 422), "{refused}");
    assert!(refused.contains("\"field\":\"call_number\""), "{refused}");
    assert!(refused.contains("The record template “Tese” requires “Notação”. Fill it in"));
    let made = save(1, "\"barcode\":\"0001\",\"call_number\":\"869.3\"");
    assert!(has_status(&made, 200), "{made}");
    let emptied = save(2, "\"id\":1,\"barcode\":\"0001\"");
    assert!(has_status(&emptied, 422), "{emptied}");
    assert!(emptied.contains("and it had a value"), "{emptied}");
    // The barcode is only offered.
    let unnumbered = save(2, "\"id\":1,\"call_number\":\"869.3\"");
    assert!(has_status(&unnumbered, 200), "{unnumbered}");

    // Turned off, everything is as before.
    let chief = Desk::new(desk.address, "chefe");
    chief.follow(PAGE, "modelo=1&row_version=3&acao=desliga");
    assert!(!desk.get(GRID).contains("data-out"));
    assert!(has_status(&save(3, "\"id\":1"), 200));
}

/// Item 27: a template made for the record alone takes no column away.
#[test]
fn a_template_with_no_field_of_copies_leaves_the_grid_as_it_is() {
    let data = tempfile::tempdir().unwrap();
    let (_server, desk) = library_with_copies(data.path(), TITLES);
    let grid = desk.get(GRID);
    assert!(grid.contains("data-col=\"barcode\""), "{grid}");
    assert!(!grid.contains("data-out") && !grid.contains("Show all columns"));
}

/// Item 31.
#[test]
fn the_form_of_a_copy_follows_the_template_of_its_record() {
    let data = tempfile::tempdir().unwrap();
    let asks = format!(
        "{TITLES}&secao=Do+exemplar&campo=exemplar%3Anote&exigencia=required&unico=sim\
         &rotulo=Nota+do+exemplar"
    );
    let (_server, desk) = library_with_copies(data.path(), &asks);
    let row = "{\"version\":1,\"rows\":[{\"home_branch\":\"1\",\"policy\":\"1\"}]}";
    // What has no column is not asked of a new copy.
    let made = desk.send(GRID, row);
    assert!(has_status(&made, 200), "{made}");
    let address = "/equipe/acervo/exemplar/1";
    let form = desk.get(&format!("{address}/campos"));
    assert!(form.contains("By the record template “Tese”."), "{form}");
    assert!(form.contains("Do exemplar") && form.contains("form-show-all"));
    assert!(!form.contains("form-lens-choice"));
    let note = field(&form, "data-property=\"note\"");
    assert!(note.contains("data-single") && note.contains("data-name=\"Nota do exemplar\""));
    assert!(note.contains("form-demand\">required"), "{note}");

    let save = |version: u32, notes: &[&str]| {
        let rows: Vec<_> = notes
            .iter()
            .map(|note| {
                format!(
                    "{{\"property\":\"note\",\"value\":{{\"Resource\":{{\"class\":\"Note\",\"uri\":null,\
                     \"label\":\"{note}\",\"statements\":[]}}}}}}"
                )
            })
            .collect();
        let body = format!(
            "{{\"version\":{version},\"changes\":[{{\"Statements\":{{\"property\":\"note\",\"statements\":[{}]}}}}]}}",
            rows.join(",")
        );
        desk.send(address, &body)
    };
    let several = save(1, &["Doação.", "Capa solta."]);
    assert!(has_status(&several, 422), "{several}");
    assert!(several.contains("takes one value for"), "{several}");
    assert!(has_status(&save(1, &["Doação."]), 200));
    let emptied = save(2, &[]);
    assert!(has_status(&emptied, 422), "{emptied}");
    assert!(emptied.contains("requires “Nota do exemplar”, and it had a value"));
}
