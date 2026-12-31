// SPDX-License-Identifier: GPL-3.0-or-later
//! The box "Renew automatically" of the checkout form, and what a loan marked for it answers
//! when renewed by hand (docs/specs/circulation/automatic-renewal.md, item 1; renewal.md,
//! item 2c).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};

use super::*;

const BOX: &str = "name=\"automatic_renewal\" value=\"1\"";

fn sql<T: rusqlite::types::FromSql>(data: &Path, query: &str) -> T {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(query, [], |row| row.get(0))
        .unwrap()
}

fn change(data: &Path, statement: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute(statement, [])
        .unwrap();
}

#[test]
fn the_desk_marks_one_loan_and_the_portal_refuses_it_when_its_time_ended() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("5".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
                ("no_auto_renewal_after".to_owned(), Some("1".to_owned())),
            ],
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains(&format!("{BOX}>")), "{page}");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!(
        "csrf={}&desk={}&op=lend&barcode=0001&automatic_renewal=1",
        csrf(&page),
        selected_desk(&page)
    );
    let lent = request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &form,
        &body,
    );
    assert_status(&lent, 200);
    // The next checkout starts with the box empty.
    assert!(lent.contains(&format!("{BOX}>")), "{lent}");
    assert_eq!(sql::<i64>(data.path(), "SELECT auto_renew FROM loans"), 1);

    // Lent long ago, the rule ended its automatic renewals; the desk and the portal say so.
    change(
        data.path(),
        "UPDATE loans SET issued_at = '2020-01-02T10:00:00-03:00[America/Sao_Paulo]'",
    );
    let body = format!(
        "csrf={}&desk={}&op=renew:0001",
        csrf(&page),
        selected_desk(&page)
    );
    let refused = request(
        address,
        "POST",
        &format!("{record}/circulacao"),
        &form,
        &body,
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("This loan renews itself, and its time to renew has ended."),
        "{refused}"
    );
    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={}&barcode=0001", csrf(&account));
    let posted = request(address, "POST", "/conta/renovar", &headers, &body);
    assert!(
        posted.contains("location: /conta?recusa=too_late"),
        "{posted}"
    );
    let account = request(address, "GET", "/conta?recusa=too_late", &patron, "");
    assert!(
        account.contains("The time to renew this loan has ended"),
        "{account}"
    );
}

#[test]
fn the_box_goes_with_the_patron_s_choice_and_the_library_s() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let shown = || {
        let (_server, address) = start(data.path());
        request(address, "GET", &record, &sign_in(address, "cir"), "")
    };
    change(data.path(), "UPDATE patrons SET auto_renew = 0");
    let page = shown();
    assert!(
        page.contains("Renew automatically (the patron turned it off)") && !page.contains(BOX),
        "{page}"
    );
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::StaffSetAutomaticRenewal),
                ChoiceValue::Boolean(false),
            )],
        }),
    );
    store.shutdown().unwrap();
    assert!(!shown().contains("Renew automatically"));
}
