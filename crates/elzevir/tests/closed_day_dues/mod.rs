// SPDX-License-Identifier: GPL-3.0-or-later
//! Closing a day tells what is due on it and offers to postpone it, through the running server:
//! EMP-15 of the audit of 2026-12 (docs/specs/circulation/calendar.md, items 21 to 24).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::loans::CheckoutRequest;
use elzevir_domain::patron::PatronId;

use super::*;

#[test]
fn closing_a_day_offers_to_postpone_what_is_due_on_it() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let now = jiff::Timestamp::now().in_tz("America/Sao_Paulo").unwrap();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![("issuelength".to_owned(), Some("7".to_owned()))],
        })),
    );
    let WriteOutput::Circulation(CirculationOutput::CheckedOut(lent)) = submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(patron),
            barcode: "0001".to_owned(),
            desk: central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: now,
        })),
    ) else {
        panic!("not lent");
    };
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cookie = sign_in(address, "adm");
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let path = "/equipe/admin/calendario";
    let page = request(address, "GET", path, &cookie, "");
    assert!(!page.contains(r#"value="postpone""#), "{page}");
    let csrf = value_after(&page, "name=\"csrf\" value=\"").to_owned();
    let due = lent.due.date();
    let post = |fields: &str| {
        let form = format!("csrf={csrf}&branch={}&{fields}", central.0);
        let answer = request(address, "POST", path, &headers, &form);
        let page = answer
            .lines()
            .find_map(|line| line.strip_prefix("location: "))
            .unwrap_or_else(|| panic!("{answer}"));
        let page = page.split('#').next().unwrap();
        request(address, "GET", page, &cookie, "")
    };
    let closed = post(&format!("action=dates&first={due}&title=Enchente"));
    assert!(
        closed.contains("One loan is due on a day this branch is closed"),
        "{closed}"
    );
    let postponed = post("action=postpone");
    assert!(
        postponed.contains("One due date postponed to the next open day."),
        "{postponed}"
    );
    assert!(!postponed.contains(r#"value="postpone""#), "{postponed}");
    // Nothing was left to do, and the page says so.
    let again = post("action=postpone");
    assert!(
        again.contains("No due date had to be postponed."),
        "{again}"
    );
    // The Item tells it.
    let store = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let new: String = store
        .query_row("SELECT due FROM loans", [], |row| row.get(0))
        .unwrap();
    assert!(
        new.starts_with(&due.tomorrow().unwrap().to_string()),
        "{new}"
    );
    // Whoever only lends does not reach the calendar.
    let desk = sign_in(address, "cir");
    let refused = request(
        address,
        "POST",
        path,
        &format!("{desk}Content-Type: application/x-www-form-urlencoded\r\n"),
        "action=postpone&branch=1&csrf=x",
    );
    assert!(refused.starts_with("HTTP/1.0 403 "), "{refused}");
    drop(server);
}
