// SPDX-License-Identifier: GPL-3.0-or-later
//! The pickup branch the hold form of the patron record starts with
//! (docs/specs/circulation/holds.md, item 3a).

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName,
};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::circulation_rules::RuleScopeKey;

use super::{
    assert_status, csrf, library, open, request, selected_desk, sign_in, start, stock, submit,
};

/// The record's page and what it shows once a hold is placed with the pickup entry `asked`,
/// where the library chose `chosen`.
fn place(chosen: Option<&'static str>, asked: &str, barcode: &str) -> (String, String) {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    if let Some(chosen) = chosen {
        let choice = ChoiceKey::DefaultPickup;
        let row_version = store.rows().unwrap().version(choice);
        submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Option(OptionName(chosen)),
                row_version,
                reason: None,
            }),
        );
    }
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let placed = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&desk=1&barcode={barcode}&level=record&pickup={asked}&op=place"),
    );
    drop(server);
    (page, placed)
}

/// The entry the pickup list starts with.
fn first_choice(page: &str) -> &str {
    let list = page.split_once("id=\"hold-pickup\"").unwrap().1;
    let list = list.split_once("</select>").unwrap().0;
    let chosen = list.split_once("\" selected>").unwrap();
    assert!(!chosen.1.contains(" selected"), "{list}");
    chosen.0.rsplit_once("value=\"").unwrap().1
}

#[test]
fn a_hold_starts_with_the_pickup_branch_the_library_chose() {
    // The Item belongs to the annex; the hold is placed from the main library.
    let (page, placed) = place(None, "1", "0001");
    assert_eq!(first_choice(&page), selected_desk(&page));
    assert!(!page.contains("The home branch of the Item"), "{page}");
    assert!(placed.contains("pick up at Biblioteca Central"), "{placed}");
    for (chosen, name) in [
        ("homebranch", "The home branch of the Item"),
        ("holdingbranch", "The branch where the Item is"),
    ] {
        let (page, placed) = place(Some(chosen), chosen, "0001");
        assert_eq!(first_choice(&page), chosen);
        assert!(page.contains(name), "{page}");
        assert_status(&placed, 200);
        assert!(placed.contains("pick up at Anexo"), "{placed}");
    }
}

#[test]
fn an_unknown_barcode_is_refused_and_another_branch_may_be_chosen() {
    let (_, refused) = place(Some("homebranch"), "homebranch", "9999");
    assert_status(&refused, 422);
    assert!(refused.contains("No item has this barcode."), "{refused}");
    let (_, placed) = place(Some("homebranch"), "1", "0001");
    assert!(placed.contains("pick up at Biblioteca Central"), "{placed}");
    let (_, unknown) = place(Some("homebranch"), "loggedinlibrary", "0001");
    assert_status(&unknown, 400);
}
