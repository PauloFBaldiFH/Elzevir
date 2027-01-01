// SPDX-License-Identifier: GPL-3.0-or-later
//! The system map and the "Go to" scope (interface §22 item 18; evolution roadmap item
//! W1-5c): every screen the account may open under its hub, and a search by name or search
//! word that opens the one screen it finds.

use elzevir::ai_key::{KeyFile, Secrets};
use serde_json::Value;

use super::{every_module_on, request, sign_in, start, start_with, status, with_accounts};

/// The screens the map lists for an account with every permission, from the registry.
fn listed_screens() -> Vec<String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/elzevir/staff-screens.json"
    );
    let json: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    json.get("screens")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|screen| {
            let field = |name: &str| screen.get(name).and_then(Value::as_str).unwrap_or("");
            field("kind") != "hub"
                && !field("route").contains('{')
                && screen.get("from").is_none()
                && field("route") != "/equipe/mapa"
        })
        .map(|screen| screen.get("route").unwrap().as_str().unwrap().to_owned())
        .collect()
}

/// The main part of a page.
fn main_of(page: &str) -> &str {
    page.split_once("<main").map_or(page, |(_, main)| main)
}

/// Where a redirect leads.
fn location(answer: &str) -> &str {
    answer
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap_or_default()
        .trim()
}

/// With every permission the map lists every screen its hub page would, says how many,
/// and gives its own field the focus; the home's "Show all" leads to it.
#[test]
fn the_map_lists_every_screen_the_account_may_open() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    every_module_on(data.path());
    // The page of one's own sign-in is there once the institution has one, with its secret.
    let secret = KeyFile::draw(data.path(), Secrets::SignInSecrets).unwrap();
    KeyFile::own(data.path(), Secrets::SignInSecrets, &secret)
        .stage(
            "https://login.example.edu library",
            "a-fictional-secret",
            jiff::Timestamp::now(),
        )
        .unwrap()
        .publish()
        .unwrap();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO sign_in_providers
             (id, name, issuer, client_id, domains, own_network, secret_file, tested_at)
         VALUES (1, 'Fictional', 'https://login.example.edu', 'library', '', 0, '{secret}',
                 '2026-01-02T12:00:00Z');
         INSERT INTO staff_sign_in_providers VALUES (1);",
    ))
    .unwrap();
    drop(db);
    let settings = data.path().join("server.toml");
    std::fs::write(
        &settings,
        "[server]\nstaff_address = \"https://staff.example.edu\"\n",
    )
    .unwrap();
    let more = ["--config", settings.to_str().unwrap()];
    let (server, address) = start_with(data.path(), &more);
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    assert!(
        home.contains(r#"<a class="sub-action" href="/equipe/mapa">Show all</a>"#),
        "{home}"
    );
    let page = request(address, "GET", "/equipe/mapa", &adm, "");
    assert_eq!(status(&page), "200", "{page}");
    let main = main_of(&page);
    let screens = listed_screens();
    for route in &screens {
        assert!(
            main.contains(&format!(r#"<a href="{route}">"#)),
            "{route}: {main}"
        );
    }
    assert!(
        main.contains(&format!("{} screens you may open", screens.len())),
        "{main}"
    );
    assert!(
        main.contains(r#"<a href="/equipe/admin">Administration</a></h2>"#),
        "{main}"
    );
    assert!(main.contains(
        r#"id="map-query" name="q" value="" maxlength="200" autocomplete="off" autofocus"#
    ));
    // The header starts in the "Go to" scope, which has no Alt letter yet.
    assert!(page.contains(r#"value="ir" data-hint="#), "{page}");
    drop(server);
}

/// A filter that leaves one screen opens it, in either language and without accents; one
/// that leaves several lists them; one that leaves none says so with the words typed.
#[test]
fn a_filter_opens_the_one_screen_it_finds() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    for query in ["feriado", "Holiday", "FERIADOS", "calend"] {
        let answer = request(address, "GET", &format!("/equipe/mapa?q={query}"), &adm, "");
        assert_eq!(status(&answer), "303", "{query}: {answer}");
        assert_eq!(location(&answer), "/equipe/admin/calendario", "{query}");
    }
    let fines = request(address, "GET", "/equipe/mapa?q=multa", &adm, "");
    assert_eq!(status(&fines), "200", "{fines}");
    let main = main_of(&fines);
    assert!(
        main.contains(r#"<a href="/equipe/admin/regras">"#)
            && main.contains(r#"<a href="/equipe/admin/escolhas">"#)
            && main.contains("2 screens you may open")
            && main.contains(r#"href="/equipe/mapa">Show every screen</a>"#),
        "{main}"
    );
    let none = request(address, "GET", "/equipe/mapa?q=zzzz", &adm, "");
    assert_eq!(status(&none), "200");
    assert!(
        main_of(&none).contains("No screen you may open matches “zzzz”.")
            && main_of(&none).contains(r#"value="zzzz""#),
        "{none}"
    );
    drop(server);
}

/// The bar's "Go to" scope sends its text to the map, and the empty field opens the whole
/// map; the map never shows a screen the account may not open, nor finds one.
#[test]
fn go_to_finds_only_what_the_account_may_open() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let sent = request(
        address,
        "GET",
        "/equipe/busca?escopo=ir&q=feriado",
        &adm,
        "",
    );
    assert_eq!(location(&sent), "/equipe/mapa?q=feriado", "{sent}");
    let empty = request(address, "GET", "/equipe/busca?escopo=ir&q=", &adm, "");
    assert_eq!(location(&empty), "/equipe/mapa", "{empty}");

    let cir = sign_in(address, "cir");
    let page = request(address, "GET", "/equipe/mapa", &cir, "");
    let main = main_of(&page);
    assert!(
        main.contains(r#"<a href="/equipe/circulacao/devolucao">"#),
        "{main}"
    );
    assert!(
        !main.contains("/equipe/aquisicao/") && !main.contains("/equipe/admin/calendario"),
        "{main}"
    );
    let holiday = request(address, "GET", "/equipe/mapa?q=feriado", &cir, "");
    assert_eq!(status(&holiday), "200", "{holiday}");
    assert!(
        main_of(&holiday).contains("No screen you may open matches"),
        "{holiday}"
    );
    // An account that may only sign in still has a map, with what the home offers it.
    let new = sign_in(address, "new");
    assert_eq!(
        status(&request(address, "GET", "/equipe/mapa", &new, "")),
        "200"
    );
    drop(server);
}
