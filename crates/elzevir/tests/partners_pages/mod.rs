// SPDX-License-Identifier: GPL-3.0-or-later
//! The partner libraries on the staff pages (docs/specs/circulation/interlibrary-loan.md,
//! items 5 to 14; evolution roadmap item W6-03). Every library and person is fictional.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::cash_pages::{Person, never, says};
use super::{Server, assert_status, library, sign_in, start, value_of};
use crate::store_access::{open, submit};

const PARTNERS: &str = "/equipe/circulacao/parceiras";

/// `all` may do everything, and `lends` only lends.
fn served(data: &Path) -> (Server, [Person; 2]) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("all", Permission::ALL.to_vec()),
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
    let people = ["all", "lends"].map(|login| Person {
        address,
        session: sign_in(address, login),
    });
    (server, people)
}

#[test]
fn a_partner_is_added_changed_put_out_of_use_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, _]) = served(data.path());
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    says(&all.get(PARTNERS), &["There are no partner libraries yet."]);
    let token = all.token();
    let new = format!("{PARTNERS}/nova");
    let form = "nome=Biblioteca+Fict%C3%ADcia&codigo=BR-Fic&contato=Ana&empresta=sim&dias=30\
                &em_uso=sim";
    let page = all.done(&new, &format!("csrf={token}&acao=salvar&{form}"));
    says(
        &page,
        &[
            "Partner library added.",
            "value=\"BR-Fic\"",
            "value=\"30\"",
            "no request can be sent to it by e-mail",
        ],
    );
    let list = all.get(PARTNERS);
    says(
        &list,
        &[
            "1 partner library",
            "Biblioteca Fictícia",
            "<td>Books</td>",
            "<td>In use</td>",
        ],
    );
    says(
        &all.get(&format!("{PARTNERS}?q=nada")),
        &["No partner library has these words."],
    );

    // What is refused comes back as it was typed, and nothing is written.
    let one = format!("{PARTNERS}/1");
    let version = |page: &str| value_of(page, "versao").clone();
    let read = version(&page);
    let wrong = "nome=Outra&email=sem+arroba&copias=sim";
    let answer = all.post(
        &one,
        &format!("csrf={token}&acao=salvar&versao={read}&{wrong}"),
    );
    assert_status(&answer, 422);
    says(
        &answer,
        &[
            "sem arroba",
            "is not an e-mail address",
            "value=\"Outra\"",
            "data-warn-unsaved=\"typed\"",
        ],
    );
    let wrong = "nome=biblioteca+ficticia&dias=muitos";
    let answer = all.post(&new, &format!("csrf={token}&acao=salvar&{wrong}"));
    says(
        &answer,
        &["the days it lends for go from 1 to 365", "value=\"muitos\""],
    );
    let answer = all.post(
        &new,
        &format!("csrf={token}&acao=salvar&nome=biblioteca+ficticia"),
    );
    says(&answer, &["Biblioteca Fictícia", "already has this name"]);

    // Out of use: no box of the form is ticked.
    let out = format!("csrf={token}&acao=salvar&versao={read}&nome=Biblioteca+Fict%C3%ADcia");
    let page = all.done(&one, &out);
    says(&page, &["Partner library saved."]);
    says(
        &all.get(PARTNERS),
        &["<td>Out of use</td>", "Nothing; it only asks from you"],
    );
    let answer = all.post(&one, &out);
    assert_status(&answer, 422);
    says(
        &answer,
        &["somebody changed this partner library after you opened it"],
    );

    let delete = format!("csrf={token}&acao=apagar&versao={}", version(&page));
    says(&all.done(&one, &delete), &["Partner library deleted."]);
    assert_status(&all.get(&one), 404);
    says(
        &all.get(&format!("{one}/historico")),
        &[
            "Added as Biblioteca Fictícia",
            "Saved as Biblioteca Fictícia, out of use",
            "Deleted",
        ],
    );
    drop(server);
}

#[test]
fn who_does_not_keep_them_is_told_which_permission_it_takes() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, lends]) = served(data.path());
    assert_status(&lends.get(PARTNERS), 404);
    says(
        &all.get("/equipe/admin/modulos?modulo=interlibrary_loan"),
        &[
            "Interlibrary loan",
            "Circulation gains the pages of the requests between libraries",
        ],
    );
    assert_status(&all.switch_module("interlibrary_loan", true), 303);
    let reads = Person {
        address: lends.address,
        session: format!("{}Accept: text/html\r\n", lends.session),
    };
    for path in [PARTNERS.to_owned(), format!("{PARTNERS}/nova")] {
        let page = reads.get(&path);
        assert_status(&page, 403);
        says(&page, &["keep the partner libraries"]);
    }
    let hub = "/equipe/modulo/circulacao";
    never(&lends.get(hub), &[PARTNERS]);
    says(&all.get(hub), &[PARTNERS]);
    drop(server);
}
