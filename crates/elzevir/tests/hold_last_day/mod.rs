// SPDX-License-Identifier: GPL-3.0-or-later
//! The first and the last day a hold is wanted, asked for on the OPAC, through the API and at
//! the desk (docs/specs/circulation/holds.md, items 3b and 9a).

use super::*;

/// The number of days in a month never decides these tests: the days are far from today.
const PAST: &str = "2020-01-31";
const FAR: &str = "2999-12-31";

/// A library whose only record has one Item and takes holds, and Ana's id.
pub(super) fn taking_holds(data: &Path) -> i64 {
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

/// Turns on the holds for a later day, for the staff and the patrons, and with `required` asks
/// the patrons for both days.
fn takes_later_days(data: &Path, required: bool) {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
    };
    let yes = ChoiceValue::Boolean(true);
    let mut values = vec![
        (Choice(ChoiceKey::LaterDay), yes.clone()),
        (Choice(ChoiceKey::PatronsChooseLaterDay), yes),
    ];
    if required {
        let both = ChoiceValue::Option(OptionName("both"));
        values.push((Choice(ChoiceKey::RequiredDays), both));
    }
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values }),
    );
    store.shutdown().unwrap();
}

/// The desk, the OPAC and the API take the same later day, and refuse it alike where the
/// library takes none.
#[test]
fn a_hold_for_a_later_day_goes_the_same_everywhere() {
    for allowed in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let ana = taking_holds(data.path());
        if allowed {
            takes_later_days(data.path(), false);
        }
        let (_server, address) = start_with_password(data.path(), ana);
        let token = api_token(address);
        let me = Some(token.as_str());
        let holds = "/api/v1/patron/holds";
        let body = format!(r#"{{"instance": 1, "pickup": 1, "first_day": "{FAR}"}}"#);
        let (status, _, answer) = api(address, "POST", holds, holds, me, &body);
        if allowed {
            assert_eq!(status, 201, "{answer}");
            let (_, _, list) = api(address, "GET", holds, holds, me, "");
            assert_eq!(list[0]["starts_on"], FAR);
            assert_eq!(list[0]["expires_on"], serde_json::Value::Null);
        } else {
            assert_eq!((status, &answer["reason"]), (409, &"first_day".into()));
        }

        let cir = sign_in(address, "cir");
        let record = format!("/equipe/leitores/{ana}");
        let page = request(address, "GET", &record, &cir, "");
        assert_eq!(
            page.contains("id=\"hold-first-day\" name=\"first-day\""),
            allowed,
            "{page}"
        );
        if allowed {
            assert!(
                page.contains("Place 1 in the queue · from ") && page.contains("2999"),
                "{page}"
            );
            continue;
        }
        // A form left open from before the choice changed is refused with what to do.
        let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
        let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = format!(
            "csrf={token}&desk={desk}&barcode=0001&level=record&pickup={desk}&first-day={FAR}&op=place"
        );
        let refused = request(address, "POST", &format!("{record}/reservas"), &form, &body);
        assert_status(&refused, 422);
        assert!(
            refused.contains("The library takes no hold for a later day."),
            "{refused}"
        );
    }
}

#[test]
fn the_opac_asks_for_the_days_the_library_requires() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    takes_later_days(data.path(), true);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = "/conta/reservar/1";
    let form = request(address, "GET", page, &patron, "");
    assert!(
        form.contains(">First day it is wanted</label>")
            && form.contains(">Last day it is still wanted</label>")
            && form.matches("\" required aria-describedby").count() == 2,
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let place = |first: &str, last: &str| {
        let body = format!("csrf={token}&pickup={pickup}&first_day={first}&last_day={last}");
        request(address, "POST", page, &headers, &body)
    };
    for (first, last, says) in [
        ("", FAR, "Choose the first day you want it."),
        (FAR, "", "Choose the last day you still want it."),
        (PAST, FAR, "The first day has already gone by;"),
        (
            FAR,
            "2999-12-30",
            "The last day comes before the first one;",
        ),
    ] {
        let refused = place(first, last);
        assert_status(&refused, 422);
        assert!(refused.contains(says), "{first} {last}: {refused}");
        // The days typed stay.
        for typed in [first, last] {
            assert!(refused.contains(&format!("value=\"{typed}\"")), "{refused}");
        }
    }
    assert_status(&place(FAR, FAR), 303);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(
        account.contains("Place 1 in the queue · from ") && account.contains(" · until "),
        "{account}"
    );
}
