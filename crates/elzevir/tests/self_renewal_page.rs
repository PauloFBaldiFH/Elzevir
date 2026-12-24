// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal of the enrolment by the patron through the running server: the rule on the
//! category's page, the button of the account and the page that renews
//! (docs/specs/circulation/self-renewal.md).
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
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan as _;
use jiff::civil::date;
use running_server::{between, header, request, sign_in, start};

const PASSWORD: &str = "synthetic-password";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const RULE: &str = "/equipe/leitores/categorias/1/renovacao";
const PAGE: &str = "/conta/inscricao";

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// `ana` edits patrons, `caio` only works at the desk, `eva` writes the notices. Bia, a fictitious patron with card
/// 00012345, whose enrolment ends in five days.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("ana", Permission::EditPatrons),
        ("caio", Permission::OperateDesk),
        ("eva", Permission::NoticesPolicy),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password(PASSWORD).unwrap(),
                permissions: [permission, Permission::StaffInterface]
                    .into_iter()
                    .collect(),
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
            name: "Aluno".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    assert_eq!(category.0, 1);
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            preferred_name: None,
            second_email: None,
            external_id: None,
            cardnumber: "00012345".to_owned(),
            surname: "Lima".to_owned(),
            first_name: Some("Bia".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: Some("bia@example.org".to_owned()),
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 20),
            expires: Some(jiff::Zoned::now().date() + 5.days()),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron,
            password_hash: Some(hash_password(PASSWORD).unwrap()),
        }),
    );
    store.shutdown().unwrap();
}

fn status(response: &str) -> u16 {
    response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap()
}

fn csrf(page: &str) -> &str {
    between(page, "name=\"csrf\" value=\"", '"')
}

/// The `Cookie:` line that sends back the cookie `name` the response set.
fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    let value = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {value}\r\n")
}

fn patron(address: SocketAddr) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let answer = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("{}{FORM}", cookie(&page, "elzevir_patron_csrf")),
        &format!("csrf={}&card=00012345&password={PASSWORD}", csrf(&page)),
    );
    cookie(&answer, "elzevir_patron")
}

/// Posts `fields` to `path` with the token of the session.
fn post(address: SocketAddr, (path, session): (&str, &str), token: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        path,
        &format!("{session}{FORM}"),
        &format!("csrf={token}{fields}"),
    )
}

/// Items 1 to 3: who may open the page, what it keeps, and what it refuses.
#[test]
fn the_staff_say_who_may_renew() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    assert_eq!(status(&request(address, "GET", RULE, &caio, "")), 403);
    let missing = "/equipe/leitores/categorias/99/renovacao";
    assert_eq!(status(&request(address, "GET", missing, &ana, "")), 404);

    let list = request(address, "GET", "/equipe/leitores/categorias", &ana, "");
    assert!(list.contains(&format!("href=\"{RULE}\"")), "{list}");
    let page = request(address, "GET", RULE, &ana, "");
    assert_eq!(status(&page), 200, "{page}");
    assert!(page.contains("Renewal by the patron: Aluno"), "{page}");
    assert!(
        page.contains("name=\"oferece\" value=\"1\" autofocus"),
        "{page}"
    );
    let token = csrf(&page).to_owned();

    // A value over its limit is refused, and what was typed stays.
    for (fields, reason) in [
        ("&oferece=1&antes=40000&recusa=Venha", "from 0 to 32,767"),
        ("&oferece=1&divida=muito&recusa=Venha", "as an amount"),
        (
            "&oferece=1&perguntas=1%0A2%0A3%0A4%0A5%0A6%0A7%0A8%0A9%0A10%0A11&recusa=Venha",
            "at most 10 questions",
        ),
    ] {
        let refused = post(address, (RULE, &ana), &token, fields);
        assert_eq!(status(&refused), 422, "{refused}");
        assert!(refused.contains(reason), "{reason}: {refused}");
        assert!(refused.contains(">Venha</textarea>"), "{refused}");
    }
    assert_eq!(status(&post(address, (RULE, &ana), "x", "")), 403);
    assert_eq!(status(&post(address, (RULE, &caio), &token, "")), 403);

    let saved = post(
        address,
        (RULE, &ana),
        &token,
        "&oferece=1&antes=15&depois=7&divida=12,50&perguntas=Mora+aqui%3F&recusa=",
    );
    assert_eq!(status(&saved), 303, "{saved}");
    let page = request(
        address,
        "GET",
        header(&saved, "location").unwrap(),
        &ana,
        "",
    );
    for kept in [
        "name=\"oferece\" value=\"1\" checked",
        "name=\"antes\" value=\"15\"",
        "name=\"depois\" value=\"7\"",
        "name=\"divida\" value=\"12,50\"",
        ">Mora aqui?</textarea>",
        "role=\"status\"",
    ] {
        assert!(page.contains(kept), "{kept}: {page}");
    }
    let history = request(
        address,
        "GET",
        "/equipe/leitores/categorias/1/historico",
        &ana,
        "",
    );
    assert!(
        history.contains("Renewal by the patron changed"),
        "{history}"
    );
}

