// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks work at the session's active branch, and the pending work is counted there
//! (interface §22 items 2 and 14; evolution roadmap item W2-02, second part), with two
//! fictional branches.

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

/// The id of the branch called `name` in the header's menu.
fn branch_id(page: &str, name: &str) -> String {
    page.split_once(&format!("\">{name}</button>"))
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1
        .to_owned()
}

#[test]
fn the_desks_ask_no_branch_and_the_pending_work_follows_the_active_one() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    // An account that circulates and acts on holds, so the Circulation hub lists them.
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "res".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::Circulation,
                    Permission::Holds,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
    // One hold waiting for pickup at the annex.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let anexo: i64 = db
        .query_row("SELECT id FROM branches WHERE name = 'Anexo'", [], |row| {
            row.get(0)
        })
        .unwrap();
    db.execute(
        "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, found, waiting_since)
         SELECT ?1, instance_id, id, ?2, 0, '2026-12-01', '2026-12-01T10:00:00-03:00', 'W',
                '2026-12-02'
         FROM items ORDER BY id LIMIT 1",
        rusqlite::params![ana, anexo],
    )
    .unwrap();
    drop(db);
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");
    let hub = || request(address, "GET", "/equipe/modulo/circulacao", &res, "");
    let page = hub();
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let central = branch_id(&page, "Biblioteca Central");
    let anexo = anexo.to_string();
    // Start at the central branch, where nothing waits.
    let moved = |branch: &str| {
        request(
            address,
            "POST",
            "/equipe/unidade",
            &format!("{res}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&unidade={branch}&volta=/equipe"),
        )
    };
    assert_status(&moved(&central), 303);
    let home = request(address, "GET", "/equipe", &res, "");
    assert!(!hub().contains("hold waiting for pickup"));
    assert!(!home.contains("hold on the shelf"), "{home}");

    // At the annex the hold is counted, on the home and on the hub, and the line opens the
    // list at the annex, which lists what was counted.
    assert_status(&moved(&anexo), 303);
    let page = hub();
    let waiting = format!(r#"href="/equipe/circulacao/aguardando?biblioteca={anexo}""#);
    assert!(
        page.contains("1 hold waiting for pickup") && page.contains(&waiting),
        "{page}"
    );
    let home = request(address, "GET", "/equipe", &res, "");
    assert!(
        home.contains("1 hold on the shelf") && home.contains(&waiting),
        "{home}"
    );

    // No desk asks for the branch: the check-in desk and the patron record work at the
    // annex, and say so.
    for desk in [
        "/equipe/circulacao/devolucao".to_owned(),
        format!("/equipe/leitores/{ana}"),
    ] {
        let page = request(address, "GET", &desk, &res, "");
        assert_status(&page, 200);
        assert!(
            !page.contains(r#"<select id="checkin-desk""#)
                && !page.contains(r#"<select id="checkout-desk""#)
                && page.contains(r#"<span class="desk-branch">Desk at Anexo</span>"#),
            "{page}"
        );
        assert_eq!(selected_desk(&page), anexo, "{desk}");
    }
    drop(server);
}
