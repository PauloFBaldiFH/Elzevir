// SPDX-License-Identifier: GPL-3.0-or-later
//! What the OPAC says of the copies on the way, and the library's choice of saying it
//! (docs/specs/acquisitions/orders.md, item 24a; evolution roadmap item W3-22).

use super::*;

const PAGE: &str = "/equipe/admin/visibilidade";
const CHOICE: &str = "/equipe/admin/visibilidade/a-caminho";

/// The version of the settings that the form of the choice edits on `page`.
fn version(page: &str) -> String {
    let (_, form) = page.split_once("id=\"a-caminho\"").unwrap();
    let (_, rest) = form.split_once("name=\"row_version\" value=\"").unwrap();
    rest.split_once('"').unwrap().0.to_owned()
}

/// The page of `path` as anyone reads it.
fn public(address: SocketAddr, path: &str) -> String {
    let page = request(address, "GET", path, "", "");
    assert_status(&page, 200);
    page
}

#[test]
fn the_opac_says_what_is_on_the_way_when_the_library_chooses_it() {
    let data = tempfile::tempdir().unwrap();
    let (basket, instance) = library(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    account(&store, "politica", Permission::CatalogPolicy);
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "compras");
    let new_line = format!("/equipe/aquisicao/cestas/{}/linhas/nova", basket.0);
    let form = get(
        address,
        &buyer,
        &format!("{new_line}?registro={}", instance.0),
    );
    let record = instance.0.to_string();
    let saved = post(
        address,
        &buyer,
        &new_line,
        &[
            ("csrf", csrf(&form).as_str()),
            ("record", &record),
            ("fund", "1"),
            ("currency", "BRL"),
            ("quantity", "2"),
            ("list_price", "40"),
        ],
    );
    assert_status(&saved, 303);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE order_lines SET status = 'ordered';")
        .unwrap();
    let record = format!("/record/{}", instance.0);
    let search = "/search?q=mares";

    // Off by default, as in Koha: the public reads that there is no copy.
    for path in [record.as_str(), search] {
        assert!(!public(address, path).contains("On the way"), "{path}");
    }
    assert_status(&get(address, &buyer, PAGE), 403);
    assert_status(&post(address, &buyer, CHOICE, &[("csrf", "x")]), 403);

    let keeper = sign_in(address, "politica");
    let page = get(address, &keeper, PAGE);
    assert!(
        page.contains("1 title of the OPAC has items on the way now."),
        "{page}"
    );
    let token = csrf(&page);
    let first = version(&page);
    let change = |version: &str, action: &str, shows: &str| {
        post(
            address,
            &keeper,
            CHOICE,
            &[
                ("csrf", token.as_str()),
                ("row_version", version),
                ("acao", action),
                ("mostra", shows),
            ],
        )
    };
    assert_status(&change(&first, "salvar", "talvez"), 400);
    let saved = change(&first, "salvar", "sim");
    assert_status(&saved, 303);
    assert_eq!(location(&saved), format!("{PAGE}?feito=a-caminho"));
    for path in [record.as_str(), search] {
        let page = public(address, path);
        assert!(
            page.contains("On the way: 2 items ordered"),
            "{path}: {page}"
        );
        for secret in ["Livraria Fictícia", "40.00", "Livros 2027"] {
            assert!(!page.contains(secret), "{path}: {secret}");
        }
    }
    assert!(!public(address, &record).contains("No items"));

    // The version read before the save is refused, and the page says what is in force.
    let stale = change(&first, "salvar", "nao");
    assert_status(&stale, 422);
    assert!(stale.contains("Nothing was saved"), "{stale}");
    // The last change is on the page and in the History, and can be undone.
    let page = get(address, &keeper, &format!("{PAGE}?feito=a-caminho"));
    assert!(page.contains("It is already in force."), "{page}");
    let history = get(address, &keeper, "/equipe/admin/catalogo/historico");
    assert!(
        history.contains("Say in the OPAC how many items"),
        "{history}"
    );
    assert_status(&change(&version(&page), "desfazer", ""), 303);
    assert!(!public(address, &record).contains("On the way"));
}
