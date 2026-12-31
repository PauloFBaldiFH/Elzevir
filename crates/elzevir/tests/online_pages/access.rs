// SPDX-License-Identifier: GPL-3.0-or-later
//! The online access of the record on the OPAC, from the package to the page
//! (docs/specs/acquisitions/electronic-resources.md, section 8; evolution roadmap item
//! W7-05). ADR 0044 asks for this proof: who is not of the audience never receives the
//! address, in HTML or in JSON.

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::super::{patron_sign_in, start_with_password, stock};
use super::*;

const RECORD: &str = "/record/1";
const SECRET: &str = "revistas.example";
const TITLE: &str = "/equipe/acervo-online/titulos/1";

/// What an anonymous visitor reads at `path`.
fn visit(all: &Person, path: &str, headers: &str) -> String {
    plain(&super::super::send(all.address, "GET", path, headers, ""))
}

const DETAILS: &str =
    "&acao=salvar&nome=Pacote&plataforma=1&conteudo=journals&escolha=whole&em_uso=1";

/// A platform, a package for everybody with one title, and the tie to the record.
fn a_tied_title(all: &Person, token: &str) {
    assert_status(&all.switch_module("electronic_resources", true), 303);
    all.done(
        &format!("{PLATFORMS}/nova"),
        &format!(
            "csrf={token}&acao=salvar&nome=Interna&nome_publico=Revistas+do+Vale\
             &endereco=https%3A%2F%2F{SECRET}%2F&em_uso=1"
        ),
    );
    let package = format!("{PACKAGES}/1");
    all.done(
        &format!("{PACKAGES}/novo"),
        &format!("csrf={token}{DETAILS}&publico=todos"),
    );
    let file = format!("{package}/titulos/arquivo");
    let rows = format!(
        "publication_title\tdate_first_issue_online\ttitle_url\r\n\
         Dom Casmurro\t1998\thttps://{SECRET}/dom"
    );
    assert_status(&send_file(all, &file, token, &rows), 303);
    all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    let page = all.done(TITLE, &format!("csrf={token}&acao=ligar&registro=1"));
    says(&page, &["Anybody can open it.", "Issues: since 1998."]);
}

#[test]
fn a_subscribed_title_opens_for_whom_it_is_and_nobody_else_gets_the_address() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "all".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.iter().copied().collect(),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data.path(), ana);
    let all = Person {
        address,
        session: sign_in(address, "all"),
    };
    never(&visit(&all, RECORD, ""), &["Online access"]);

    let token = all.token();
    a_tied_title(&all, &token);
    let package = format!("{PACKAGES}/1");

    let open_to_all = visit(&all, RECORD, "");
    says(
        &open_to_all,
        &[
            "Online access",
            "href=\"https://revistas.example/dom\"",
            "Revistas do Vale",
            "since 1998",
        ],
    );
    assert_eq!(open_to_all.matches("id=\"acesso-online\"").count(), 1);
    let results = visit(&all, "/search?q=casmurro", "");
    says(&results, &["href=\"/record/1#acesso-online\""]);
    never(&results, &[SECRET]);

    // For a category: who did not sign in reads for whom it is, and where to sign in.
    let change = |audience: &str| {
        let version = value_of(&all.get(&package), "versao");
        let form = format!("csrf={token}{DETAILS}&versao={version}{audience}");
        all.post(&package, &form)
    };
    let refused = change("&publico=alguns");
    assert_status(&refused, 422);
    says(&refused, &["nobody is ticked"]);
    assert_status(&change("&publico=alguns&categoria-1=1"), 303);
    let closed = visit(&all, RECORD, "");
    says(
        &closed,
        &[
            "Only for Estudante.",
            "/conta/entrar?voltar=%2Frecord%2F1",
            "no-store",
        ],
    );
    let forged = "X-Elzevir-In-Library: 1\r\n";
    for (path, headers) in [
        (RECORD, ""),
        (RECORD, forged),
        ("/record/1.jsonld", ""),
        ("/record/1.ttl", ""),
        ("/record/1/export?format=ris", ""),
        ("/api/v1/records/1", ""),
        ("/search?q=casmurro", ""),
    ] {
        never(&visit(&all, path, headers), &[SECRET]);
    }
    let student = visit(&all, RECORD, &patron_sign_in(address));
    says(
        &student,
        &["href=\"https://revistas.example/dom\"", "no-store"],
    );

    // For the computers of the library: signing in does not help, and neither does it say so.
    assert_status(&change("&publico=alguns&publico-biblioteca=1"), 303);
    let student = visit(&all, RECORD, &patron_sign_in(address));
    says(&student, &["whoever is at a computer of the library"]);
    never(&student, &[SECRET]);
    never(&visit(&all, RECORD, ""), &["Sign in to see whether"]);

    // Out of use, or with the module off, the block is gone.
    let unused = DETAILS.replace("&em_uso=1", "");
    let version = value_of(&all.get(&package), "versao");
    all.done(
        &package,
        &format!("csrf={token}{unused}&versao={version}&publico=todos"),
    );
    never(&visit(&all, RECORD, ""), &["Online access"]);
    says(&all.get(TITLE), &["the package is out of use"]);
    assert_status(&change("&publico=todos"), 303);
    says(&visit(&all, RECORD, ""), &["Online access"]);
    assert_status(&all.switch_module("electronic_resources", false), 303);
    never(&visit(&all, RECORD, ""), &["Online access", SECRET]);
    drop(server);
}
