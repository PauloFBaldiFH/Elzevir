// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the status an Item gets when it passes the desk, on the page of the status
//! names, and what the return says of it (docs/specs/circulation/lost-items.md, items 2a and 2b).

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};

use crate::store_access::lend_first_item;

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

/// Where an Item is kept once it passes the desk (lost-items.md, item 2b).
#[test]
fn a_returned_item_goes_where_the_library_says() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    balcao(data.path());
    let file = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    file.execute_batch(
        "INSERT INTO sublocations (id, branch_id, name)
             SELECT 91, home_branch, 'Cart' FROM items WHERE barcode = '0001';",
    )
    .unwrap();
    let branch: i64 = file
        .query_row(
            "SELECT home_branch FROM items WHERE barcode = '0001'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(file);
    let (server, address) = start(data.path());
    let page = "/equipe/circulacao/situacoes";
    let form =
        |cookie: &str| format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let own = sign_in(address, "balcao");
    let shown = request(address, "GET", page, &own, "");
    assert!(
        shown.contains("No rule: returning and lending leave the Item in its location."),
        "{shown}"
    );
    let token = csrf(&shown).to_owned();
    let send = |fields: &str| {
        request(
            address,
            "POST",
            "/equipe/circulacao/situacoes/lugares",
            &form(&own),
            &format!("csrf={token}&momento=devolucao&{fields}"),
        )
    };
    // What was chosen stays when it is refused.
    let refused = send(&format!("de={branch}:91&para=91&passagem=1"));
    assert_status(&refused, 422);
    assert!(
        refused.contains("The rule sends the Items to the location they already have.")
            && refused.contains(&format!(r#"<option value="{branch}:91" selected>"#))
            && refused.contains(r#"name="passagem" value="1" checked"#),
        "{refused}"
    );
    let saved = send(&format!("de={branch}:todos&para=91&passagem=1"));
    assert_status(&saved, 200);
    assert!(saved.contains("<td>Cart, in passing</td>"), "{saved}");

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
        returned.contains("The Item goes from") && returned.contains("to \"Cart\"")
            || returned.contains("to &#34;Cart&#34;"),
        "{returned}"
    );
    // Who does not change circulation rules reads them, and the server refuses a change.
    let blocked = request(
        address,
        "POST",
        "/equipe/circulacao/situacoes/lugares",
        &form(&cir),
        &format!("csrf={cir_token}&momento=devolucao&de={branch}:todos&remove=1"),
    );
    assert_status(&blocked, 403);
    let removed = send(&format!("de={branch}:todos&remove=1"));
    assert_status(&removed, 200);
    assert!(
        removed.contains("No rule: returning and lending leave the Item in its location."),
        "{removed}"
    );
    drop(server);
}

/// The Items whose loans are not renewed (renewal.md, item 9b).
#[test]
fn the_library_lists_what_is_not_renewed() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    balcao(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-11-19T10:00:00-03:00");
    store.shutdown().unwrap();
    let file = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    file.execute_batch(
        "INSERT INTO collections (id, branch_id, name)
             SELECT 91, home_branch, 'New books' FROM items WHERE barcode = '0001';
         UPDATE items SET collection_id = 91 WHERE barcode = '0001';",
    )
    .unwrap();
    drop(file);
    let (server, address) = start(data.path());
    let path = "/equipe/circulacao/situacoes/renovacao";
    let form =
        |cookie: &str| format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let own = sign_in(address, "balcao");
    let shown = request(address, "GET", "/equipe/circulacao/situacoes", &own, "");
    assert!(
        shown.contains("None: every loan is renewed as the circulation rules say.")
            && shown.contains(r#"<optgroup label="Collections">"#)
            && shown.contains(r#"<option value="not_for_loan:-1">"#),
        "{shown}"
    );
    let token = csrf(&shown).to_owned();
    let send = |fields: &str| {
        request(
            address,
            "POST",
            path,
            &form(&own),
            &format!("csrf={token}&{fields}"),
        )
    };
    assert_status(&send("itens=estante:1"), 422);
    let refused = send("itens=colecao:404");
    assert_status(&refused, 422);
    assert!(
        refused.contains("The library no longer has this collection, location or policy."),
        "{refused}"
    );
    let saved = send("itens=colecao:91");
    assert_status(&saved, 200);
    assert!(
        saved.contains("<li>Items of the collection New books ("),
        "{saved}"
    );

    // The desk says why, and from which list.
    let cir = sign_in(address, "cir");
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, "");
    let (cir_token, desk) = (csrf(&record).to_owned(), selected_desk(&record).to_owned());
    let renewal = request(
        address,
        "POST",
        "/equipe/circulacao/renovacao",
        &form(&cir),
        &format!("csrf={cir_token}&barcode=0001&desk={desk}"),
    );
    assert!(
        renewal.contains("The library does not renew Items like this one.")
            && renewal.contains("Items of the collection New books (")
            && renewal.contains("return it by the due date"),
        "{renewal}"
    );
    // Who does not change circulation rules reads the list, and the server refuses a change.
    let blocked = request(
        address,
        "POST",
        path,
        &form(&cir),
        &format!("csrf={cir_token}&itens=colecao:91&remove=1"),
    );
    assert_status(&blocked, 403);
    let removed = send("itens=colecao:91&remove=1");
    assert_status(&removed, 200);
    assert!(
        removed.contains("None: every loan is renewed as the circulation rules say."),
        "{removed}"
    );
    drop(server);
}

#[test]
fn the_numbers_of_restricted_have_names_that_the_item_batches_offer() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "rara".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: Permission::ALL.into_iter().collect(),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let own = sign_in(address, "rara");
    let form = format!("{own}Content-Type: application/x-www-form-urlencoded\r\n");
    let page = "/equipe/circulacao/situacoes";
    let shown = request(address, "GET", page, &own, "");
    assert!(shown.contains("Restricted"), "{shown}");
    let token = csrf(&shown).to_owned();
    for (number, label) in [(1, "Consulta+autorizada"), (2, "Obra+rara")] {
        let body = format!("csrf={token}&kind=restricted&number={number}&label={label}");
        assert_status(&request(address, "POST", page, &form, &body), 200);
    }
    let part = |name: &str, value: &str| {
        format!(
            "--elzevir-test\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
    };
    let body = [
        part("csrf", &token),
        part("kind", "barcodes"),
        part("list", "0001"),
        "--elzevir-test--\r\n".to_owned(),
    ]
    .concat();
    let read = request(
        address,
        "POST",
        "/equipe/acervo/exemplares/lote/leitura",
        &format!("{own}Content-Type: multipart/form-data; boundary=elzevir-test\r\n"),
        &body,
    );
    assert_status(&read, 200);
    assert!(
        read.contains(
            r#"<option value="1">Consulta autorizada</option><option value="2">Obra rara</option>"#
        ),
        "{read}"
    );
    // A rule of renewal and an inventory are about the other four, as in Koha.
    let rules = request(address, "GET", page, &own, "");
    assert!(!rules.contains("restricted:1"), "{rules}");
    drop(server);
}
