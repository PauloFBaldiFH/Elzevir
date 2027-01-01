// SPDX-License-Identifier: GPL-3.0-or-later
//! The refusal by permission and the not-found page, in the staff frame
//! (docs/specs/operations/staff-profiles.md, items 27 to 30; interface §22 item 16;
//! evolution roadmap item W1-2). The first test is the Pass 2 probe
//! `p2_permission_refusal_pages`, which found empty answers, with its findings turned
//! into assertions.

use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::staff_profiles::{ProfileCommand, ProfileName};

use super::{library, open, request, start, submit};

/// The name of the permission that opens the calendar and, with the one of money and patron
/// blocks, the rules.
const CIRCULATION_POLICY: &str =
    "Circulation policy: loan, renewal and hold rules, calendar and transfer limits";

/// Two profiles nobody follows yet, and an account that may only sign in.
fn profiles(data: &Path) {
    let store = open(data);
    for (name, permission) in [
        ("Management", Permission::CirculationPolicy),
        ("Front desk", Permission::OperateDesk),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Profile(ProfileCommand::Save {
                profile: None,
                name: ProfileName::new(name).unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
                read: None,
                second_factor: None,
            })),
        );
    }
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "new".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [Permission::StaffInterface].into(),
        }),
    );
}

/// Signs in; the header lines are those of a browser opening a page.
fn sign_in(address: std::net::SocketAddr, login: &str) -> String {
    format!(
        "{}Accept: text/html,*/*;q=0.8\r\n",
        super::sign_in(address, login)
    )
}

fn status(response: &str) -> &str {
    response
        .lines()
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .unwrap_or_default()
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |parts| parts.1)
}

