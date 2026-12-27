// SPDX-License-Identifier: GPL-3.0-or-later
//! The session's active branch, with two fictional branches (interface §22 item 2;
//! docs/specs/operations/staff-profiles.md, items 50 to 61; evolution roadmap
//! items W2-02 and R-02).

use std::net::SocketAddr;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, StaffDirectory, hash_password, with_split_out};

use super::super::store_access::{open, submit};
use super::super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

const REGISTRIES: &str = "/equipe/admin/cadastros";
const CHOICES: &str = "/equipe/admin/escolhas";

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

/// Saves `value` for `choice` on the page of choices; each one carries its own version.
fn save_choice(address: SocketAddr, session: &str, choice: &str, value: &str) {
    let page = request(address, "GET", CHOICES, session, "");
    let version = page
        .split_once(&format!(r#"name="choice" value="{choice}""#))
        .and_then(|(before, _)| before.rsplit_once(r#"name="row_version" value=""#))
        .and_then(|(_, rest)| rest.split('"').next())
        .unwrap();
    let saved = request(
        address,
        "POST",
        CHOICES,
        &format!("{session}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "csrf={}&row_version={version}&choice={choice}&action=save&value={value}",
            csrf(&page)
        ),
    );
    assert_status(&saved, 303);
}

/// Signs in as "cir" with the branch chosen on the sign-in page, and returns the whole answer.
fn sign_in_at(address: SocketAddr, branch: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = page
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .and_then(|cookie| cookie.split(';').next())
        .unwrap();
    request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "csrf={}&login=cir&password=synthetic-password&unidade={branch}",
            csrf(&page)
        ),
    )
}

#[test]
fn a_session_starts_by_the_network_of_the_computer_or_at_the_branch_asked_for() {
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
                [
                    Permission::StaffInterface,
                    Permission::CatalogPolicy,
                    Permission::Cataloguing,
                    Permission::System,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let bar = request(address, "GET", "/equipe/barra?escopo=", &adm, "");
    let first = header_branch(&bar).to_owned();
    let other = if first == "Anexo" {
        "Biblioteca Central"
    } else {
        "Anexo"
    };
    let (first_id, other_id) = (branch_id(&bar, &first), branch_id(&bar, other));

    // The network of the other branch is this computer's, so the session starts there (Koha:
    // StaffLoginLibraryBasedOnIP, on).
    let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let page = request(address, "GET", REGISTRIES, &adm, "");
    let set = |network: &str| {
        let body = format!(
            "csrf={}&list=branches&id={other_id}&action=network&network={network}",
            csrf(&page)
        );
        request(address, "POST", REGISTRIES, &form, &body)
    };
    let wrong = set("desk+1");
    assert_status(&wrong, 422);
    assert!(wrong.contains("Type network addresses such as"), "{wrong}");
    assert_status(&set("127.0.*"), 303);
    let page = request(address, "GET", REGISTRIES, &adm, "");
    assert!(page.contains(r#"name="network" value="127.0.0.0/16""#));
    let started = |cookie: &str| {
        let bar = request(address, "GET", "/equipe/barra?escopo=", cookie, "");
        header_branch(&bar).to_owned()
    };
    assert_eq!(started(&sign_in(address, "cir")), other);

    // The sign-in asks for the branch (Koha: ForceLibrarySelection): none and one the account
    // cannot be at are refused, before and after the password.
    assert!(!request(address, "GET", "/equipe/login", "", "").contains("unidade"));
    save_choice(address, &adm, "staff.accounts.branch_by_network", "no");
    save_choice(address, &adm, "staff.accounts.ask_branch", "yes");
    let none = sign_in_at(address, "");
    assert_status(&none, 422);
    assert!(
        none.contains("Choose the branch where you will work.") && none.contains(r#"value="cir""#),
        "{none}"
    );
    let chosen = sign_in_at(address, first_id);
    assert_status(&chosen, 303);
    let cookie = chosen
        .lines()
        .filter_map(|line| line.strip_prefix("set-cookie: "))
        .find(|cookie| cookie.starts_with("elzevir_session="))
        .and_then(|cookie| cookie.split(';').next())
        .unwrap();
    assert_eq!(started(&format!("Cookie: {cookie}\r\n")), first);
    drop(server);
}

#[test]
fn the_rules_open_at_the_branch_of_the_session_when_the_library_chooses() {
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
                [
                    Permission::StaffInterface,
                    Permission::System,
                    Permission::CirculationPolicy,
                    Permission::NoticesPolicy,
                ]
                .into(),
            ),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let bar = request(address, "GET", "/equipe/barra?escopo=", &adm, "");
    let here = branch_id(&bar, header_branch(&bar)).to_owned();
    // The branch each page has open, in its own list of branches.
    let opened = |path: &str| {
        let page = request(address, "GET", path, &adm, "");
        assert_status(&page, 200);
        let (_, list) = page.split_once(r#"name="branch""#).unwrap();
        let (list, _) = list.split_once("</select>").unwrap();
        list.split("<option ")
            .find(|option| option.contains(" selected"))
            .and_then(|option| option.split_once("value=\""))
            .and_then(|(_, rest)| rest.split('"').next())
            .unwrap_or("0")
            .to_owned()
    };
    let screens = [
        (
            "/equipe/admin/regras",
            "staff.accounts.loan_rules_at_session_branch",
        ),
        (
            "/equipe/admin/avisos",
            "staff.accounts.overdue_notices_at_session_branch",
        ),
    ];
    for (path, choice) in screens {
        assert_eq!(opened(path), "0", "{path}");
        save_choice(address, &adm, choice, "yes");
        assert_eq!(opened(path), here, "{path}");
        // An address that says every branch is followed as it is.
        assert_eq!(opened(&format!("{path}?branch=0")), "0", "{path}");
    }
    // The texts of the notices, whose branches are links (item 61).
    let whose = |path: &str| {
        let page = request(address, "GET", path, &adm, "");
        assert_status(&page, 200);
        let (before, _) = page
            .split_once(r#"#notice-texts" aria-current="page""#)
            .unwrap();
        let (_, of) = before.rsplit_once("unidade=").unwrap();
        of.to_owned()
    };
    assert_eq!(whose("/equipe/admin/avisos"), "0");
    let choice = "staff.accounts.notice_texts_at_session_branch";
    save_choice(address, &adm, choice, "yes");
    assert_eq!(whose("/equipe/admin/avisos"), here);
    assert_eq!(whose("/equipe/admin/avisos?unidade=0"), "0");
    drop(server);
}
