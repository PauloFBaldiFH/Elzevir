// SPDX-License-Identifier: GPL-3.0-or-later
//! An account limited to one of two fictional branches: its page, the header, the desk and
//! the refusal (docs/specs/operations/staff-profiles.md, item 42a; evolution roadmap item
//! W2-06).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, StaffDirectory, hash_password, with_split_out};

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, sign_in, start, stock};
use super::active_branch::{branch_id, choose, header_branch};

#[test]
fn an_account_works_only_where_its_page_says() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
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
    let cir_id = store.by_login("cir").unwrap().unwrap().id.0;
    let adm_id = store.by_login("adm").unwrap().unwrap().id.0;
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let adm = sign_in(address, "adm");

    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    let first = header_branch(&desk).to_owned();
    let (central, anexo) = (
        branch_id(&desk, "Biblioteca Central").to_owned(),
        branch_id(&desk, "Anexo").to_owned(),
    );
    // The session is at the first branch; its account is limited to the other one.
    let (kept, kept_id, lost, lost_id) = if first == "Anexo" {
        ("Biblioteca Central", central, "Anexo", anexo)
    } else {
        ("Anexo", anexo, "Biblioteca Central", central)
    };
    let token = csrf(&desk).to_owned();

    let account = format!("/equipe/admin/perfis/contas/{cir_id}");
    let page = request(address, "GET", &account, &adm, "");
    assert_status(&page, 200);
    assert!(page.contains("Works at every branch."), "{page}");
    let manager_token = csrf(&page).to_owned();
    let limit = |path: &str, body: &str| {
        request(
            address,
            "POST",
            &format!("{path}/alcance"),
            &format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={manager_token}&{body}"),
        )
    };
    let empty = limit(&account, "reach=only");
    assert_status(&empty, 409);
    assert!(empty.contains("Tick at least one branch"), "{empty}");
    assert_status(&limit(&account, "reach=some"), 400);
    let saved = limit(&account, &format!("reach=only&branch={kept_id}"));
    assert_status(&saved, 303);
    let page = request(address, "GET", &account, &adm, "");
    assert!(page.contains(&format!("Works at: {kept}.")), "{page}");

    // The open session moves to the branch it may work at, with nothing left to choose.
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_status(&desk, 200);
    assert_eq!(header_branch(&desk), kept);
    let moved = choose(address, &cir, &token, &lost_id, "/equipe");
    assert_status(&moved, 409);
    assert!(
        moved.contains(&format!("This account does not work at {lost}.")),
        "{moved}"
    );

    // A desk that was open at the other branch is refused with the reason, and does nothing.
    let checkin = |desk: &str| {
        request(
            address,
            "POST",
            "/equipe/circulacao/devolucao",
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&desk={desk}&barcode=0001"),
        )
    };
    let refused = checkin(&lost_id);
    assert_status(&refused, 403);
    assert!(
        refused.contains("Operate the desk")
            && refused.contains(&format!("and not at {lost}"))
            && refused.contains(&format!("Works at: {kept}.")),
        "{refused}"
    );
    assert_status(&checkin(&kept_id), 200);

    // The change is in the account's History, and no account changes its own.
    let history = request(address, "GET", &format!("{account}/historico"), &adm, "");
    assert!(
        history.contains(&format!("Permissions limited to these branches: {kept}")),
        "{history}"
    );
    let own = format!("/equipe/admin/perfis/contas/{adm_id}");
    let page = request(address, "GET", &own, &adm, "");
    assert!(
        page.contains("another account that manages staff accounts changes where it works")
            && !page.contains(&format!("{own}/alcance")),
        "{page}"
    );
    let forged = limit(&own, "reach=everywhere");
    assert_status(&forged, 409);
}
