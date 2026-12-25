// SPDX-License-Identifier: GPL-3.0-or-later
//! A library that chose it has the hold filled as the Item is read at the check-in desk
//! (docs/specs/circulation/holds.md, item 14a).

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::circulation_rules::RuleScopeKey;

use std::path::Path;

use super::{
    assert_status, csrf, library, open, request, selected_desk, sign_in, start, stock, submit,
};

/// Holds taken, and each of the yes/no `choices` saved as yes.
fn choose(data: &Path, choices: &[ChoiceKey]) {
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    for choice in choices {
        let row_version = store.circulation_row().unwrap().row_version;
        submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(*choice),
                value: ChoiceValue::Boolean(true),
                row_version,
                reason: None,
            }),
        );
    }
    store.shutdown().unwrap();
}

#[test]
fn the_checkin_desk_says_where_the_item_goes_with_no_button_to_press() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    choose(data.path(), &[ChoiceKey::FillHoldsAtCheckin]);
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let placed = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&op=place"),
    );
    assert_status(&placed, 200);
    let read = || {
        request(
            address,
            "POST",
            "/equipe/circulacao/devolucao",
            &form,
            &format!("csrf={token}&barcode=0001&desk={desk}"),
        )
    };
    let first = read();
    assert_status(&first, 200);
    assert!(
        first.contains("It fills a hold to pick up at")
            && first.contains("Put it on the hold shelf; it waits until")
            && !first.contains("Set aside for the hold"),
        "{first}"
    );
    // The slip is there to print by hand: nobody chose to print it at once.
    assert!(
        first.contains("Print the hold slip") && !first.contains("data-print-slip"),
        "{first}"
    );
    let shown = request(address, "GET", &record, &cir, "");
    assert!(shown.contains("Waiting until"), "{shown}");
    // Read again, the hold already waits there and nothing else happens.
    let again = read();
    assert!(
        again.contains("It is already waiting here for its hold.")
            && !again.contains("Put it on the hold shelf; it waits until"),
        "{again}"
    );
}

/// Chosen by the library, the line of the reading tells the desk's script to print the slip,
/// which only the server's own pages may show in a frame; a second reading prints nothing.
#[test]
fn the_slip_goes_to_the_printer_with_the_reading_that_set_the_item_aside() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    choose(
        data.path(),
        &[
            ChoiceKey::FillHoldsAtCheckin,
            ChoiceKey::PrintSlipWhenSetAside,
        ],
    );
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let placed = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&op=place"),
    );
    assert_status(&placed, 200);
    let read = || {
        request(
            address,
            "POST",
            "/equipe/circulacao/devolucao",
            &form,
            &format!("csrf={token}&barcode=0001&desk={desk}"),
        )
    };
    let first = read();
    let (before, _) = first.split_once("\" data-print-slip=\"").unwrap();
    assert!(!read().contains("data-print-slip"));
    let slip = before
        .split_once("class=\"strip-action\" href=\"")
        .unwrap()
        .1;
    let slip = slip.split_once('"').unwrap().0;
    let page = request(address, "GET", slip, &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("frame-ancestors 'self'") && page.contains("x-frame-options: SAMEORIGIN"),
        "{page}"
    );
}
