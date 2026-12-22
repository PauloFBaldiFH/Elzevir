// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the status an Item gets when it passes the desk, on the page of the status
//! names, and what the return says of it (docs/specs/circulation/lost-items.md, item 2a).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};

use super::{
    assert_status, csrf, library, open, request, selected_desk, sign_in, start, stock, submit,
};

/// Creates the account `balcao`, which changes the rules of circulation.
fn balcao(data: &std::path::Path) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "balcao".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::StaffInterface,
                    Permission::CirculationBackOffice,
                    Permission::CirculationPolicy,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
}

#[test]
fn a_rule_of_the_desk_is_written_applied_at_the_return_and_taken_out() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    balcao(data.path());
    let (server, address) = start(data.path());
    let page = "/equipe/circulacao/situacoes";
    let rules = "/equipe/circulacao/situacoes/balcao";
    let own = sign_in(address, "balcao");
    let form =
        |cookie: &str| format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let shown = request(address, "GET", page, &own, "");
    assert_status(&shown, 200);
    assert!(shown.contains("No rule: returning and lending"), "{shown}");
    let token = csrf(&shown).to_owned();
    let send = |fields: &str| {
        request(
            address,
            "POST",
            rules,
            &form(&own),
            &format!("csrf={token}&policy=0&{fields}"),
        )
    };
    // Refused with what to choose, and what was chosen stays.
    let refused = send("momento=emprestimo&from=1&to=avisar");
    assert_status(&refused, 422);
    assert!(
        refused.contains("When an Item is lent, the rule must give a status")
            && refused.contains(r#"<option value="emprestimo" selected>"#)
            && refused.contains(r#"<option value="avisar" selected>"#),
        "{refused}"
    );
    let saved = send("momento=devolucao&from=0&to=1");
    assert_status(&saved, 200);
    assert!(
        saved.contains("Rules of the desk saved.")
            && saved.contains("<td>The Item is returned</td>"),
        "{saved}"
    );
    // The return says what changed.
    let cir = sign_in(address, "cir");
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, "");
    let (cir_token, desk) = (csrf(&record).to_owned(), selected_desk(&record).to_owned());
    let returned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form(&cir),
        &format!("csrf={cir_token}&barcode=0001&desk={desk}"),
    );
    assert_status(&returned, 200);
    assert!(
        returned.contains("The status of the Item changed from")
            && returned.contains("Not for loan (1)"),
        "{returned}"
    );
    // Who does not change circulation rules reads them, and the server refuses a change.
    let read = request(address, "GET", page, &cir, "");
    assert!(
        read.contains("<td>The Item is returned</td>") && !read.contains(rules),
        "{read}"
    );
    let blocked = request(
        address,
        "POST",
        rules,
        &form(&cir),
        &format!("csrf={cir_token}&policy=0&momento=devolucao&from=1&to=0"),
    );
    assert_status(&blocked, 403);
    let removed = send("momento=devolucao&from=0&remove=1");
    assert_status(&removed, 200);
    assert!(
        removed.contains("No rule: returning and lending"),
        "{removed}"
    );
    drop(server);
}

#[test]
fn the_statuses_that_fill_no_hold_are_listed_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    balcao(data.path());
    let (server, address) = start(data.path());
    let own = sign_in(address, "balcao");
    let shown = request(address, "GET", "/equipe/circulacao/situacoes", &own, "");
    assert!(
        shown.contains("None: every status below zero fills holds."),
        "{shown}"
    );
    let token = csrf(&shown).to_owned();
    let send = |fields: &str| {
        request(
            address,
            "POST",
            "/equipe/circulacao/situacoes/balcao",
            &format!("{own}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&momento=reservas&{fields}"),
        )
    };
    // What was typed stays when it is refused.
    let refused = send("from=2");
    assert_status(&refused, 422);
    assert!(
        refused.contains("Only a status below zero") && refused.contains(r#"value="2" autofocus"#),
        "{refused}"
    );
    let listed = send("from=-7");
    assert_status(&listed, 200);
    assert!(
        listed.contains("Fill holds again: Not for loan (-7)"),
        "{listed}"
    );
    let back = send("from=-7&remove=1");
    assert_status(&back, 200);
    assert!(
        back.contains("None: every status below zero fills holds."),
        "{back}"
    );
    drop(server);
}
