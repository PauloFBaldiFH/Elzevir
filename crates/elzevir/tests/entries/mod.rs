// SPDX-License-Identifier: GPL-3.0-or-later
//! No staff entry without a destination and no false "coming soon" (interface §22
//! item 17; evolution roadmap item W1-2). These are the Pass 1 probe `p1_entry`, which
//! found a module that led to a 404 and two placeholders whose screens existed, with its
//! findings turned into assertions.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::{library, open, request, start, start_with, stock, submit};

mod authorities;
mod context;
mod going_back;
mod hubs;
mod last_fields;
mod map;
mod permissions;
mod personal;
mod preferences;
mod split;
mod suggestions;

/// Signs in; the header lines are those of a browser opening a page.
fn sign_in(address: SocketAddr, login: &str) -> String {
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

/// The staff addresses the page links to, each once.
fn staff_links(page: &str) -> Vec<String> {
    let mut links: Vec<String> = page
        .split("href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|href| href.starts_with("/equipe"))
        .map(|href| href.replace("&amp;", "&").replace("&#38;", "&"))
        .collect();
    links.sort();
    links.dedup();
    links
}

/// Switches on every module, so that the screens of each one are there to be read.
fn every_module_on(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for info in elzevir_data::module::MODULES {
        db.execute("INSERT INTO module_settings VALUES (?1, 1, 1)", [info.key])
            .unwrap();
    }
}

/// The library of the other tests, an account with every permission and one that may only
/// sign in.
fn with_accounts(data: &Path) {
    library(data);
    let store = open(data);
    for (login, permissions) in [
        ("adm", Permission::ALL.into_iter().collect()),
        ("new", [Permission::StaffInterface].into()),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions,
            }),
        );
    }
    store.shutdown().unwrap();
    stock(data);
}

#[test]
fn every_entry_of_the_home_and_the_drawer_leads_somewhere() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    for login in ["adm", "cir", "lei", "cat", "new"] {
        let cookie = sign_in(address, login);
        let home = request(address, "GET", "/equipe", &cookie, "");
        assert_eq!(status(&home), "200", "{login}: {home}");
        let links = staff_links(&home);
        assert!(links.len() > 2, "{login}: {links:?}");
        for link in links {
            let answer = request(address, "GET", &link, &cookie, "");
            // Shown means usable: neither missing nor refused.
            assert!(
                matches!(status(&answer), "200" | "303"),
                "{login} {link}: {}",
                answer.lines().next().unwrap_or_default()
            );
        }
    }
    drop(server);
}

/// The registry's access test is the one the route applies: what the home and the drawer
/// hide from an operator, the server refuses them (W1-5a; `cargo xtask check-entries` leaves
/// this half to a running server).
#[test]
fn what_the_header_hides_the_server_refuses() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let everything = staff_links(&request(address, "GET", "/equipe", &adm, ""));
    for login in ["cir", "lei", "cat", "new"] {
        let cookie = sign_in(address, login);
        let shown = staff_links(&request(address, "GET", "/equipe", &cookie, ""));
        // A link with a query is a view of a screen, such as the Repository module's listing
        // of the catalog: the screen's own access is the route's, and the view's narrower one
        // only decides whom the entry is offered to.
        let hidden: Vec<&String> = everything
            .iter()
            .filter(|link| !shown.contains(link) && !link.contains('?'))
            .collect();
        assert!(!hidden.is_empty(), "{login}");
        for link in hidden {
            let answer = request(address, "GET", link, &cookie, "");
            assert_eq!(
                status(&answer),
                "403",
                "{login} {link}: {}",
                answer.lines().next().unwrap_or_default()
            );
        }
    }
    drop(server);
}

