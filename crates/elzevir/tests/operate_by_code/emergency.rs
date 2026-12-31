// SPDX-License-Identifier: GPL-3.0-or-later
//! Emergency access on the page of a staff account
//! (docs/specs/operations/staff-profiles.md, items 62 to 67).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, StaffDirectory, hash_password, with_split_out};

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, sign_in, start};

#[test]
fn an_account_is_marked_and_the_last_mark_stays() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "adm".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [Permission::StaffInterface, Permission::StaffAccounts].into(),
            ),
        }),
    );
    let id = |login: &str| store.by_login(login).unwrap().unwrap().id.0;
    let (cir_id, adm_id) = (id("cir"), id("adm"));
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let (cir, adm) = (sign_in(address, "cir"), sign_in(address, "adm"));

    let account = |id: i64| format!("/equipe/admin/perfis/contas/{id}");
    let page = request(address, "GET", &account(adm_id), &adm, "");
    assert_status(&page, 200);
    assert!(
        page.contains("This account is not an emergency access."),
        "{page}"
    );
    let token = csrf(&page).to_owned();
    let send = |id: i64, session: &str, token: &str, action: &str| {
        request(
            address,
            "POST",
            &format!("{}/emergencia", account(id)),
            &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&action={action}"),
        )
    };

    // Who does not manage accounts, a wrong token and an unknown action change nothing.
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_status(&send(adm_id, &cir, csrf(&desk), "mark"), 403);
    assert_status(&send(adm_id, &adm, "forged", "mark"), 403);
    assert_status(&send(adm_id, &adm, &token, "other"), 400);
    assert_status(&send(9_999, &adm, &token, "mark"), 404);
    let refused = send(cir_id, &adm, &token, "mark");
    assert_status(&refused, 409);
    assert!(refused.contains("must be active, have a password"));

    assert_status(&send(adm_id, &adm, &token, "mark"), 303);
    let saved = format!("{}?feito=emergencia", account(adm_id));
    let page = request(address, "GET", &saved, &adm, "");
    assert!(
        page.contains("Emergency access saved.")
            && page.contains("This account is an emergency access."),
        "{page}"
    );
    let list = request(address, "GET", "/equipe/admin/perfis", &adm, "");
    assert!(list.contains("Emergency access · Active"), "{list}");

    let unmarked = send(adm_id, &adm, &token, "unmark");
    assert_status(&unmarked, 409);
    assert!(unmarked.contains("this is the last account with emergency access"));
    let history = format!("{}/historico", account(adm_id));
    let history = request(address, "GET", &history, &adm, "");
    assert!(history.contains("Marked as emergency access"), "{history}");
}
