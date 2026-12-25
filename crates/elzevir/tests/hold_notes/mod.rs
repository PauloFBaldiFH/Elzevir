// SPDX-License-Identifier: GPL-3.0-or-later
//! The note of a hold at the desk, on the OPAC and through the API
//! (docs/specs/circulation/holds.md, item 7a).

use super::hold_last_day::taking_holds;
use super::*;

const NOTE: &str = "Volume 2, please";
const TYPED: &str = "Volume+2%2C+please";

/// Lets the patrons write a note on their holds.
fn takes_notes(data: &Path) {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    };
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(Choice(ChoiceKey::PatronNotes), ChoiceValue::Boolean(true))],
        }),
    );
    store.shutdown().unwrap();
}

/// The staff write a note whatever the library chose; it shows on the record, on the list of
/// holds to pull and when the Item is returned.
#[test]
fn the_staff_write_a_note_and_read_it_where_the_hold_is_filled() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains("id=\"hold-note\" name=\"note\""), "{page}");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let place = |barcode: &str, note: &str| {
        let body = format!(
            "csrf={token}&desk={desk}&barcode={barcode}&level=record&pickup={desk}&note={note}&op=place"
        );
        request(address, "POST", &format!("{record}/reservas"), &form, &body)
    };
    // Refused with what to do, and the note typed stays, also when the note is not why.
    let long = "a".repeat(1001);
    let refused = place("0001", &long);
    assert_status(&refused, 422);
    assert!(
        refused.contains("The note has more than 1,000 characters") && refused.contains(&long),
        "{refused}"
    );
    let refused = place("9999", TYPED);
    assert_status(&refused, 422);
    assert!(
        refused.contains(&format!(">{NOTE}</textarea>")),
        "{refused}"
    );
    let placed = place("0001", TYPED);
    assert_status(&placed, 200);
    assert!(
        placed.contains(&format!("Note: {NOTE}</span>")) && placed.contains("></textarea>"),
        "{placed}"
    );

    let list = request(address, "GET", "/equipe/circulacao/separar", &cir, "");
    assert!(list.contains(&format!("Note: {NOTE}</p>")), "{list}");
    let returned = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!("csrf={token}&barcode=0001&desk={desk}"),
    );
    assert!(
        returned.contains(&format!("Note of the hold: {NOTE}")),
        "{returned}"
    );

    // The library takes no note from patrons, so theirs is not shown one either.
    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(
        account.contains("in the queue") && !account.contains(NOTE),
        "{account}"
    );
}

/// The OPAC and the API take a patron's note, and give it back, under the same choice.
#[test]
fn a_patron_writes_a_note_where_the_library_takes_one() {
    for allowed in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let ana = taking_holds(data.path());
        if allowed {
            takes_notes(data.path());
        }
        let (_server, address) = start_with_password(data.path(), ana);
        let patron = patron_sign_in(address);
        let page = "/conta/reservar/1";
        let form = request(address, "GET", page, &patron, "");
        assert_eq!(form.contains("<textarea id=\"note\""), allowed, "{form}");
        let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
        let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
        let place = |note: &str| {
            let body = format!("csrf={token}&pickup={pickup}&note={note}");
            request(address, "POST", page, &headers, &body)
        };
        let bearer = api_token(address);
        let me = Some(bearer.as_str());
        let holds = "/api/v1/patron/holds";
        let body = format!(r#"{{"instance": 1, "pickup": 1, "note": "{NOTE}"}}"#);
        if allowed {
            let refused = place(&"a".repeat(1001));
            assert_status(&refused, 422);
            assert!(
                refused.contains("1,000 characters; shorten it."),
                "{refused}"
            );
            assert_status(&place(TYPED), 303);
            let account = request(address, "GET", "/conta", &patron, "");
            assert!(
                account.contains(&format!("Note: {NOTE}</span>")),
                "{account}"
            );
        } else {
            // A form left open from before the choice changed.
            let refused = place(TYPED);
            assert_status(&refused, 422);
            assert!(
                refused.contains("The library takes no note on a hold"),
                "{refused}"
            );
            let (status, _, answer) = api(address, "POST", holds, holds, me, &body);
            assert_eq!((status, &answer["reason"]), (409, &"note".into()));
            assert_status(&place(""), 303);
        }
        let (_, _, list) = api(address, "GET", holds, holds, me, "");
        let told = if allowed {
            NOTE.into()
        } else {
            serde_json::Value::Null
        };
        assert_eq!(list[0]["note"], told);
    }
}
