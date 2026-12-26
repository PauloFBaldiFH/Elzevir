// SPDX-License-Identifier: GPL-3.0-or-later
//! What the server says of a visitor's own searches, and the library's choice of offering
//! them (docs/specs/opac/own-searches.md; evolution item W4-12). What the browser does with
//! them is proved by `e2e/results-walk.mjs`.

use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};

use super::*;

const CHOICES: &str = "/equipe/admin/visibilidade";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const SEARCH: &str = "/search?q=casmurro%20%26%20%22eu%22&page=2";

/// Items 1, 3, 4 and 5: offered from the start, and gone at once when the library says so.
#[test]
fn a_visitor_finds_their_searches_again_while_the_library_offers_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    open(data.path()).shutdown().unwrap();
    with_every_permission(data.path());
    let (_server, address) = start_with_password(data.path(), ana);

    // The list says the search in words, by its address without a page.
    let results = request(address, "GET", SEARCH, "", "");
    let (_, section) = results.split_once("<section id=\"results\"").unwrap();
    let tag = section.split('>').next().unwrap();
    assert!(
        tag.contains("data-own-search=\"casmurro &#38; &#34;eu&#34;\""),
        "{tag}"
    );
    assert!(
        tag.contains("data-own-address=\"/search?q=casmurro"),
        "{tag}"
    );
    assert!(!tag.contains("page="), "{tag}");
    // Nothing asked is no search.
    let empty = request(address, "GET", "/search", "", "");
    assert!(!empty.contains("data-own-search="), "{empty}");
    let page = request(address, "GET", "/my-searches", "", "");
    assert_status(&page, 200);
    assert!(
        page.contains("name=\"robots\" content=\"noindex\""),
        "{page}"
    );
    assert!(
        page.contains("href=\"/my-searches\" data-own-searches hidden"),
        "{page}"
    );

    let adm = sign_in(address, "adm");
    let form = request(address, "GET", CHOICES, &adm, "");
    let (_, group) = form.split_once("id=\"minhas-buscas\"").unwrap();
    assert!(group.contains("value=\"sim\" checked"), "{group}");
    let (_, version) = group.split_once("name=\"row_version\" value=\"").unwrap();
    let version = version.split('"').next().unwrap();
    let send = |body: &str| {
        let body = format!("csrf={}&row_version={version}&{body}", csrf(&form));
        let path = format!("{CHOICES}/minhas-buscas");
        request(address, "POST", &path, &format!("{adm}{FORM}"), &body)
    };
    assert_status(&send("mostra=talvez&acao=salvar"), 400);
    assert_status(&send("mostra=nao&acao=salvar"), 303);
    assert_status(&send("mostra=sim&acao=salvar"), 422);
    assert_status(&request(address, "GET", "/my-searches", "", ""), 404);
    let results = request(address, "GET", SEARCH, "", "");
    assert!(
        !results.contains("data-own-search") && !results.contains("/my-searches"),
        "{results}"
    );
    // The choice is one of the catalog's settings.
    let history = request(address, "GET", "/equipe/admin/catalogo/historico", &adm, "");
    assert!(history.contains("Let visitors see again"), "{history}");
}

/// Item 8: the switch brings Koha's choice.
#[test]
fn a_koha_that_kept_no_searches_offers_none_after_the_switch() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(
            CatalogChoice::OwnSearches(false),
        )),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    assert_status(&request(address, "GET", "/my-searches", "", ""), 404);
}
