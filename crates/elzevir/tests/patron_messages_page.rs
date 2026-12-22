// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about and to a patron on the record and on the patron's account, through the
//! running server (docs/specs/circulation/patron-messages.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod running_server;

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const NEW_FORM: &str = "id=\"message-text\"";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` operates the desk and `caio` only catalogs; the fictitious patron Bia Souza, card
/// 00012345, has a password only when `signs_in`.
fn library(data: &Path, signs_in: bool) -> PatronId {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("ana", Permission::OperateDesk),
        ("caio", Permission::Cataloguing),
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
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "00012345".to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Bia".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 20),
            expires: Some(date(2099, 1, 20)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    if signs_in {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::SetPassword {
                patron,
                password_hash: Some(hash_password(PASSWORD).unwrap()),
            }),
        );
    }
    store.shutdown().unwrap();
    patron
}

fn status(response: &str) -> u16 {
    between(response, "HTTP/1.0 ", ' ').parse().unwrap()
}

/// The desk of the staff account `ana` on one patron's record.
struct Desk {
    address: SocketAddr,
    session: (String, String),
    patron: PatronId,
}

impl Desk {
    fn new(address: SocketAddr, patron: PatronId) -> Self {
        Self {
            address,
            session: sign_in(address, "ana", PASSWORD),
            patron,
        }
    }

    fn record(&self, query: &str) -> String {
        let path = format!("/equipe/leitores/{}{query}", self.patron.0);
        let page = request(self.address, "GET", &path, &self.session.0, "");
        assert_eq!(status(&page), 200, "{page}");
        page
    }

    fn post(&self, fields: &str) -> String {
        let (cookies, csrf) = &self.session;
        request(
            self.address,
            "POST",
            &format!("/equipe/leitores/{}/mensagens", self.patron.0),
            &format!("{cookies}{FORM}"),
            &format!("csrf={csrf}&{fields}"),
        )
    }
}

/// The patron's session on the OPAC.
fn patron_session(address: SocketAddr) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let cookie = between(header(&page, "set-cookie").unwrap(), "", ';').to_owned();
    let signed = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("Cookie: {cookie}\r\n{FORM}"),
        &format!(
            "csrf={}&card=00012345&password={PASSWORD}",
            between(&page, "name=\"csrf\" value=\"", '"')
        ),
    );
    let session = signed
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_patron=")
                .then(|| between(line, ": ", ';').to_owned())
        })
        .unwrap();
    format!("Cookie: {session}\r\n")
}

#[test]
fn the_desk_writes_and_resolves_a_message_on_the_record() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), false);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, patron);
    let empty = desk.record("");
    assert!(empty.contains(NEW_FORM), "{empty}");
    assert!(!empty.contains("open message"), "{empty}");

    let kept = desk.post("op=write&audience=desk&text=Ver+a+gaveta%0D%0A%3Cb%3Eazul%3C%2Fb%3E");
    assert_eq!(status(&kept), 200, "{kept}");
    assert!(kept.contains("Message kept."), "{kept}");
    // Shown every time the record opens, as typed and never as HTML (item 3, edge case 6),
    // before the barcode box, which keeps the focus.
    let page = desk.record("");
    assert!(page.contains("1 open message"), "{page}");
    assert!(
        page.contains("Ver a gaveta\n&#60;b&#62;azul&#60;/b&#62;"),
        "{page}"
    );
    assert!(page.contains(" · ana"), "the author: {page}");
    let place = |text: &str| page.find(text).unwrap();
    assert!(place("Ver a gaveta") < place("id=\"checkout-barcode\""));
    assert!(between(&page, "id=\"checkout-barcode\"", '>').contains("autofocus"));

    let end = format!("op=end:{}", between(&page, "value=\"end:", '"'));
    let ended = desk.post(&end);
    assert_eq!(status(&ended), 200, "{ended}");
    let page = desk.record("");
    assert!(!page.contains("1 open message"), "{page}");
    assert!(page.contains("Earlier messages: 1"), "{page}");
    assert!(page.contains("Ended by ana on "), "{page}");
    // Someone else resolves it again (edge case 2).
    let again = desk.post(&end);
    assert_eq!(status(&again), 422, "{again}");
    assert!(again.contains("This message already ended"), "{again}");

    let history = request(
        address,
        "GET",
        &format!("/equipe/leitores/{}/historico", patron.0),
        &desk.session.0,
        "",
    );
    assert!(history.contains("Message written"), "{history}");
    assert!(history.contains("Message ended"), "{history}");
    assert!(!history.contains("gaveta"), "the text is not in the log");
}

#[test]
fn a_refused_message_stays_in_its_form_with_the_focus() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), false);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, patron);
    let long = "x".repeat(2_001);
    let refused = desk.post(&format!("op=write&audience=patron&text={long}"));
    assert_eq!(status(&refused), 422, "{refused}");
    assert!(refused.contains("Write a message of 1 to 2,000 characters."));
    assert!(refused.contains(&long), "what was typed stays");
    assert!(refused.contains("value=\"patron\" checked"), "{refused}");
    assert!(between(&refused, NEW_FORM, '>').contains("autofocus"));
    assert!(!between(&refused, "id=\"checkout-barcode\"", '>').contains("autofocus"));

    assert_eq!(status(&desk.post("op=write&audience=all&text=Oi")), 400);
    assert_eq!(status(&desk.post("op=end:x")), 400);
    // A forged token, and an account that does not operate the desk.
    let path = format!("/equipe/leitores/{}/mensagens", patron.0);
    let write = |session: &str, csrf: &str| {
        status(&request(
            address,
            "POST",
            &path,
            &format!("{session}{FORM}"),
            &format!("csrf={csrf}&op=write&audience=desk&text=Oi"),
        ))
    };
    assert_eq!(write(&desk.session.0, "forged"), 403);
    let (caio, csrf) = sign_in(address, "caio", PASSWORD);
    assert_eq!(write(&caio, &csrf), 403);
    assert!(!desk.record("").contains("open message"));
}

#[test]
fn the_patron_reads_their_message_on_the_account_and_the_record_says_so() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), true);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, patron);
    desk.post("op=write&audience=desk&text=So+do+balcao");
    let written = desk.post("op=write&audience=patron&text=Seu+livro+foi+achado");
    assert!(written.contains("Not read yet"), "{written}");
    assert!(!written.contains("has no catalog password"), "{written}");

    let session = patron_session(address);
    let account = request(address, "GET", "/conta", &session, "");
    assert!(account.contains("A message from the library"), "{account}");
    assert!(account.contains("Seu livro foi achado"), "{account}");
    assert!(!account.contains("So do balcao"), "of the desk: {account}");
    assert!(!account.contains("· ana"), "the author: {account}");
    let read = |message: &str, csrf: &str| {
        request(
            address,
            "POST",
            "/conta/mensagens",
            &format!("{session}{FORM}"),
            &format!("csrf={csrf}&message={message}"),
        )
    };
    let csrf = between(&account, "name=\"csrf\" value=\"", '"');
    let message = between(&account, "name=\"message\" value=\"", '"');
    assert_eq!(status(&read(message, "forged")), 403);
    // A message that is not the patron's, or not for them (edge case 3).
    let other = read("999", csrf);
    assert_eq!(
        header(&other, "location"),
        Some("/conta?aviso=mensagem_encerrada")
    );
    let done = read(message, csrf);
    assert_eq!(
        header(&done, "location"),
        Some("/conta?aviso=mensagem_lida")
    );
    let account = request(address, "GET", "/conta?aviso=mensagem_lida", &session, "");
    assert!(
        account.contains("The message was marked as read."),
        "{account}"
    );
    assert!(!account.contains("Seu livro foi achado"), "{account}");
    assert!(desk.record("").contains("Read by the patron on "));
}

#[test]
fn without_a_password_the_record_says_the_patron_cannot_read_it_yet() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path(), false);
    let (_server, address) = start(data.path());
    let desk = Desk::new(address, patron);
    let written = desk.post("op=write&audience=patron&text=Oi");
    assert!(
        written.contains("Not read yet: the patron has no catalog password"),
        "{written}"
    );
    for _ in 0..21 {
        let page = desk.post("op=write&audience=desk&text=Oi");
        desk.post(&format!("op=end:{}", between(&page, "value=\"end:", '"')));
    }
    let second = desk.record("?secao=historico&mensagens=2");
    assert!(second.contains(r#"data-section="historico">"#), "{second}");
    assert!(second.contains("Earlier messages: 21"), "{second}");
    assert!(second.contains("Page 2 of 2"), "{second}");
    let first = "?secao=historico&#38;mensagens=1#mensagens";
    assert!(second.contains(first), "{second}");
}