#[test]
fn administration_lists_the_screens_the_operator_may_use() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    // Nobody made a backup of this library, so its card has the reminder besides the link.
    for link in [
        r#"class="module-link" href="/equipe/admin""#,
        r#"href="/equipe/admin/saude""#,
    ] {
        assert!(home.contains(link), "{link}: {home}");
    }
    let page = request(address, "GET", "/equipe/admin", &adm, "");
    assert_eq!(status(&page), "200", "{page}");
    let main = page.split_once("<main").unwrap().1;
    assert!(main.contains("<h1>Administration</h1>"), "{main}");
    for (screen, name) in [
        ("/equipe/admin/regras", "Circulation rules"),
        ("/equipe/admin/calendario", "Library calendar"),
        ("/equipe/admin/perfis", "Staff profiles"),
    ] {
        assert!(
            main.contains(&format!(r#"href="{screen}""#)) && main.contains(name),
            "{screen}: {main}"
        );
    }
    // Nothing from outside the administration, and the focus is the header's field.
    assert!(!main.contains("/equipe/acervo"), "{main}");
    assert!(
        page.contains(r#"id="bar-query" value="" autofocus"#),
        "{page}"
    );

    // Someone without any administration screen neither sees the module nor opens the page.
    // (Circulation staff keep the circulation registers, whose home is Administration.)
    let new = sign_in(address, "new");
    let home = request(address, "GET", "/equipe", &new, "");
    assert!(!home.contains(r#"href="/equipe/admin""#), "{home}");
    let refused = request(address, "GET", "/equipe/admin", &new, "");
    assert_eq!(status(&refused), "403", "{refused}");
    assert!(refused.contains("“Administration”"), "{refused}");
    drop(server);
}

/// The names of the entries the page marks "coming soon".
fn marked_soon(page: &str) -> Vec<&str> {
    let mut soon: Vec<&str> = page
        .split("is-soon")
        .skip(1)
        .filter_map(|piece| {
            let piece = piece.split("</span></span>").next()?;
            piece
                .split(r#"<span class="module-name">"#)
                .nth(1)
                .or_else(|| piece.split("<span>").nth(1))
        })
        .filter_map(|rest| rest.split('<').next())
        .collect();
    soon.sort_unstable();
    soon.dedup();
    soon
}

#[test]
fn what_has_a_screen_is_not_marked_coming_soon() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    // The two placeholders the probe found with a screen behind them are entries now.
    assert!(
        home.contains(r#"href="/equipe/periodicos/assinaturas/nova""#)
            && home.contains(
                r#"<a class="tool-btn" href="/equipe/listas" data-shortcut="l" aria-keyshortcuts="Alt+L" title="Lists · Alt+L">"#
            ),
        "{home}"
    );
    // No placeholder remains on the home or in the header (§22 items 13 and 17): no entry
    // marked "coming soon" and no disabled button; since W1-7 no scope waits either.
    assert_eq!(marked_soon(&home), Vec::<&str>::new());
    assert!(!home.contains("coming soon"), "{home}");
    let disabled: Vec<&str> = home
        .split("<button type=\"button\"")
        .skip(1)
        .filter_map(|piece| piece.split('>').next())
        .filter(|head| head.contains(" disabled"))
        .collect();
    assert_eq!(disabled, Vec::<&str>::new());
    // What the markers stood for answers nothing, so nothing points there.
    for nothing in [
        "/equipe/autoridades",
        "/equipe/ferramentas",
        "/equipe/chat",
        "/equipe/agenda",
        "/equipe/notificacoes",
    ] {
        let answer = request(address, "GET", nothing, &adm, "");
        assert_eq!(status(&answer), "404", "{nothing}: {answer}");
        assert!(!home.contains(&format!(r#"href="{nothing}""#)), "{nothing}");
    }
    // One of them has its screen since (authorities.md, item 105).
    let answer = request(address, "GET", "/equipe/acervo/autoridades/nova", &adm, "");
    assert_eq!(status(&answer), "200", "{answer}");
    // Staff who do not keep the lists or create subscriptions get neither entry.
    let cir = sign_in(address, "cir");
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        !home.contains("/equipe/listas") && !home.contains("assinaturas/nova"),
        "{home}"
    );
    drop(server);
}

/// The keys the keyboard help lists, in order.
fn help_keys(page: &str) -> Vec<String> {
    let help = page
        .split(r#"<dl class="keys-list">"#)
        .nth(1)
        .and_then(|rest| rest.split("</dl>").next())
        .unwrap_or_default();
    help.split("<kbd>")
        .skip(1)
        .filter_map(|rest| rest.split("</kbd>").next())
        .map(str::to_owned)
        .collect()
}

/// The keys the header answers: those its controls declare, and the `Alt` letters the script
/// reads from `data-shortcut` on controls that are not disabled.
fn declared_keys(page: &str) -> Vec<String> {
    let header = page
        .split("<header")
        .nth(1)
        .and_then(|rest| rest.split("</header>").next())
        .unwrap_or_default();
    let declared = header
        .split("aria-keyshortcuts=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned);
    let letters = header
        .split('<')
        .filter(|tag| {
            !tag.split('>')
                .next()
                .unwrap_or_default()
                .contains(" disabled")
        })
        .filter_map(|tag| tag.split("data-shortcut=\"").nth(1))
        .filter_map(|rest| rest.split('"').next())
        .map(|letter| format!("Alt+{}", letter.to_ascii_uppercase()));
    let mut keys: Vec<String> = declared.chain(letters).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// `?` opens a help drawn from the registry: it lists exactly the keys the operator's header
/// answers, so a key without permission is neither offered nor listed (interface §22 item 6).
#[test]
fn the_keyboard_help_lists_the_keys_the_header_answers() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    for login in ["adm", "cir", "lei", "cat", "new"] {
        let cookie = sign_in(address, login);
        let home = request(address, "GET", "/equipe", &cookie, "");
        assert!(
            home.contains(r#"<button type="button" data-keys aria-keyshortcuts="?""#),
            "{login}: {home}"
        );
        let mut listed = help_keys(&home);
        assert!(listed.contains(&"?".to_owned()), "{login}: {listed:?}");
        listed.sort();
        assert_eq!(listed, declared_keys(&home), "{login}");
    }
    let adm = help_keys(&request(
        address,
        "GET",
        "/equipe",
        &sign_in(address, "adm"),
        "",
    ));
    let cir = help_keys(&request(
        address,
        "GET",
        "/equipe",
        &sign_in(address, "cir"),
        "",
    ));
    assert!(adm.contains(&"Alt+L".to_owned()), "{adm:?}");
    assert!(!cir.contains(&"Alt+L".to_owned()), "{cir:?}");
    drop(server);
}
