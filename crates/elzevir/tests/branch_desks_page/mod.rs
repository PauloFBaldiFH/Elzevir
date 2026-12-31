// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks of a branch: registered under Administration, chosen by each computer in the
//! header, and told wherever a hold waits (docs/specs/circulation/branch-desks.md).

use std::net::SocketAddr;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};

use super::hold_cancellation_requests::waiting;
use super::store_access::{open, submit};
use super::{assert_status, csrf, patron_sign_in, request, sign_in};

const REGISTER: &str = "/equipe/admin/balcoes";
const CHOICE: &str = "/equipe/balcao";
const RETURNS: &str = "/equipe/circulacao/devolucao";

fn post(address: SocketAddr, cookie: &str, path: &str, fields: &str) -> String {
    let token = csrf(&request(address, "GET", RETURNS, cookie, "")).to_owned();
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&{fields}");
    request(address, "POST", path, &headers, &body)
}

/// Who writes the rules of circulation registers the desks, and is refused with the reason.
fn the_desks_are_registered(address: SocketAddr, pol: &str) {
    let empty = request(address, "GET", REGISTER, pol, "");
    assert_status(&empty, 200);
    assert!(empty.contains("There is no desk yet."), "{empty}");
    for name in ["T%C3%A9rreo", "Primeiro+andar"] {
        let made = post(address, pol, REGISTER, &format!("unidade=1&nome={name}"));
        assert_status(&made, 200);
        assert!(made.contains("Desk saved."), "{made}");
    }
    let taken = post(address, pol, REGISTER, "unidade=1&nome=t%C3%A9rreo");
    assert_status(&taken, 422);
    assert!(
        taken.contains("already has a desk called “térreo”") && taken.contains(r#"value="térreo""#),
        "{taken}"
    );
    let away = post(address, pol, REGISTER, "unidade=2&nome=Balc%C3%A3o");
    assert_status(&away, 200);
    // A form that asks for two things is none.
    assert_status(
        &post(address, pol, REGISTER, "balcao=1&unidade=1&nome=X"),
        400,
    );
}

#[test]
fn each_computer_is_at_a_desk_and_the_hold_waits_there() {
    let data = tempfile::tempdir().unwrap();
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "pol".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: with_split_out(
                [
                    Permission::CirculationPolicy,
                    Permission::StaffInterface,
                    Permission::OperateDesk,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
    let (server, address, _) = waiting(data.path(), None);
    let pol = sign_in(address, "pol");
    the_desks_are_registered(address, &pol);

    let cir = sign_in(address, "cir");
    assert_status(&request(address, "GET", REGISTER, &cir, ""), 403);
    // The branch with one desk has nothing to choose.
    let annex = request(address, "GET", RETURNS, &cir, "");
    assert!(!annex.contains(r#"action="/equipe/balcao""#), "{annex}");
    assert_status(&post(address, &cir, "/equipe/unidade", "unidade=1"), 303);
    let central = request(address, "GET", RETURNS, &cir, "");
    assert!(
        central.contains("Biblioteca Central · no desk chosen</span>"),
        "{central}"
    );
    let nowhere = post(address, &cir, RETURNS, "desk=1&barcode=0001");
    assert!(nowhere.contains("this computer is at none"), "{nowhere}");

    // A desk of another branch is refused; one of this branch stays with the browser.
    let elsewhere = post(address, &cir, CHOICE, &format!("balcao=3&volta={RETURNS}"));
    assert_status(&elsewhere, 409);
    assert!(
        elsewhere.contains("The desk was not chosen") && !elsewhere.contains("elzevir_desk="),
        "{elsewhere}"
    );
    let chosen = post(address, &cir, CHOICE, &format!("balcao=1&volta={RETURNS}"));
    assert_status(&chosen, 303);
    assert!(
        chosen.contains("elzevir_desk=1; ") && chosen.contains("Max-Age=31536000"),
        "{chosen}"
    );
    let ground = cir.replace("\r\n", "; elzevir_desk=1\r\n");
    let read = post(address, &ground, RETURNS, "desk=1&barcode=0001");
    assert!(
        read.contains("Biblioteca Central · Térreo</span>")
            && read.contains("It waits at the desk Térreo."),
        "{read}"
    );
    let list = request(address, "GET", "/equipe/circulacao/aguardando", &cir, "");
    assert!(list.contains("Biblioteca Central, Térreo"), "{list}");
    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains("Biblioteca Central, Térreo"), "{account}");

    // The page says who waits there before the desk is deleted, and after.
    let before = request(address, "GET", REGISTER, &pol, "");
    assert!(before.contains("1 hold waits here"), "{before}");
    let gone = post(address, &pol, REGISTER, "balcao=1&apagar=1");
    assert!(gone.contains("Desk deleted. 1 hold"), "{gone}");
    let away = post(address, &cir, CHOICE, "balcao=");
    assert_status(&away, 303);
    assert!(away.contains("elzevir_desk=; "), "{away}");
    drop(server);
}
