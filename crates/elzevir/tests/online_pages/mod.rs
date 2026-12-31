// SPDX-License-Identifier: GPL-3.0-or-later
//! The agreements, platforms, and packages of electronic resources on the staff pages
//! (docs/specs/acquisitions/electronic-resources.md, sections 2 to 5; evolution roadmap
//! item W7-04). Every vendor and person is fictional.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::cash_pages::{Person, never, says};
use super::{Server, assert_status, library, sign_in, start, value_of};
use crate::store_access::{open, submit};

const HOME: &str = "/equipe/acervo-online";
const AGREEMENTS: &str = "/equipe/acervo-online/acordos";
const PLATFORMS: &str = "/equipe/acervo-online/plataformas";
const PACKAGES: &str = "/equipe/acervo-online/pacotes";

/// `all` may do everything, `sees` sees packages only, and `lends` only lends.
fn served(data: &Path) -> (Server, [Person; 3]) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
        (
            "sees",
            vec![Permission::StaffInterface, Permission::OnlineCollectionView],
        ),
        (
            "lends",
            vec![Permission::StaffInterface, Permission::OperateDesk],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions.into_iter().collect(),
            }),
        );
    }
    store.shutdown().unwrap();
    let (server, address) = start(data);
    let people = ["all", "sees", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people)
}

#[test]
fn the_online_collection_is_kept_and_leaves_with_its_module() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, sees, lends]) = served(data.path());
    for page in [HOME, AGREEMENTS, PLATFORMS, PACKAGES] {
        assert_status(&all.get(page), 404);
    }
    assert_status(&all.switch_module("electronic_resources", true), 303);
    says(
        &all.get(HOME),
        &["No agreement has a date close by.", "Agreements (0)"],
    );
    let token = all.token();

    // A period that ends before it starts is explained, and what was typed stays.
    let new = format!("{AGREEMENTS}/novo");
    let typed = |end: &str| {
        format!(
            "csrf={token}&acao=salvar&nome=Base+Fict%C3%ADcia&estado=active&intencao=unsaid\
             &periodo-1-inicio=2020-01-01&periodo-1-fim={end}"
        )
    };
    let refused = all.post(&new, &typed("2019-01-01"));
    says(
        &refused,
        &[
            "Period 1 ends before it starts.",
            "value=\"Base Fictícia\"",
            "value=\"2019-01-01\"",
        ],
    );
    // Without JavaScript another line comes from the server.
    let longer = all.post(
        &new,
        &format!("csrf={token}&acao=mais-periodo&nome=Base&periodo-1-inicio=2020-01-01"),
    );
    says(&longer, &["name=\"periodo-2-inicio\"", "value=\"Base\""]);

    let page = all.done(&new, &typed("2020-12-31"));
    says(
        &page,
        &["The agreement was created.", "value=\"2020-12-31\""],
    );
    says(
        &all.get(HOME),
        &["Base Fictícia", "is still active", "Agreements (1)"],
    );
    says(&all.get(AGREEMENTS), &["Base Fictícia", "Active"]);

    let page = all.done(
        &format!("{PLATFORMS}/nova"),
        &format!(
            "csrf={token}&acao=salvar&nome=Plataforma+Fict%C3%ADcia\
             &endereco=https%3A%2F%2Fplataforma.example&em_uso=1"
        ),
    );
    says(&page, &["The platform was created."]);
    let page = all.done(
        &format!("{PACKAGES}/novo"),
        &format!(
            "csrf={token}&acao=salvar&nome=Peri%C3%B3dicos&plataforma=1&conteudo=journals\
             &escolha=whole&acordo-1=1&em_uso=1"
        ),
    );
    says(&page, &["The package was created."]);
    says(
        &all.get(&format!("{AGREEMENTS}/1/historico")),
        &["Base Fictícia", "all"],
    );
    let agreement = all.get(&format!("{AGREEMENTS}/1"));
    let refused = all.post(
        &format!("{AGREEMENTS}/1"),
        &format!(
            "csrf={token}&acao=apagar&versao={}",
            value_of(&agreement, "versao")
        ),
    );
    says(&refused, &["package"]);

    // Who only sees packages is not told what they were agreed under.
    let package = sees.get(&format!("{PACKAGES}/1"));
    says(&package, &["Periódicos", "Plataforma Fictícia"]);
    never(&package, &["Base Fictícia", "value=\"salvar\""]);
    never(&sees.get(HOME), &["Base Fictícia"]);
    for page in [AGREEMENTS, &format!("{AGREEMENTS}/1")] {
        assert_status(&sees.get(page), 403);
    }
    assert_status(&sees.post(&format!("{PACKAGES}/novo"), "csrf=x"), 403);
    assert_status(&lends.get(HOME), 403);

    assert_status(&all.switch_module("electronic_resources", false), 303);
    assert_status(&all.get(&format!("{PACKAGES}/1")), 404);
    drop(server);
}
