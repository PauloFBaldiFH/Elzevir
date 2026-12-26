// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's holds while the library chooses the pickup branch, on the OPAC and through
//! the API (docs/specs/opac/patron-account.md, item 22a; docs/specs/opac/api.md, item 16).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};

use super::hold_last_day::taking_holds;
use super::*;

const HOLDS: &str = "/api/v1/patron/holds";
const HOLD: &str = "/api/v1/patron/holds/{id}";
const ONE: &str = "/conta/reservar/1";
const SEVERAL: &str = "/conta/reservar?registro=1";

/// A library that takes holds and chooses where patrons pick them up.
fn chooses_the_branch(data: &Path) -> i64 {
    let ana = taking_holds(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::PatronsChoosePickup),
                ChoiceValue::Boolean(false),
            )],
        }),
    );
    store.shutdown().unwrap();
    ana
}

#[test]
fn the_pages_say_the_library_instead_of_asking() {
    let data = tempfile::tempdir().unwrap();
    let ana = chooses_the_branch(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    for page in [ONE, SEVERAL] {
        let form = request(address, "GET", page, &patron, "");
        assert!(
            form.contains("You pick it up at Biblioteca Central.")
                && !form.contains("name=\"pickup\"")
                && !form.contains("Anexo</option>"),
            "{form}"
        );
        // Without a branch, and with another one that a form left open still names.
        for pickup in ["", "&pickup=2"] {
            let body = format!("csrf={}&registro=1{pickup}", csrf(&form));
            let path = page.split('?').next().unwrap();
            assert_status(&request(address, "POST", path, &headers, &body), 303);
            let account = request(address, "GET", "/conta", &patron, "");
            assert!(
                account.contains("pick up at Biblioteca Central")
                    && !account.contains("pick up at Anexo"),
                "{account}"
            );
            cancel_all(address);
        }
        let body = format!("csrf={}&registro=1&pickup=annex", csrf(&form));
        let path = page.split('?').next().unwrap();
        let refused = request(address, "POST", path, &headers, &body);
        assert!(!refused.starts_with("HTTP/1.1 303"), "{refused}");
    }
}

/// Cancels the holds of the patron through the API.
fn cancel_all(address: SocketAddr) {
    let bearer = api_token(address);
    let me = Some(bearer.as_str());
    let (_, _, list) = api(address, "GET", HOLDS, HOLDS, me, "");
    for hold in list.as_array().unwrap() {
        let path = format!("{HOLDS}/{}", hold["hold"]);
        let (status, ..) = api(address, "DELETE", &path, HOLD, me, "");
        assert_eq!(status, 204);
    }
}

#[test]
fn the_api_needs_no_branch_and_says_the_one_of_the_hold() {
    let data = tempfile::tempdir().unwrap();
    let ana = chooses_the_branch(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let bearer = api_token(address);
    let me = Some(bearer.as_str());
    for body in [r#"{"instance": 1}"#, r#"{"instance": 1, "pickup": 2}"#] {
        let (status, _, placed) = api(address, "POST", HOLDS, HOLDS, me, body);
        assert_eq!(
            (status, &placed["pickup"]),
            (201, &"Biblioteca Central".into())
        );
        cancel_all(address);
    }
}

#[test]
fn a_hold_needs_a_branch_where_patrons_choose_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let bearer = api_token(address);
    let me = Some(bearer.as_str());
    let (status, _, answer) = api(address, "POST", HOLDS, HOLDS, me, r#"{"instance": 1}"#);
    assert_eq!((status, &answer["error"]), (400, &"bad_request".into()));
    let body = r#"{"instance": 1, "pickup": 2}"#;
    let (status, _, placed) = api(address, "POST", HOLDS, HOLDS, me, body);
    assert_eq!((status, &placed["pickup"]), (201, &"Anexo".into()));

    let patron = patron_sign_in(address);
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let form = request(address, "GET", ONE, &patron, "");
    assert!(form.contains("name=\"pickup\""), "{form}");
    let body = format!("csrf={}", csrf(&form));
    assert_status(&request(address, "POST", ONE, &headers, &body), 422);
}
