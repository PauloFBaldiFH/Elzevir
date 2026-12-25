// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about on-site loans, the audience's age and a title had before, at the desk
//! (docs/specs/circulation/checkout.md, items 4 and 23 to 23i).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    OptionName,
};

use super::*;

/// A library with one Item that turned `choices` on, and its patron.
fn reading_room(data: &Path, choices: &[ChoiceKey]) -> i64 {
    let ana = library(data);
    stock(data);
    for choice in choices {
        choose(data, *choice, ChoiceValue::Boolean(true));
    }
    ana
}

/// The library answers `choice` with `value`.
fn choose(data: &Path, choice: ChoiceKey, value: ChoiceValue) {
    let store = open(data);
    let row_version = store.rows().unwrap().version(choice);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version,
            reason: Some("A decision of the library".to_owned()),
        }),
    );
    store.shutdown().unwrap();
}

/// The desk's answer to reading the Item on the record of the patron, with `fields`.
fn lend(address: SocketAddr, staff: &str, patron: i64, fields: &str) -> String {
    desk(
        address,
        staff,
        patron,
        &format!("lend&barcode=0001{fields}"),
    )
}

/// The desk's answer to `operation` on the record of the patron.
fn desk(address: SocketAddr, staff: &str, patron: i64, operation: &str) -> String {
    let record = format!("/equipe/leitores/{patron}");
    let page = request(address, "GET", &record, staff, "");
    let token = csrf(&page);
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&desk=1&op={operation}");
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

#[test]
fn a_younger_patron_is_asked_about_or_refused_with_the_age() {
    let data = tempfile::tempdir().unwrap();
    let ana = reading_room(data.path(), &[]);
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE works SET audience = '18 anos';
             UPDATE patrons SET date_of_birth = '2024-01-01';",
        )
        .unwrap();
    let answers = [
        (
            "block",
            "lend&barcode=0001",
            "Next: lend another title. If the audience or the date of birth is wrong",
        ),
        (
            "confirmation",
            "lend&barcode=0001",
            "Next: confirm to lend it anyway, or lend another title.",
        ),
        ("confirmation", "confirm:0001", "Lent until"),
    ];
    for (answer, operation, said) in answers {
        choose(
            data.path(),
            ChoiceKey::YoungerThanAudience,
            ChoiceValue::Option(OptionName(answer)),
        );
        let (_server, address) = start(data.path());
        let staff = sign_in(address, "cir");
        let page = desk(address, &staff, ana, operation);
        assert!(page.contains(said), "{answer} {operation}: {page}");
        assert_eq!(
            page.contains("The audience of this title starts at 18 years"),
            operation.starts_with("lend"),
            "{answer} {operation}: {page}"
        );
    }
}

#[test]
fn a_title_had_before_is_said_only_of_who_keeps_a_reading_history() {
    let data = tempfile::tempdir().unwrap();
    let ana = reading_room(data.path(), &[]);
    choose(
        data.path(),
        ChoiceKey::AskPreviousLoan,
        ChoiceValue::Option(OptionName("hardyes")),
    );
    let sql = |sql: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    };
    sql(
        "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                                     returned_at, return_branch_id)
         SELECT i.id, p.id, i.holding_branch, '2024-03-01T10:00:00-03:00[America/Sao_Paulo]',
                '2024-03-08T23:59:00-03:00[America/Sao_Paulo]', 0,
                '2024-03-05T10:00:00-03:00[America/Sao_Paulo]', i.holding_branch
         FROM items i, patrons p WHERE i.barcode = '0001'",
    );
    sql("UPDATE patrons SET reading_history = 1");
    let (_server, address) = start(data.path());
    let staff = sign_in(address, "cir");
    let asked = lend(address, &staff, ana, "");
    assert!(
        asked.contains("The patron has borrowed this title before.")
            && !asked.contains("Lent until")
            && !asked.contains("2024"),
        "{asked}"
    );
    sql("UPDATE patrons SET reading_history = 0");
    let lent = lend(address, &staff, ana, "");
    assert!(
        lent.contains("Lent until") && !lent.contains("borrowed this title before"),
        "{lent}"
    );
}
