// SPDX-License-Identifier: GPL-3.0-or-later
//! What the patron and the staff read of the fee of a hold, before and after it is charged
//! (docs/specs/circulation/hold-fees.md, items 9 to 12).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName,
};

use super::several_items::three_items;
use super::staff_title_holds::done;
use super::*;

/// The three Items of a record, each hold at 2.50, charged as `mode` says.
fn with_fee(data: &Path, mode: &'static str) -> i64 {
    let ana = three_items(data, false);
    let store = open(data);
    let values = [
        ("hold_fee", "2.50"),
        ("maxissueqty", "5"),
        ("issuelength", "14"),
        ("onshelfholds", "1"),
    ];
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: values
                .map(|(rule, value)| (rule.to_owned(), Some(value.to_owned())))
                .into(),
        })),
    );
    let choice = ChoiceKey::HoldFeeMode;
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Option(OptionName(mode)),
            row_version,
            reason: Some("Council of November".to_owned()),
        }),
    );
    store.shutdown().unwrap();
    ana
}

/// How much the account of `patron` was charged for holds, in cents.
fn charged(data: &Path, patron: i64) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT coalesce(sum(amount), 0) FROM account_lines
             WHERE patron_id = ?1 AND debit_type = 'RESERVE'",
            [patron],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn the_patron_reads_the_fee_before_placing_the_hold() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_fee(data.path(), "any_time_is_placed");
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let path = "/conta/reservar/1";
    let form = request(address, "GET", path, &patron, "");
    assert!(
        form.contains("This hold costs 2.50, added to your account when you place it.")
            && form.matches("hold fee 2.50").count() == 3,
        "{form}"
    );
    let several = request(address, "GET", "/conta/reservar?registro=1", &patron, "");
    assert!(several.contains("This hold costs 2.50"), "{several}");
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&pickup={pickup}&item=");
    assert_status(&request(address, "POST", path, &headers, &body), 303);
    assert_eq!(charged(data.path(), ana), 250);
}

#[test]
fn a_library_that_charges_at_the_checkout_says_so_in_the_api_and_at_the_desk() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_fee(data.path(), "any_time_is_collected");
    let (_server, address) = start_with_password(data.path(), ana);
    let token = api_token(address);
    let holds = "/api/v1/patron/holds";
    let body = r#"{"instance": 1, "pickup": 1}"#;
    let (status, _, placed) = api(address, "POST", holds, holds, Some(token.as_str()), body);
    assert_eq!(status, 201, "{placed}");
    assert_eq!(placed["fee"]["amount"], 250);
    assert_eq!(placed["fee"]["charged"], "at_pickup");
    assert_eq!(charged(data.path(), ana), 0);

    let staff = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &staff, "");
    let form = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let lent = request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &form,
        &format!("csrf={}&op=lend&barcode=0001&desk=1", csrf(&page)),
    );
    assert_status(&lent, 200);
    assert!(
        lent.contains("Hold fee of 2.50 added to the patron's account.")
            || lent.contains("Hold fee of 2.50 added to the patron&#39;s account."),
        "{lent}"
    );
    assert_eq!(charged(data.path(), ana), 250);
}

#[test]
fn the_staff_read_the_fee_where_they_hold_the_title() {
    let data = tempfile::tempdir().unwrap();
    let ana = with_fee(data.path(), "any_time_is_placed");
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    // The patron is being served, so the page knows whose fee it is.
    request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}"),
        &staff,
        "",
    );
    let page = "/equipe/circulacao/reservar";
    let form = request(address, "GET", &format!("{page}?registro=1"), &staff, "");
    assert!(
        form.contains("Hold fee: 2.50, added to the patron"),
        "{form}"
    );
    let (token, pickup) = (csrf(&form).to_owned(), selected_option(&form).to_owned());
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&op=place&registro=1&leitor=000123&pickup={pickup}");
    let placed = request(address, "POST", page, &headers, &body);
    let after = done(address, &staff, &placed);
    assert!(
        after.contains("1 hold placed.") && after.contains("Hold fee of 2.50 added to the patron"),
        "{after}"
    );
    assert_eq!(charged(data.path(), ana), 250);
}
