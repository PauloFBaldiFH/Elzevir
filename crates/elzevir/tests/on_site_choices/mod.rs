// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about on-site loans at the desk (docs/specs/circulation/checkout.md, items 4
//! and 23 to 23c).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use super::*;

/// A library with one Item that turned `choices` on, and its patron.
fn reading_room(data: &Path, choices: &[ChoiceKey]) -> i64 {
    let ana = library(data);
    stock(data);
    let store = open(data);
    for choice in choices {
        let row_version = store.rows().unwrap().version(*choice);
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
    ana
}

/// The desk's answer to reading the Item on the record of the patron, with `fields`.
fn lend(address: SocketAddr, staff: &str, patron: i64, fields: &str) -> String {
    let record = format!("/equipe/leitores/{patron}");
    let page = request(address, "GET", &record, staff, "");
    let token = csrf(&page);
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&op=lend&barcode=0001&desk=1{fields}");
    request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &headers,
        &body,
    )
}

#[test]
fn an_item_used_on_site_goes_home_in_one_step() {
    let data = tempfile::tempdir().unwrap();
    let ana = reading_room(
        data.path(),
        &[ChoiceKey::OnSiteCheckouts, ChoiceKey::SwitchOnSite],
    );
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let on_site = lend(address, &staff, ana, "&on_site=1");
    assert!(on_site.contains("loan-on-site"), "{on_site}");
    // Read twice: the loan on site stays as it is.
    let again = lend(address, &staff, ana, "");
    assert!(
        again.contains("had already been lent to this patron at ")
            && again.contains("loan-on-site"),
        "{again}"
    );
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE loans SET issued_at = replace(issued_at, substr(issued_at, 1, 4), '2020')",
            [],
        )
        .unwrap();
    let home = lend(address, &staff, ana, "");
    assert!(
        home.contains("that loan ended and this one took its place")
            && home.contains("Lent until")
            && !home.contains("loan-on-site"),
        "{home}"
    );
}

#[test]
fn what_is_not_lent_is_read_in_the_library_and_the_box_stays_checked() {
    let data = tempfile::tempdir().unwrap();
    let ana = reading_room(
        data.path(),
        &[
            ChoiceKey::OnSiteCheckouts,
            ChoiceKey::OnSiteWhenBlocked,
            ChoiceKey::KeepOnSite,
        ],
    );
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE items SET withdrawn = 1", [])
        .unwrap();
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let checked = r#"name="on_site" value="1" checked"#;
    let home = lend(address, &staff, ana, "");
    assert!(
        home.contains("The item is withdrawn") && !home.contains(checked),
        "{home}"
    );
    let on_site = lend(address, &staff, ana, "&on_site=1");
    assert!(
        on_site.contains("Lent for use inside the library even so: The item is withdrawn")
            && on_site.contains("loan-on-site")
            && on_site.contains(checked),
        "{on_site}"
    );
}
