// SPDX-License-Identifier: GPL-3.0-or-later
//! The bar and the "New" menu follow the hub of the screen (interface §22 items 4 and 7;
//! evolution roadmap item W2-10): each hub starts the bar in its own search scope, brings
//! the scope only it has, and puts what it creates first.

use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::super::csrf;
use super::{open, request, sign_in, start, status, submit, with_accounts};

/// The scopes of the bar, in order, and the one it starts in.
fn scopes(page: &str) -> (Vec<&str>, &str) {
    let mut chosen = "";
    let all = page
        .split(r#"name="escopo" value=""#)
        .skip(1)
        .filter_map(|rest| {
            let (key, rest) = rest.split_once('"')?;
            if rest.split_once('>')?.0.ends_with(" checked") {
                chosen = key;
            }
            Some(key)
        })
        .collect();
    (all, chosen)
}

/// The addresses of the "New" menu: those of the current hub, then the others.
fn new_menu(page: &str) -> (Vec<&str>, Vec<&str>) {
    let menu = page
        .split_once(r#"<details class="menu bar-new">"#)
        .and_then(|(_, rest)| rest.split_once("</details>"))
        .map_or("", |(menu, _)| menu);
    let links = |part: &'_ str| part.matches(r#"href="/equipe"#).count();
    let first = menu
        .split_once("dropdown-divider")
        .map_or(0, |(here, _)| links(here));
    let mut all: Vec<&str> = menu
        .split("href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|href| href.starts_with("/equipe"))
        .collect();
    let others = all.split_off(first);
    (all, others)
}

const EVERYWHERE: [&str; 7] = [
    "leitores",
    "acervo",
    "autoridades",
    "repositorios",
    "devolucao",
    "renovacao",
    "ir",
];

/// A hub's page, the scope the bar starts in there, whether only that hub has it, and what
/// the hub creates.
const HUBS: [(&str, &str, bool, &[&str]); 10] = [
    ("/equipe/modulo/circulacao", "leitores", false, &[]),
    (
        "/equipe/modulo/leitores",
        "leitores",
        false,
        &["/equipe/leitores/novo"],
    ),
    (
        "/equipe/modulo/catalogo",
        "acervo",
        false,
        &["/equipe/acervo/nova"],
    ),
    ("/equipe/modulo/autoridades", "autoridades", false, &[]),
    (
        "/equipe/modulo/repositorio",
        "repositorios",
        false,
        &["/equipe/acervo?novo=deposito"],
    ),
    (
        "/equipe/modulo/periodicos",
        "assinaturas",
        true,
        &["/equipe/periodicos/assinaturas/nova"],
    ),
    (
        "/equipe/modulo/aquisicoes",
        "pedidos",
        true,
        &[
            "/equipe/aquisicao/cestas",
            "/equipe/aquisicao/sugestoes/nova",
            "/equipe/aquisicao/fornecedores/novo",
        ],
    ),
    // Reports and Administration have no search of their own: the first scope allowed.
    ("/equipe/modulo/relatorios", "leitores", false, &[]),
    (
        "/equipe/modulo/portal",
        "conteudo",
        true,
        &[
            "/equipe/conteudo/nova?kind=news",
            "/equipe/conteudo/nova?kind=page",
        ],
    ),
    ("/equipe/admin", "leitores", false, &[]),
];

#[test]
fn each_hub_starts_the_bar_in_its_scope_and_the_new_menu_with_its_own() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let home = request(address, "GET", "/equipe", &adm, "");
    assert_eq!(scopes(&home), (EVERYWHERE.to_vec(), "leitores"));
    let (here, everything) = new_menu(&home);
    assert!(here.is_empty(), "{here:?}");
    for (address_of_hub, scope, own, creates) in HUBS {
        let page = request(address, "GET", address_of_hub, &adm, "");
        assert_eq!(status(&page), "200", "{address_of_hub}");
        // The hub's own scope comes first, and the fixed ones keep their places.
        let mut expected = EVERYWHERE.to_vec();
        if own {
            expected.insert(0, scope);
        }
        assert_eq!(scopes(&page), (expected, scope), "{address_of_hub}");
        let (here, others) = new_menu(&page);
        assert_eq!(here, creates, "{address_of_hub}");
        // The menu only changes its order: nothing is lost on the way to another hub.
        let mut all = [here, others].concat();
        all.sort_unstable();
        let mut listed = everything.clone();
        listed.sort_unstable();
        assert_eq!(all, listed, "{address_of_hub}");
    }
    // A screen inside the hub follows it, and one that names its scope keeps it.
    for (path, scope) in [
        ("/equipe/aquisicao/orcamentos", "pedidos"),
        ("/equipe/periodicos/vencimentos", "assinaturas"),
        ("/equipe/conteudo", "conteudo"),
        ("/equipe/acervo/autoridades/sem-uso", "autoridades"),
        ("/equipe/circulacao/devolucao", "devolucao"),
        ("/equipe/circulacao/aguardando", "leitores"),
        ("/equipe/mapa", "ir"),
    ] {
        let page = request(address, "GET", path, &adm, "");
        assert_eq!(status(&page), "200", "{path}");
        assert_eq!(scopes(&page).1, scope, "{path}");
    }
    drop(server);
}

fn account(data: &Path, login: &str, permissions: &[Permission]) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: permissions.iter().copied().collect(),
        }),
    );
    store.shutdown().unwrap();
}

/// Where the bar's form goes with `text` in `scope`.
fn sent(address: SocketAddr, cookie: &str, scope: &str, text: &str) -> String {
    let home = request(address, "GET", "/equipe", cookie, "");
    let csrf = csrf(&home);
    let answer = request(
        address,
        "POST",
        "/equipe/busca",
        &format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={csrf}&escopo={scope}&q={text}"),
    );
    answer
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .map_or_else(|| status(&answer).to_owned(), |to| to.trim().to_owned())
}

#[test]
fn a_hubs_scope_searches_its_list_and_follows_the_permission() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    account(
        data.path(),
        "sug",
        &[Permission::StaffInterface, Permission::PurchaseSuggestions],
    );
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    for (scope, text, to) in [
        (
            "assinaturas",
            "revista+nova",
            "/equipe/periodicos/assinaturas?busca=revista%20nova",
        ),
        (
            "pedidos",
            "torto+arado",
            "/equipe/aquisicao/linhas?titulo=torto%20arado",
        ),
        ("conteudo", "feira", "/equipe/conteudo?q=feira"),
        ("pedidos", "", "/equipe/aquisicao/linhas"),
    ] {
        assert_eq!(sent(address, &adm, scope, text), to);
        let page = request(address, "GET", to, &adm, "");
        assert_eq!(status(&page), "200", "{to}");
        assert_eq!(scopes(&page).1, scope, "{to}");
    }
    // Who works the suggestions opens the hub without its scope: the bar starts in the
    // first one they may use, the menu creates only what they may, and the server refuses
    // the search the bar does not offer.
    let sug = sign_in(address, "sug");
    let hub = request(address, "GET", "/equipe/modulo/aquisicoes", &sug, "");
    assert_eq!(status(&hub), "200");
    let (offered, chosen) = scopes(&hub);
    assert!(!offered.contains(&"pedidos"), "{offered:?}");
    assert_eq!(chosen, "acervo");
    assert!(
        hub.contains(r#"href="/equipe/aquisicao/sugestoes/nova""#)
            && !hub.contains(r#"href="/equipe/aquisicao/fornecedores/novo""#),
        "{hub}"
    );
    assert_eq!(sent(address, &sug, "pedidos", "arado"), "403");
    drop(server);
}
