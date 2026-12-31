// SPDX-License-Identifier: GPL-3.0-or-later
//! Hub pages drawn from the registry (interface §22 item 19; evolution roadmap item W1-5b):
//! every screen within reach of its hub's page, no entry the operator cannot use, and no
//! empty section.

use serde_json::Value;

use super::{request, sign_in, staff_links, start, status, with_accounts};

/// Pairs of strings read from the registry.
type Pairs = Vec<(String, String)>;

/// The registry's hubs (key, page) and the screens a hub page lists (route, hub).
fn registry() -> (Pairs, Pairs) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/elzevir/staff-screens.json"
    );
    let json: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let field = |value: &Value, name: &str| value.get(name).unwrap().as_str().unwrap().to_owned();
    let hubs = json
        .get("hubs")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|hub| (field(hub, "key"), field(hub, "route")))
        .collect();
    let screens = json
        .get("screens")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|screen| field(screen, "kind") != "hub" && screen.get("from").is_none())
        .map(|screen| (field(screen, "route"), field(screen, "hub")))
        .collect();
    (hubs, screens)
}

/// For an account with every permission, every screen without a parameter that opens alone
/// is linked from its hub's page (one that needs another screen's selection, from that
/// screen), and every link of a hub page opens: each screen is one step
/// from its page, and a screen with a parameter one step further, from the screen that
/// lists its records (acceptance of S-NAV-02, item 1).
#[test]
fn every_screen_that_opens_is_on_its_hub_page() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let (hubs, screens) = registry();
    assert_eq!(hubs.len(), 10);
    for (hub, page) in &hubs {
        let answer = request(address, "GET", page, &adm, "");
        assert_eq!(status(&answer), "200", "{hub}: {answer}");
        let main = answer.split_once("<main").unwrap().1;
        // No section is drawn empty (S-NAV-02, item 2).
        assert!(
            !main.contains(r#"<ul class="hub-links"></ul>"#),
            "{hub}: {main}"
        );
        let links = staff_links(main);
        for link in &links {
            let opened = request(address, "GET", link, &adm, "");
            // The guided report also needs a branch assigned to the account, which the
            // registry's test cannot see and this library does not give.
            let assigned = link == "/equipe/relatorios/estudio/assistente";
            assert!(
                matches!(status(&opened), "200" | "303") || assigned && status(&opened) == "403",
                "{hub} {link}: {}",
                opened.lines().next().unwrap_or_default()
            );
        }
        for (route, _) in screens
            .iter()
            .filter(|(route, home)| home == hub && !route.contains('{'))
        {
            if status(&request(address, "GET", route, &adm, "")) == "200" {
                assert!(links.contains(route), "{hub}: {route} is not on {page}");
            }
        }
        // Every other hub is one step away.
        for (other, address_of) in &hubs {
            if other != hub {
                assert!(links.contains(address_of), "{hub}: no link to {other}");
            }
        }
    }
    drop(server);
}