/// Items 6 to 9: no button before the library offers it, then the page, the questions and
/// the new last day.
#[test]
fn a_patron_renews_from_the_account() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let bia = patron(address);
    let account = request(address, "GET", "/conta", &bia, "");
    assert!(!account.contains(PAGE), "{account}");
    let closed = request(address, "GET", PAGE, &bia, "");
    assert!(closed.contains("renewed at the library"), "{closed}");
    assert!(!closed.contains("name=\"csrf\" value=\"\""), "{closed}");

    let (ana, _) = sign_in(address, "ana", PASSWORD);
    let staff = request(address, "GET", RULE, &ana, "");
    let saved = post(
        address,
        (RULE, &ana),
        csrf(&staff),
        "&oferece=1&antes=30&perguntas=Mora+aqui%3F%0AEstuda+aqui%3F",
    );
    assert_eq!(status(&saved), 303, "{saved}");

    // The account links to the page; a visitor signs in first.
    let account = request(address, "GET", "/conta", &bia, "");
    assert!(account.contains(&format!("href=\"{PAGE}\"")), "{account}");
    let visitor = request(address, "GET", PAGE, "", "");
    assert_eq!(header(&visitor, "location"), Some("/conta/entrar"));
    let page = request(address, "GET", PAGE, &bia, "");
    assert_eq!(status(&page), 200, "{page}");
    assert_eq!(header(&page, "cache-control"), Some("no-store"), "{page}");
    for shown in ["bia@example.org", "not given", "Mora aqui?", "Estuda aqui?"] {
        assert!(page.contains(shown), "{shown}: {page}");
    }
    let token = csrf(&page).to_owned();
    let send = |token: &str, answers: &str| post(address, (PAGE, &bia), token, answers);

    assert_eq!(status(&send("x", "&resposta-0=sim&resposta-1=sim")), 403);
    let unanswered = send(&token, "&resposta-0=sim");
    assert_eq!(status(&unanswered), 422, "{unanswered}");
    assert!(unanswered.contains("Answer every question"), "{unanswered}");
    let no = send(&token, "&resposta-0=sim&resposta-1=nao");
    assert_eq!(status(&no), 200, "{no}");
    assert!(no.contains("has to be made at the library"), "{no}");

    let done = send(&token, "&resposta-0=sim&resposta-1=sim");
    assert_eq!(status(&done), 303, "{done}");
    let account = request(address, "GET", header(&done, "location").unwrap(), &bia, "");
    assert!(
        account.contains("Your enrolment was renewed until"),
        "{account}"
    );
    assert!(!account.contains(&format!("href=\"{PAGE}\"")), "{account}");
    // Pressed again from a page left open: too early, with the day it opens.
    let again = send(&token, "&resposta-0=sim&resposta-1=sim");
    assert_eq!(status(&again), 422, "{again}");
    assert!(again.contains("can be renewed here from"), "{again}");

    // The confirmation waits to be sent, once, and the library can change its text.
    let (caio, _) = sign_in(address, "caio", PASSWORD);
    let (eva, _) = sign_in(address, "eva", PASSWORD);
    let center = request(
        address,
        "GET",
        "/equipe/circulacao/central-de-avisos",
        &caio,
        "",
    );
    let confirmation = "Confirmation to who renewed their own enrolment";
    assert!(center.contains("1 e-mail notice waits"), "{center}");
    assert!(center.contains(confirmation), "{center}");
    let texts = request(address, "GET", "/equipe/admin/avisos", &eva, "");
    assert!(texts.contains(confirmation), "{texts}");
}
