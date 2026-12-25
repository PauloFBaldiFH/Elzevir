// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC hold form and the API where a patron fetches from the shelf a title that the
//! pickup branch has there (docs/specs/circulation/holds.md, item 4.10).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use super::*;

/// What the form says of a branch that has the title.
const CLOSED: &str = "disabled>Anexo (it is on the shelf there)</option>";

#[test]
fn the_form_closes_the_branch_that_has_the_title_and_the_server_refuses_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("reservesallowed".to_owned(), Some("3".to_owned())),
                ("onshelfholds".to_owned(), Some("1".to_owned())),
            ],
        })),
    );
    let choice = ChoiceKey::PickupWhereOnShelf;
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
    let (server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let form = request(address, "GET", "/conta/reservar/1", &patron, "");
    assert_status(&form, 200);
    // The Item is at the annex; Ana's own branch stays open, and is the one chosen.
    assert!(form.contains(CLOSED), "{form}");
    assert!(
        form.contains(" selected>Biblioteca Central</option>"),
        "{form}"
    );
    let token = csrf(&form).to_owned();
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let place = |pickup: &str| {
        request(
            address,
            "POST",
            "/conta/reservar/1",
            &headers,
            &format!("csrf={token}&pickup={pickup}"),
        )
    };
    let refused = place("2");
    assert_status(&refused, 422);
    assert!(
        refused.contains("has this title on the shelf: borrow it there, or choose another"),
        "{refused}"
    );
    assert_status(&place("1"), 303);
    drop(server);
}
