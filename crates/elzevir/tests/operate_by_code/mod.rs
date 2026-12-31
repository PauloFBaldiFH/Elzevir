// SPDX-License-Identifier: GPL-3.0-or-later
//! Operating by code: where the focus rests and where a refused code waits
//! (docs/specs/catalog/barcode-scan.md, items 12 to 19; evolution roadmap item W1-19).
//! The readings themselves, with a simulated barcode reader, are in
//! `e2e/operate-by-code.mjs`.

mod active_branch;
mod branch_work;
mod emergency;
mod found;
mod in_place;
mod reach;
mod repeated;
mod return_date;
mod strip;

use super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

/// The desk's field is empty and has the focus, and no button has it: a reader's Enter
/// would press the button (items 12 and 14).
pub(crate) fn the_field_has_the_focus(desk: &str) {
    assert!(
        desk.contains(
            r#"name="barcode" maxlength="64" autocomplete="off" value="" autofocus data-scan>"#
        ) && desk.contains(r#"<button type="submit">Return</button>"#)
            && desk.contains(r#"<button type="submit">Set aside for the hold</button>"#),
        "{desk}"
    );
}

#[test]
fn a_code_refused_pending_confirmation_leaves_the_field() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = super::open(data.path());
    super::store_access::lend_first_item(&store, ana, &repeated::before(60));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |op: &str, barcode: &str| {
        let body = format!("csrf={token}&op={op}&barcode={barcode}&desk={desk}");
        request(
            address,
            "POST",
            &format!("{record}/circulacao"),
            &form,
            &body,
        )
    };
    // Lending what the patron already has asks for confirmation: the code waits in a
    // line of its own, whose button carries it, and the field keeps the focus (item 13).
    let again = post("lend", "0001");
    assert_status(&again, 422);
    assert!(
        again.contains(r#"pending-code"><span class="pending-barcode">0001</span> <button type="submit" name="op" value="confirm:0001">Confirm and lend</button>"#)
            && again.contains(r#"name="barcode" maxlength="64" autocomplete="off" autofocus data-scan"#),
        "{again}"
    );
    // The next reading is handled by itself and dismisses the pending code.
    let unknown = post("lend", "9999");
    assert_status(&unknown, 422);
    assert!(!unknown.contains("pending-code"), "{unknown}");
    // Confirming sends the code its button carries, whatever the field holds.
    let confirmed = post("confirm%3A0001", "");
    assert!(!confirmed.contains("pending-code"), "{confirmed}");
    drop(server);
}

#[test]
fn the_header_announces_no_idle_shortcut_and_takes_the_focus_at_home() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let bar = request(address, "GET", "/equipe/barra?escopo=devolucao", &cir, "");
    // Every scope has its screen and its shortcut (item 19; W1-7); the lists' key is not
    // this account's.
    assert!(
        bar.contains("Return · Alt+D")
            && bar.contains("Renewal · Alt+R")
            && bar.contains("Authorities · Alt+A")
            && !bar.contains("coming soon")
            && !bar.contains("Alt+L")
            && !bar.contains("autofocus"),
        "{bar}"
    );
    // Home has no field of its own and starts in the header's field (item 16).
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        home.contains(r#"id="bar-query" value="" autofocus"#),
        "{home}"
    );
    drop(server);
}

/// The Renewal scope, once announced only as "coming soon", opens the renewal desk with the
/// code filled in and the focus after it; renewing needs `Enter` there, and an account
/// without circulation is refused at both steps (interface §22 items 2 and 3; W1-6).
#[test]
fn the_renewal_scope_opens_its_desk_with_the_code() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let sent = request(
        address,
        "GET",
        "/equipe/busca?escopo=renovacao&q=0001",
        &cir,
        "",
    );
    assert!(
        sent.starts_with("HTTP/1.0 303 ")
            && sent.contains("location: /equipe/circulacao/renovacao?codigo=0001"),
        "{sent}"
    );
    let desk = request(
        address,
        "GET",
        "/equipe/circulacao/renovacao?codigo=0001",
        &cir,
        "",
    );
    assert_status(&desk, 200);
    assert!(
        desk.contains(
            r#"name="barcode" maxlength="64" autocomplete="off" value="0001" autofocus data-scan"#
        ) && desk.contains(r#"value="renovacao" data-shortcut="r""#),
        "{desk}"
    );
    let lei = sign_in(address, "lei");
    for refused in [
        "/equipe/busca?escopo=renovacao&q=0001",
        "/equipe/circulacao/renovacao",
    ] {
        assert_status(&request(address, "GET", refused, &lei, ""), 403);
    }
    drop(server);
}
