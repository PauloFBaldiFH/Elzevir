// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds on several titles in one step (docs/specs/opac/patron-account.md, item 23b).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use elzevir_app::catalog::WorkChange;
use elzevir_app::creating::new_record;

use super::*;

const BUTTON: &str = "formaction=\"/conta/reservar\"";

/// Four records: 1 "Dom Casmurro" with one Item, 2 and 3 with one Item each, and 4 with
/// none. Each patron may keep two holds.
pub(super) fn four_titles(data: &Path) -> i64 {
    let ana = library(data);
    stock(data);
    let store = open(data);
    for (title, barcode) in [
        ("Dom Quixote", Some("0002")),
        ("Dom Pedro", Some("0003")),
        ("Dom Bosco", None),
    ] {
        let record = new_record(vec![WorkChange::Title(title.into())], vec![]).unwrap();
        let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
        ) else {
            panic!("no record");
        };
        let Some(barcode) = barcode else { continue };
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance,
                item: ItemData {
                    barcode: Some(barcode.to_owned()),
                    ..ItemData::new("B2", "P1")
                },
            }))),
        );
    }
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("2".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    ana
}

/// The results of "dom" once the four records are in them: the server answers before its
/// indexer has read the library.
fn four_results(address: SocketAddr) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let results = request(address, "GET", "/search?q=dom", "", "");
        if results.contains("data-own-total=\"4\"") {
            return results;
        }
        assert!(Instant::now() < deadline, "{results}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_titles_selected_are_held_and_the_refused_ones_stay_with_why() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    // The results are the same for everyone: a checkbox on each row and the button.
    let results = four_results(address);
    assert_status(&results, 200);
    assert!(
        results.contains(BUTTON) && results.matches("form=\"opac-picked\"").count() == 4,
        "{results}"
    );
    let path = "/conta/reservar?registro=1&registro=4&registro=2&registro=3";
    let visitor = request(address, "GET", path, "", "");
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar?voltar="));

    let patron = patron_sign_in(address);
    let get = |path: &str| request(address, "GET", path, &patron, "");
    let form = get(path);
    assert_status(&form, 200);
    assert!(
        form.contains("no-store")
            && form.contains("Dom Quixote")
            && form.contains("Dom Bosco")
            && form.contains("Confirm holds"),
        "{form}"
    );
    let nothing = get("/conta/reservar");
    assert_status(&nothing, 400);
    assert!(nothing.contains("Select at least one title first."));
    assert_status(&get("/conta/reservar?registro=x"), 400);
    assert_status(&get("/conta/reservar?registro=1&registro=99"), 404);

    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| request(address, "POST", "/conta/reservar", &headers, body);
    let titles = "registro=1&registro=4&registro=2&registro=3";
    assert_status(&post(&format!("csrf=forged&pickup={pickup}&{titles}")), 403);
    assert_status(&post(&format!("csrf={token}&{titles}")), 400);
    // One title has no Item, and the third hold is one more than the rules allow.
    let some = post(&format!(
        "csrf={token}&pickup={pickup}&last_day=2099-01-31&{titles}"
    ));
    assert_status(&some, 422);
    assert!(
        some.contains("2 holds placed; the titles below were left out.")
            && some.contains("This record cannot be held online.")
            && some.contains("You have as many holds as allowed.")
            && some.contains("aria-label=\"Hold “Dom Pedro” by itself\"")
            && some.contains("value=\"2099-01-31\"")
            && !some.contains("Dom Casmurro")
            && !some.contains("Dom Quixote"),
        "{some}"
    );
    let account = get("/conta");
    assert!(
        account.contains("2 holds")
            && account.contains("Dom Casmurro")
            && account.contains("Dom Quixote"),
        "{account}"
    );
}

#[test]
fn every_hold_placed_leads_to_the_account_and_the_library_may_not_offer_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = four_titles(data.path());
    let (server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let form = request(
        address,
        "GET",
        "/conta/reservar?registro=3&registro=2",
        &patron,
        "",
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&pickup={pickup}&registro=3&registro=2");
    let placed = request(address, "POST", "/conta/reservar", &headers, &body);
    assert_status(&placed, 303);
    assert!(
        placed.contains("location: /conta?aviso=reservas#holds-title"),
        "{placed}"
    );
    let account = request(address, "GET", "/conta?aviso=reservas", &patron, "");
    assert!(account.contains("Holds placed."), "{account}");
    drop(server);

    let store = open(data.path());
    let choice = ChoiceKey::SeveralTitles;
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(false),
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let results = four_results(address);
    assert!(
        results.contains("Dom Quixote") && !results.contains(BUTTON),
        "{results}"
    );
    let patron = patron_sign_in(address);
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    assert_status(
        &request(address, "GET", "/conta/reservar?registro=1", &patron, ""),
        404,
    );
    assert_status(
        &request(address, "POST", "/conta/reservar", &headers, &body),
        404,
    );
}
