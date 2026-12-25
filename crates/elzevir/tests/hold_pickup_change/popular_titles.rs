// SPDX-License-Identifier: GPL-3.0-or-later
//! The most borrowed titles on the OPAC, their page and the library's choice of having it
//! (docs/specs/opac/showcases-of-use.md; evolution item W4-11).

use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};

use super::*;

const CHOICES: &str = "/equipe/admin/visibilidade";
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// Items 3, 5, 6 and 7: the page exists by choice, and a title needs three people.
#[test]
fn the_page_shows_what_three_people_took_and_exists_by_choice() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    open(data.path()).shutdown().unwrap();
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let loans = |many: usize| {
        for _ in 0..many {
            database
                .execute(
                    "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due,
                         on_site, returned_at, return_branch_id)
                     SELECT min(id), NULL, 1, strftime('%Y-%m-%dT12:00:00+00:00[UTC]', 'now', '-5 days'),
                            '', 0, '2026-01-01T12:00:00+00:00[UTC]', 1 FROM items",
                    [],
                )
                .unwrap();
        }
    };
    loans(2);
    with_every_permission(data.path());
    let (server, address) = start_with_password(data.path(), ana);
    assert_status(&request(address, "GET", "/popular", "", ""), 404);
    assert!(!request(address, "GET", "/", "", "").contains("href=\"/popular\""));

    // The staff open the page; the bar links to it at once.
    let adm = sign_in(address, "adm");
    let form = request(address, "GET", CHOICES, &adm, "");
    assert!(form.contains("id=\"populares\""), "{form}");
    let (_, group) = form.split_once("id=\"populares\"").unwrap();
    let (_, version) = group.split_once("name=\"row_version\" value=\"").unwrap();
    let version = version.split('"').next().unwrap();
    let send = |body: &str| {
        let body = format!("csrf={}&row_version={version}&{body}", csrf(&form));
        let path = format!("{CHOICES}/populares");
        request(address, "POST", &path, &format!("{adm}{FORM}"), &body)
    };
    assert_status(&send("mostra=talvez&acao=salvar"), 400);
    assert_status(&send("mostra=sim&acao=salvar"), 303);
    let stale = send("mostra=nao&acao=salvar");
    assert_status(&stale, 422);
    assert!(stale.contains("Nothing was saved"), "{stale}");
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("href=\"/popular\""), "{home}");

    // Two loans say too much of who made them.
    let page = request(address, "GET", "/popular", "", "");
    assert!(
        page.contains("No title was borrowed or held by enough"),
        "{page}"
    );
    drop(server);

    // With the third, the title is there after the next start, which is a new count.
    loans(1);
    let (_server, address) = start_with_password(data.path(), ana);
    let page = request(address, "GET", "/popular?by=borrowed&months=1", "", "");
    assert!(
        page.contains("Dom Casmurro") && page.contains("<option value=\"1\" selected>last month"),
        "{page}"
    );
    let held = request(address, "GET", "/popular?by=held&months=9&branch=x", "", "");
    assert_status(&held, 200);
    assert!(
        !held.contains("Dom Casmurro") && held.contains("<option value=\"3\" selected>"),
        "{held}"
    );
}

/// Item 11: the switch brings Koha's choice.
#[test]
fn the_page_koha_had_is_there_after_the_switch() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::CatalogSettings(CatalogSettingsCommand::MigrateKohaChoice(
            CatalogChoice::PopularTitles(true),
        )),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    assert_status(&request(address, "GET", "/popular", "", ""), 200);
}