/// A hub page answers only an operator who may use one of its screens, lists only those,
/// and puts the operation's scope letter beside it.
#[test]
fn a_hub_page_follows_the_operators_permissions() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let page = request(address, "GET", "/equipe/modulo/circulacao", &cir, "");
    assert_eq!(status(&page), "200", "{page}");
    let main = page.split_once("<main").unwrap().1;
    assert!(
        main.contains("<h1>Circulation</h1>")
            && main.contains(r#"<h2 id="hub-section-1">Do now</h2>"#)
            && main
                .contains(r#"<a href="/equipe/circulacao/devolucao">Return</a> <kbd>Alt+D</kbd>"#)
            && main
                .contains(r#"<a href="/equipe/circulacao/renovacao">Renewal</a> <kbd>Alt+R</kbd>"#),
        "{main}"
    );
    // Circulation staff do not see Acquisitions among the other hubs, and are refused it.
    assert!(
        !main.contains(r#"href="/equipe/modulo/aquisicoes""#),
        "{main}"
    );
    let refused = request(address, "GET", "/equipe/modulo/aquisicoes", &cir, "");
    assert_eq!(status(&refused), "403", "{refused}");
    // An account that may only sign in has no hub, and an unknown hub is not found.
    let new = sign_in(address, "new");
    for page in [
        "/equipe/modulo/circulacao",
        "/equipe/modulo/portal",
        "/equipe/admin",
    ] {
        assert_eq!(
            status(&request(address, "GET", page, &new, "")),
            "403",
            "{page}"
        );
    }
    assert_eq!(
        status(&request(
            address,
            "GET",
            "/equipe/modulo/ferramentas",
            &cir,
            ""
        )),
        "404"
    );
    // The home's modules lead to the hub pages (§22 item 19, "Reached from the home").
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        home.contains(r#"href="/equipe/modulo/circulacao""#),
        "{home}"
    );
    drop(server);
}

/// The links of the page's menu (the drawer), in order.
fn menu_links(page: &str) -> Vec<String> {
    let drawer = page
        .split(r#"<nav class="drawer""#)
        .nth(1)
        .and_then(|rest| rest.split("</nav>").next())
        .unwrap_or_default();
    drawer
        .split(r#" href=""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|href| href.starts_with("/equipe"))
        .map(str::to_owned)
        .collect()
}

/// The links of the home's hub cards, in order.
fn home_cards(page: &str) -> Vec<String> {
    let area = page
        .split(r#"<div class="module-grid">"#)
        .nth(1)
        .and_then(|rest| rest.split("</section>").next())
        .unwrap_or_default();
    area.split(r#"class="module-card"#)
        .skip(1)
        .filter_map(|card| {
            // A card with something pending is no link: its name is.
            card.split_once(r#"class="module-link" href=""#)
                .or_else(|| card.split_once(r#"href=""#))
        })
        .map(|(_, rest)| rest)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// The home and the menu list the ten hubs, in the order of §22 item 18, and nothing else:
/// the former "Tools" list is gone, its screens on their hubs' pages. An account sees only
/// the hubs whose page it may open (W1-5c).
#[test]
fn the_home_and_the_menu_list_the_hubs_the_operator_opens() {
    let (hubs, _) = registry();
    let pages: Vec<String> = hubs.into_iter().map(|(_, page)| page).collect();
    assert_eq!(pages.len(), 10);
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    assert_eq!(home_cards(&home), pages);
    assert_eq!(menu_links(&home), pages);
    assert!(!home.contains("Available screens"), "{home}");
    for login in ["cir", "lei", "cat"] {
        let cookie = sign_in(address, login);
        let home = request(address, "GET", "/equipe", &cookie, "");
        let shown = home_cards(&home);
        assert_eq!(menu_links(&home), shown, "{login}");
        assert!(shown.len() < pages.len(), "{login}: {shown:?}");
        // In the hubs' order, and each one opens.
        let order: Vec<&String> = pages.iter().filter(|page| shown.contains(page)).collect();
        assert_eq!(order.len(), shown.len(), "{login}");
        for (page, expected) in shown.iter().zip(order) {
            assert_eq!(page, expected, "{login}");
            let answer = request(address, "GET", page, &cookie, "");
            assert_eq!(status(&answer), "200", "{login} {page}");
        }
    }
    drop(server);
}

/// The "Recent" section lists the records of the hub the account changed last, from its
/// own commands, and the patrons it served as one "Desk service" line with no name or link
/// (interface §22 item 19).
#[test]
fn recent_records_come_from_the_accounts_own_commands() {
    use elzevir_app::catalog::CatalogCommand;
    use elzevir_app::circulation_rules::CirculationCommand;
    use elzevir_app::commands::WriteCommand;
    use elzevir_app::loans::CheckinRequest;
    use elzevir_app::patrons::PatronCommand;
    use elzevir_app::registries::{RegistryChange, RegistryList};
    use elzevir_domain::catalog::BranchId;
    use elzevir_domain::patron::PatronId;

    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let id = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    let adm = id("SELECT id FROM staff_accounts WHERE login = 'adm'");
    let patron = id("SELECT min(id) FROM patrons");
    let item = id("SELECT min(id) FROM items WHERE barcode IS NOT NULL AND barcode <> ''");
    let desk = id("SELECT min(id) FROM branches");
    let barcode: String = db
        .query_row("SELECT barcode FROM items WHERE id = ?1", [item], |row| {
            row.get(0)
        })
        .unwrap();
    let (surname, card): (String, String) = db
        .query_row(
            "SELECT surname, cardnumber FROM patrons WHERE id = ?1",
            [patron],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    drop(db);
    let store = super::open(data.path());
    for command in [
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Create {
            list: RegistryList::Policies,
            name: "Obras raras".to_owned(),
        })),
        WriteCommand::Patrons(PatronCommand::View(PatronId(patron))),
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.clone(),
            desk: BranchId(desk),
            at: "2026-03-10T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    ] {
        store.submit_as(adm, command).unwrap().wait().unwrap();
    }
    store.shutdown().unwrap();
    let policy = {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.query_row(
            "SELECT id FROM circulation_policies WHERE name = 'Obras raras'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
    };
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let section = |page: &str| -> String {
        let answer = request(address, "GET", page, &adm, "");
        assert_eq!(status(&answer), "200", "{answer}");
        let main = answer.split_once("<main").unwrap().1.to_owned();
        main.split_once(">Recent</h2>")
            .map(|(_, after)| after.split_once("</ul>").unwrap().0.to_owned())
            .unwrap_or_default()
    };
    // The policy's own page is the list of registries, so it leads to its History.
    let administration = section("/equipe/admin");
    assert!(
        administration.contains(&format!(
            "<a href=\"/equipe/admin/cadastros/politicas/{policy}/historico\">Obras raras · "
        )),
        "{administration}"
    );
    let patrons = section("/equipe/modulo/leitores");
    assert!(patrons.contains("<li>Desk service · "), "{patrons}");
    assert!(
        !patrons.contains("<a ") && !patrons.contains(&surname) && !patrons.contains(&card),
        "{patrons}"
    );
    // An Item by its barcode, leading to its page in Circulation.
    let circulation = section("/equipe/modulo/circulacao");
    assert!(
        circulation.contains(&format!(
            "<a href=\"/equipe/circulacao/exemplar?codigo={barcode}\">Item {barcode} · "
        )),
        "{circulation}"
    );
    // Another account did none of it.
    let cir = sign_in(address, "cir");
    let page = request(address, "GET", "/equipe/modulo/leitores", &cir, "");
    assert!(!page.contains(">Recent</h2>"), "{page}");
    drop(server);
}