/// The answer is a whole page with the operator's full header, not the short one.
fn in_the_frame(response: &str, login: &str) {
    let body = body(response);
    assert!(
        body.contains("<!doctype html>") || body.contains("<!DOCTYPE html>"),
        "{response}"
    );
    assert!(body.contains(r#"id="staff-bar""#), "{response}");
    assert!(!body.contains(r#"hx-get="/equipe/barra"#), "{response}");
    assert!(body.contains(&format!(">{login}<")), "{response}");
    assert!(body.contains(r#"<a href="/equipe""#), "{response}");
}

#[test]
fn a_refusal_is_a_page_in_the_frame_that_names_the_permission() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    profiles(data.path());
    let (server, address) = start(data.path());
    let lei = sign_in(address, "lei");
    let cir = sign_in(address, "cir");
    let slip = format!("/equipe/leitores/{ana}/recibo");
    for (who, cookie, path, asked) in [
        ("lei", &lei, "/equipe/admin/regras", CIRCULATION_POLICY),
        (
            "lei",
            &lei,
            "/equipe/admin/perfis",
            "Staff profiles and accounts",
        ),
        ("lei", &lei, "/equipe/admin/calendario", CIRCULATION_POLICY),
        (
            "lei",
            &lei,
            "/equipe/aquisicao/orcamentos",
            "Budgets and closing the year",
        ),
        // An area the account does see: the screen itself names the permission.
        (
            "lei",
            &lei,
            slip.as_str(),
            "Operate the desk: lend, take back and renew",
        ),
        ("cir", &cir, "/equipe/admin/regras", CIRCULATION_POLICY),
        (
            "cir",
            &cir,
            "/equipe/admin/perfis",
            "Staff profiles and accounts",
        ),
        (
            "cir",
            &cir,
            "/equipe/admin/memory",
            "System: Koha switch report, previous copies, reports for the public, and the AI Center",
        ),
    ] {
        let response = request(address, "GET", path, cookie, "");
        assert_eq!(status(&response), "403", "{who} {path}: {response}");
        in_the_frame(&response, who);
        let page = body(&response);
        assert!(
            page.contains(&format!("The account {who} does not have the permission")),
            "{who} {path}: {page}"
        );
        assert!(page.contains(&format!("“{asked}”")), "{who} {path}: {page}");
        assert!(response.contains("cache-control: no-store"), "{response}");
    }
    // The source and the next step: the profiles that have the permission, by name.
    let rules = request(address, "GET", "/equipe/admin/regras", &cir, "");
    let page = body(&rules);
    assert!(
        page.contains("“Circulation rules” asks for")
            && page.contains("This account follows no profile; it has its own permissions.")
            && page.contains("Profiles that have it: “Management”.")
            && page.contains("to give this account one of these profiles"),
        "{page}"
    );
    // A permission no profile has yet.
    let accounts = request(address, "GET", "/equipe/admin/perfis", &cir, "");
    assert!(
        body(&accounts).contains("No profile has it yet.")
            && body(&accounts).contains("to review this account&#39;s permissions"),
        "{accounts}"
    );
    drop(server);
}

#[test]
fn an_account_that_may_only_sign_in_is_told_what_each_screen_asks_for() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    profiles(data.path());
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    for (path, asked) in [
        (
            "/equipe/admin/calendario".to_owned(),
            "“Circulation policy: ",
        ),
        (
            "/equipe/circulacao/devolucao".to_owned(),
            "“Operate the desk: lend, take back and renew”",
        ),
        (
            format!("/equipe/leitores/{ana}"),
            "“Operate the desk: lend, take back and renew”",
        ),
        // Either permission shows the patron search.
        (
            "/equipe/leitores".to_owned(),
            "“Operate the desk: lend, take back and renew”, “See patrons: find them and open their records”",
        ),
    ] {
        let response = request(address, "GET", &path, &new, "");
        assert_eq!(status(&response), "403", "{path}: {response}");
        in_the_frame(&response, "new");
        assert!(body(&response).contains(asked), "{path}: {response}");
    }
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &new, "");
    assert!(
        body(&desk).contains("Profiles that have it: “Front desk”."),
        "{desk}"
    );
    drop(server);
}

#[test]
fn a_refusal_does_not_say_whether_the_record_exists() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let existing = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cat, "");
    let missing = request(address, "GET", "/equipe/leitores/987654", &cat, "");
    assert_eq!(status(&existing), "403", "{existing}");
    assert_eq!(status(&missing), "403", "{missing}");
    assert_eq!(body(&existing), body(&missing));
    assert!(
        !body(&existing).contains(&format!("leitores/{ana}")),
        "{existing}"
    );
    drop(server);
}

#[test]
fn an_address_nothing_answers_gets_the_not_found_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let response = request(address, "GET", "/equipe/nao-existe/a&b", &cir, "");
    assert_eq!(status(&response), "404", "{response}");
    in_the_frame(&response, "cir");
    let page = body(&response);
    assert!(
        page.contains("<h1>Nothing at this address</h1>")
            && page.contains("Nothing answers at /equipe/nao-existe/a&#38;b."),
        "{page}"
    );
    // The next thing typed or read is a search: the focus is in the header's field.
    assert!(
        page.contains(r#"name="q" id="bar-query" value="" autofocus"#),
        "{page}"
    );
    // A record that does not exist, for someone who may see records.
    let missing = request(address, "GET", "/equipe/leitores/987654", &cir, "");
    assert_eq!(status(&missing), "404", "{missing}");
    in_the_frame(&missing, "cir");
    // Without a session nothing changes: no page says what exists.
    let stranger = request(address, "GET", "/equipe/nao-existe", "", "");
    assert_eq!(status(&stranger), "404", "{stranger}");
    assert_eq!(body(&stranger), "");
    drop(server);
}

#[test]
fn parts_of_a_page_and_scripts_get_no_whole_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let part = request(
        address,
        "GET",
        "/equipe/admin/regras",
        &format!("{cir}HX-Request: true\r\n"),
        "",
    );
    assert_eq!(status(&part), "403", "{part}");
    assert_eq!(
        body(&part),
        "<p class=\"codes-alert codes-refused\" role=\"alert\">The account cir does not have the permission that “Circulation rules” asks for.</p>"
    );
    let missing = request(
        address,
        "GET",
        "/equipe/nao-existe",
        &format!("{cir}HX-Request: true\r\n"),
        "",
    );
    assert_eq!(status(&missing), "404", "{missing}");
    assert!(
        body(&missing).starts_with("<p class=\"codes-alert codes-refused\" role=\"alert\">Nothing answers at /equipe/nao-existe."),
        "{missing}"
    );
    // A script that asks for data, and a form a script sends, keep the bare status.
    let script = request(
        address,
        "GET",
        "/equipe/admin/memory",
        &format!(
            "{}Accept: application/json\r\n",
            super::sign_in(address, "cir")
        ),
        "",
    );
    assert_eq!((status(&script), body(&script)), ("403", ""), "{script}");
    let bare = request(
        address,
        "GET",
        "/equipe/admin/memory",
        &super::sign_in(address, "cir"),
        "",
    );
    assert_eq!((status(&bare), body(&bare)), ("403", ""), "{bare}");
    let sent = request(
        address,
        "POST",
        "/equipe/nao-existe",
        &super::sign_in(address, "cir"),
        "",
    );
    assert_eq!((status(&sent), body(&sent)), ("404", ""), "{sent}");
    drop(server);
}

#[test]
fn a_form_refused_before_its_page_answers_says_so_in_the_frame() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let form = format!(
        "{cir}Content-Type: application/x-www-form-urlencoded\r\nReferer: http://localhost/equipe/circulacao/transferencias?pagina=2\r\n"
    );
    let unread = "Something is missing in what was sent";
    for (path, sent, code, why) in [
        ("/equipe/circulacao/transferencias", "", "422", unread),
        (
            "/equipe/circulacao/transferencias",
            "csrf=of-another-session&desk=1&op=enviar",
            "403",
            "The page was open since before you signed in",
        ),
        (
            "/equipe/nao-existe",
            "",
            "404",
            "What the page showed changed or no longer exists",
        ),
    ] {
        let response = request(address, "POST", path, &form, sent);
        assert_eq!(status(&response), code, "{path}: {response}");
        in_the_frame(&response, "cir");
        let page = body(&response);
        assert!(page.contains("<h1>It was not done</h1>"), "{page}");
        assert!(page.contains(why), "{page}");
        assert!(!page.contains("Failed to"), "{page}");
        assert!(
            page.contains(r#"<a href="/equipe/circulacao/transferencias?pagina=2">"#),
            "{page}"
        );
    }
    drop(server);
}
