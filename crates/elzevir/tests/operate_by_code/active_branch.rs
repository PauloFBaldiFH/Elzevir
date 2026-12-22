// SPDX-License-Identifier: GPL-3.0-or-later
//! The session's active branch, with two fictional branches (interface §22 item 2;
//! docs/specs/operations/staff-profiles.md, items 50 to 55; evolution roadmap item W2-02).

use std::net::SocketAddr;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, StaffDirectory, hash_password, with_split_out};

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

/// The branch the header shows, as its menu or its plain name.
pub(super) fn header_branch(page: &str) -> &str {
    page.split_once(r#"<span class="branch-name">"#)
        .unwrap()
        .1
        .split_once("</span>")
        .unwrap()
        .0
}

/// The id of the branch called `name` in the header's menu.
pub(super) fn branch_id<'a>(page: &'a str, name: &str) -> &'a str {
    page.split_once(&format!("\">{name}</button>"))
        .unwrap()
        .0
        .rsplit_once("value=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
}

/// Sends the header's change of branch and returns the answer.
pub(super) fn choose(
    address: SocketAddr,
    cookie: &str,
    token: &str,
    branch: &str,
    back: &str,
) -> String {
    request(
        address,
        "POST",
        "/equipe/unidade",
        &format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&unidade={branch}&volta={back}"),
    )
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
}

/// The `staff.active_branch` rows of the audit log, oldest first, as (actor, command).
fn recorded(data: &std::path::Path) -> Vec<(Option<i64>, String)> {
    let store = open(data);
    let rows = store
        .readers()
        .read(|connection| {
            let mut statement = connection.prepare(
                "SELECT actor, command FROM audit_log
                 WHERE kind = 'staff.active_branch' ORDER BY seq",
            )?;
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    store.shutdown().unwrap();
    rows
}

#[test]
fn the_session_works_at_one_branch_the_header_shows_and_changes() {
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
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");

    // A new account starts at the first branch, which the desk selects too (items 51, 54).
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_status(&desk, 200);
    let first = header_branch(&desk).to_owned();
    let (central, anexo) = (
        branch_id(&desk, "Biblioteca Central").to_owned(),
        branch_id(&desk, "Anexo").to_owned(),
    );
    let first_id = if first == "Anexo" { &anexo } else { &central };
    assert_eq!(selected_desk(&desk), first_id, "{desk}");
    let (other, other_id) = if first == "Anexo" {
        ("Biblioteca Central", central.clone())
    } else {
        ("Anexo", anexo.clone())
    };
    let token = csrf(&desk).to_owned();

    // Choosing the branch the session is at writes nothing.
    let same = choose(address, &cir, &token, first_id, "/equipe/acervo");
    assert_status(&same, 303);

    // The change goes back to the screen it came from, and the header and the desk follow.
    let moved = choose(address, &cir, &token, &other_id, "/equipe/acervo%3Fq%3Dx");
    assert_status(&moved, 303);
    assert_eq!(location(&moved), "/equipe/acervo?q=x");
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_eq!(header_branch(&desk), other);
    assert_eq!(selected_desk(&desk), other_id, "{desk}");
    let home = request(address, "GET", "/equipe/barra?escopo=", &cir, "");
    assert_eq!(header_branch(&home), other);

    // A form that names another site goes back home; a forged token is refused.
    let away = choose(
        address,
        &cir,
        &token,
        first_id,
        "https%3A%2F%2Fexample.org%2F",
    );
    assert_eq!(location(&away), "/equipe");
    assert_status(&choose(address, &cir, "forged", &other_id, "/equipe"), 403);

    // A branch that does not exist is refused, and the session stays where it was.
    let gone = choose(address, &cir, &token, "999", "/equipe/acervo");
    assert_status(&gone, 409);
    assert!(
        gone.contains("Branch number 999 does not exist")
            && gone.contains(&format!("This session stays at {first}."))
            && gone.contains(r#"<a href="/equipe/acervo" autofocus>"#),
        "{gone}"
    );

    // A new session of the same account starts where it last chose (item 51).
    let again = sign_in(address, "cir");
    let home = request(address, "GET", "/equipe/barra?escopo=", &again, "");
    assert_eq!(header_branch(&home), first);

    // Each change is in the account's History, as the account's own command (item 53).
    let adm = sign_in(address, "adm");
    let history = request(
        address,
        "GET",
        &format!("/equipe/admin/perfis/contas/{cir_id}/historico"),
        &adm,
        "",
    );
    assert_status(&history, 200);
    assert!(
        history.contains(&format!("Active branch changed to {other}"))
            && history.contains(&format!("Active branch changed to {first}")),
        "{history}"
    );
    drop(server);

    let rows = recorded(data.path());
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|(actor, _)| *actor == Some(cir_id)));
    let first_change: serde_json::Value = serde_json::from_str(&rows[0].1).unwrap();
    assert_eq!(
        first_change["Staff"]["ActiveBranch"],
        serde_json::json!({"staff": cir_id, "from": null, "to": other_id.parse::<i64>().unwrap()})
    );
}

#[test]
fn with_one_branch_the_header_names_it_and_offers_no_change() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let bar = request(address, "GET", "/equipe/barra?escopo=", &cir, "");
    assert_eq!(header_branch(&bar), "Biblioteca Central");
    assert!(
        !bar.contains("/equipe/unidade") && !bar.contains("branch-menu"),
        "{bar}"
    );
    drop(server);
}
