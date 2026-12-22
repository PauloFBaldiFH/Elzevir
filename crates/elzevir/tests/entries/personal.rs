// SPDX-License-Identifier: GPL-3.0-or-later
//! Each account's own navigation (docs/specs/interface/personal-navigation.md; evolution
//! roadmap item W2-10): pinned screens with a letter, the order of the modules, and what
//! the page refuses.

use elzevir_app::staff::StaffDirectory;
use elzevir_app::staff_navigation::{Navigation, NavigationSaved, Pin, StaffNavigations};

use super::super::csrf;
use super::{open, request, sign_in, start, status, with_accounts};

const PAGE: &str = "/equipe/navegacao";
const DESK: &str = "/equipe/circulacao/devolucao";

/// The part of `page` from `open` to the next `close`; empty when it is not there.
fn part<'a>(page: &'a str, open: &str, close: &str) -> &'a str {
    page.split_once(open)
        .and_then(|(_, rest)| rest.split_once(close))
        .map_or("", |(part, _)| part)
}

/// The links of the menu's pinned screens, of the home's, and the home's modules.
fn pinned_in_menu(page: &str) -> &str {
    part(page, "drawer-pins", "</ul>")
}
fn pinned_at_home(page: &str) -> &str {
    part(page, r#"<nav class="home-pins""#, "</nav>")
}
fn help(page: &str) -> &str {
    part(page, r#"<dl class="keys-list">"#, "</dl>")
}

/// Posts the page's form.
fn submit(address: std::net::SocketAddr, cookie: &str, body: &str) -> String {
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", PAGE, &headers, body)
}

/// Sends the page's form with `lines` of screen and letter.
fn save(address: std::net::SocketAddr, cookie: &str, lines: &[(&str, &str)], more: &str) -> String {
    let page = request(address, "GET", PAGE, cookie, "");
    let revision = part(&page, r#"name="revisao" value=""#, "\"");
    let mut body = format!("csrf={}&revisao={revision}{more}", csrf(&page));
    for (screen, letter) in lines {
        body.push_str("&tela=");
        body.push_str(screen);
        body.push_str("&letra=");
        body.push_str(letter);
    }
    submit(address, cookie, &body)
}

#[test]
fn an_account_puts_its_screens_and_modules_first() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let before = request(address, "GET", "/equipe", &adm, "");
    // Nothing chosen: no empty section, and the way to choose is beside "Show all".
    assert!(pinned_in_menu(&before).is_empty() && pinned_at_home(&before).is_empty());
    assert!(
        before.contains(r#"<a class="sub-action" href="/equipe/navegacao">Customize</a>"#),
        "{before}"
    );
    let answer = save(
        address,
        &adm,
        &[("/equipe/acervo/inventario", "g"), ("", ""), (DESK, "")],
        "&ordem-circulation=2&ordem-patrons=2&ordem-serials=1",
    );
    assert_eq!(status(&answer), "303", "{answer}");
    let page = request(address, "GET", "/equipe/navegacao?salvo=1", &adm, "");
    assert!(page.contains("Your navigation was saved."), "{page}");

    let home = request(address, "GET", "/equipe", &adm, "");
    for pinned in [pinned_at_home(&home), pinned_in_menu(&home)] {
        let inventory = pinned.find(r#"href="/equipe/acervo/inventario""#);
        let desk = pinned.find(&format!("href=\"{DESK}\""));
        assert!(inventory.is_some() && inventory < desk, "{pinned}");
        assert!(pinned.contains("<kbd>Alt+G</kbd>"), "{pinned}");
    }
    assert!(
        pinned_in_menu(&home).contains(r#"data-shortcut="g" aria-keyshortcuts="Alt+G""#),
        "{home}"
    );
    assert!(
        help(&home).contains("<kbd>Alt+G</kbd></dt><dd>Inventory"),
        "{}",
        help(&home)
    );
    let modules = part(&home, r#"<div class="module-grid">"#, "</section>");
    let place = |slug: &str| modules.find(&format!("/equipe/modulo/{slug}")).unwrap();
    assert!(place("periodicos") < place("circulacao"), "{modules}");
    assert!(place("circulacao") < place("leitores"), "{modules}");
    // A hub the form did not place comes after the ones it did.
    assert!(place("leitores") < place("catalogo"), "{modules}");

    // The map lists them first and does not count them twice.
    let count = |page: &str| part(page, r#"role="status">"#, "<").to_owned();
    let map = request(address, "GET", "/equipe/mapa", &adm, "");
    assert!(
        part(&map, r#"id="map-hub-1">"#, "</section>").contains("Pinned screens"),
        "{map}"
    );
    let new = sign_in(address, "new");
    assert!(pinned_at_home(&request(address, "GET", "/equipe", &new, "")).is_empty());

    // Back to the standard.
    let answer = save(address, &adm, &[(DESK, "g")], "&padrao=1");
    assert_eq!(status(&answer), "303", "{answer}");
    assert_eq!(
        count(&request(address, "GET", "/equipe/mapa", &adm, "")),
        count(&map)
    );
    let after = request(address, "GET", "/equipe", &adm, "");
    assert!(pinned_in_menu(&after).is_empty() && pinned_at_home(&after).is_empty());
    let history = request(address, "GET", "/equipe/admin/perfis", &adm, "");
    let account = history
        .split("/equipe/admin/perfis/contas/")
        .skip(1)
        .filter_map(|rest| rest.split(['"', '/']).next())
        .map(|id| format!("/equipe/admin/perfis/contas/{id}/historico"))
        .map(|address_of| request(address, "GET", &address_of, &adm, ""))
        .find(|page| page.contains("Own navigation changed"));
    assert!(account.is_some(), "{history}");
    drop(server);
}

#[test]
fn a_choice_that_cannot_hold_is_refused_and_kept_on_the_page() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    for (lines, said) in [
        (
            vec![("/equipe/acervo", ""), ("/equipe/acervo", "g")],
            "was chosen twice. Keep it on one line",
        ),
        (
            vec![("/equipe/acervo", "g"), ("/equipe/acervo/autoridades", "g")],
            "Alt+G was given to two screens",
        ),
        (
            vec![("/equipe/acervo", "u")],
            "Alt+U is not free for pinned screens",
        ),
        (vec![("", "j")], "Alt+J is on a line without a screen"),
        // Without the desk's permission, by name; and a screen nobody has.
        (vec![(DESK, "")], "“Return” cannot be pinned"),
        (
            vec![("/equipe/nada", "")],
            "“/equipe/nada” cannot be pinned",
        ),
    ] {
        let answer = save(address, &new, &lines, "");
        assert_eq!(status(&answer), "422", "{answer}");
        assert!(answer.contains(said), "{said}: {answer}");
    }
    let kept = save(
        address,
        &new,
        &[("/equipe/acervo", "g"), ("/equipe/acervo", "")],
        "",
    );
    assert!(
        kept.contains(r#"<option value="/equipe/acervo" selected>"#)
            && kept.contains(r#"<option value="g" selected>"#),
        "{kept}"
    );
    // Forged fields and a stale token.
    for (body, code) in [
        ("&tela=/equipe/acervo&letra=gj", "400"),
        ("&ordem-catalog=first", "400"),
    ] {
        assert_eq!(status(&save(address, &new, &[], body)), code, "{body}");
    }
    let forged = submit(address, &new, "csrf=x&revisao=0");
    assert_eq!(status(&forged), "403", "{forged}");
    let home = request(address, "GET", "/equipe", &new, "");
    assert!(
        pinned_at_home(&home).is_empty(),
        "nothing was saved: {home}"
    );
    drop(server);
}

#[test]
fn a_form_from_before_another_window_saved_asks_again() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    let page = request(address, "GET", PAGE, &new, "");
    let token = csrf(&page).to_owned();
    let send = |revision: &str, screen: &str| {
        let body = format!("csrf={token}&revisao={revision}&tela={screen}&letra=");
        submit(address, &new, &body)
    };
    assert_eq!(status(&send("0", "/equipe/acervo")), "303");
    let late = send("0", "/equipe/acervo/autoridades");
    assert_eq!(status(&late), "409", "{late}");
    assert!(late.contains("was saved in another window"), "{late}");
    // What was typed is there, over the revision stored now: saving again replaces it.
    assert!(late.contains(r#"value="/equipe/acervo/autoridades" selected"#));
    assert_eq!(part(&late, r#"name="revisao" value=""#, "\""), "1");
    assert_eq!(status(&send("1", "/equipe/acervo/autoridades")), "303");
    drop(server);
}

/// A pin whose screen the account may no longer open, or that no longer exists, leads
/// nowhere: it is left out of the header and the home, and the page says how many are.
#[test]
fn a_pin_the_account_may_not_open_is_not_drawn() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let store = open(data.path());
    let staff = store.by_login("new").unwrap().unwrap().id;
    let pin = |screen: &str, letter| Pin {
        screen: screen.to_owned(),
        letter,
    };
    let navigation = Navigation::new(
        vec![
            pin(DESK, Some('g')),
            pin("/equipe/gone", None),
            pin("/equipe/acervo", Some('j')),
        ],
        Vec::new(),
    )
    .unwrap();
    store
        .save_navigation(NavigationSaved {
            staff,
            replaces: 0,
            navigation,
        })
        .unwrap();
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    let home = request(address, "GET", "/equipe", &new, "");
    for pinned in [pinned_at_home(&home), pinned_in_menu(&home)] {
        assert_eq!(pinned.matches("href=\"/equipe").count(), 1, "{pinned}");
        assert!(pinned.contains("<kbd>Alt+J</kbd>"), "{pinned}");
    }
    assert!(!home.contains("Alt+G"), "{home}");
    let page = request(address, "GET", PAGE, &new, "");
    assert!(page.contains("2 pinned screens are not listed"), "{page}");
    drop(server);
}
