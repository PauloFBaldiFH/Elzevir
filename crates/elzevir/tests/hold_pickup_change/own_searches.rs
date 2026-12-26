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

/// Items 9 to 14: a signed-in patron asks for it, the browser tells the account the search
/// it shows, and the patron forgets them and stops.
#[test]
fn a_patron_keeps_their_searches_on_the_account_only_when_they_ask() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    open(data.path()).shutdown().unwrap();
    with_every_permission(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let page = |who: &str| request(address, "GET", "/my-searches", who, "");
    // A visitor is offered nothing to keep, and has nothing to send it with.
    assert!(!page("").contains("/my-searches/account"));

    let patron = patron_sign_in(address);
    let send =
        |path: &str, body: &str| request(address, "POST", path, &format!("{patron}{FORM}"), body);
    let first = page(&patron);
    let token = csrf(&first).to_owned();
    assert!(first.contains("Keep my searches on my account"), "{first}");
    assert!(first.to_lowercase().contains("no-store"), "{first}");
    let results = request(address, "GET", SEARCH, &patron, "");
    assert!(results.contains("data-own-search") && !results.contains("data-own-token"));
    let search = format!("csrf={token}&address=%2Fsearch%3Fq%3Dcasmurro&said=casmurro&found=1");
    // Sent without having asked, it is not kept.
    assert_status(&send("/my-searches/keep", &search), 204);
    assert!(!page(&patron).contains("/search?q=casmurro"));

    assert_status(&send("/my-searches/account", "csrf=x&keep=yes"), 403);
    let odd = format!("csrf={token}&keep=maybe");
    assert_status(&send("/my-searches/account", &odd), 400);
    let started = send("/my-searches/account", &format!("csrf={token}&keep=yes"));
    let after = follow(address, &patron, &started);
    assert!(after.contains("From now on your account keeps"), "{after}");
    assert!(after.contains("No searches kept yet"), "{after}");

    let results = request(address, "GET", SEARCH, &patron, "");
    assert!(
        results.contains(&format!("data-own-token=\"{token}\"")),
        "{results}"
    );
    assert!(results.to_lowercase().contains("no-store"), "{results}");
    // The page alone keeps nothing: it may have been fetched ahead.
    assert!(page(&patron).contains("No searches kept yet"));
    assert_status(&send("/my-searches/keep", &search), 204);
    let elsewhere = format!("csrf={token}&address=%2F%2Felsewhere&said=x&found=1");
    assert_status(&send("/my-searches/keep", &elsewhere), 422);
    assert_status(&send("/my-searches/keep", "csrf=x"), 403);
    let kept = page(&patron);
    assert!(
        kept.contains("<a href=\"/search?q=casmurro\">casmurro</a>"),
        "{kept}"
    );
    // Nobody else sees it, and the Privacy page counts it.
    assert!(!page("").contains("casmurro"));
    let privacy = request(address, "GET", "/conta/privacidade", &patron, "");
    assert!(privacy.contains("Searches you asked to keep"), "{privacy}");
    assert!(privacy.contains("href=\"/my-searches\""), "{privacy}");

    // The library stops offering it: nothing new, and the patron still forgets.
    let adm = sign_in(address, "adm");
    let form = request(address, "GET", CHOICES, &adm, "");
    let (_, group) = form.split_once("id=\"minhas-buscas\"").unwrap();
    let (_, version) = group.split_once("name=\"row_version\" value=\"").unwrap();
    let version = version.split('"').next().unwrap();
    let body = format!(
        "csrf={}&row_version={version}&mostra=nao&acao=salvar",
        csrf(&form)
    );
    let saved = request(
        address,
        "POST",
        &format!("{CHOICES}/minhas-buscas"),
        &format!("{adm}{FORM}"),
        &body,
    );
    assert_status(&saved, 303);
    assert_status(&page(""), 404);
    assert_status(&send("/my-searches/keep", &search), 404);
    let closed = page(&patron);
    assert_status(&closed, 200);
    assert!(closed.contains("no longer offers this list"), "{closed}");
    let one = format!("csrf={token}&address=%2Fsearch%3Fq%3Dcasmurro");
    let forgotten = follow(address, &patron, &send("/my-searches/forget", &one));
    assert!(forgotten.contains("No searches kept yet"), "{forgotten}");
    assert_status(
        &send("/my-searches/account", &format!("csrf={token}&keep=no")),
        303,
    );
    assert_status(&page(&patron), 404);
    let again = format!("csrf={token}&keep=yes");
    assert_status(&send("/my-searches/account", &again), 400);
}
