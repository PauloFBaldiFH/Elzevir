// SPDX-License-Identifier: GPL-3.0-or-later
//! A library that chose it has the hold filled as the Item is read at the check-in desk
//! (docs/specs/circulation/holds.md, item 14a).

use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::circulation_rules::RuleScopeKey;

use super::{
    assert_status, csrf, library, open, request, selected_desk, sign_in, start, stock, submit,
};

#[test]
fn the_checkin_desk_says_where_the_item_goes_with_no_button_to_press() {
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
    let row_version = store.circulation_row().unwrap().row_version;
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::FillHoldsAtCheckin),
            value: ChoiceValue::Boolean(true),
            row_version,
            reason: None,
        }),
    );
    store.shutdown().unwrap();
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
