// SPDX-License-Identifier: GPL-3.0-or-later
//! The last day a hold is still wanted, asked for on the OPAC, through the API and at the
//! desk (docs/specs/circulation/holds.md, item 9a).

use super::*;

/// The number of days in a month never decides these tests: the days are far from today.
const PAST: &str = "2020-01-31";
const FAR: &str = "2999-12-31";

/// A library whose only record has one Item and takes holds, and Ana's id.
fn taking_holds(data: &Path) -> i64 {
    let ana = library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("reservesallowed".to_owned(), Some("3".to_owned()))],
        })),
    );
    store.shutdown().unwrap();
    ana
}

#[test]
fn the_patron_gives_the_last_day_on_the_opac() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = "/conta/reservar/1";
    let form = request(address, "GET", page, &patron, "");
    assert!(
        form.contains("Last day it is still wanted (optional)")
            && form.contains("name=\"last_day\" min=\"20"),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let place = |day: &str| {
        let body = format!("csrf={token}&pickup={pickup}&last_day={day}");
        request(address, "POST", page, &headers, &body)
    };
    assert_status(&place("31/12/2999"), 400);
    // Refused with what to do, and the day typed stays.
    let refused = place(PAST);
    assert_status(&refused, 422);
    assert!(
        refused.contains("The last day has already gone by; choose today or a later day.")
            && refused.contains(&format!("value=\"{PAST}\"")),
        "{refused}"
    );
    assert_status(&place(FAR), 303);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(
        account.contains("Place 1 in the queue · until ") && account.contains("2999"),
        "{account}"
    );
}

#[test]
fn the_api_takes_the_last_day_and_gives_it_back() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let token = api_token(address);
    let me = Some(token.as_str());
    let holds = "/api/v1/patron/holds";
    let place = |day: &str| {
        let body = format!(r#"{{"instance": 1, "pickup": 1, "last_day": "{day}"}}"#);
        api(address, "POST", holds, holds, me, &body)
    };
    assert_eq!(place("31/12/2999").0, 400);
    let (status, _, refused) = place(PAST);
    assert_eq!((status, &refused["reason"]), (409, &"last_day".into()));
    assert_eq!(place(FAR).0, 201);
    let (_, _, list) = api(address, "GET", holds, holds, me, "");
    assert_eq!(list[0]["expires_on"], FAR);
}

#[test]
fn the_desk_gives_the_last_day_too() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(
        page.contains("id=\"hold-last-day\" name=\"last-day\""),
        "{page}"
    );
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let place = |day: &str| {
        let body = format!(
            "csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&last-day={day}&op=place"
        );
        request(address, "POST", &format!("{record}/reservas"), &form, &body)
    };
    let refused = place(PAST);
    assert_status(&refused, 422);
    assert!(
        refused.contains("The last day chosen for the hold has already gone by."),
        "{refused}"
    );
    let placed = place(FAR);
    assert_status(&placed, 200);
    assert!(
        placed.contains("Place 1 in the queue · until ") && placed.contains("2999"),
        "{placed}"
    );
}
