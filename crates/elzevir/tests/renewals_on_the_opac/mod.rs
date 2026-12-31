// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron renewing and reserving alone, on the OPAC and through the API
//! (docs/specs/opac/patron-account.md, items 17 to 23a).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionSet,
};

use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange};
use jiff::{ToSpan, Zoned};

use super::*;
use crate::store_access::lend_first_item;

#[test]
fn the_patron_renews_a_loan_on_the_opac_while_renewals_are_left() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    // Lent today, so the seven days of the renewal go after the seven days of the loan.
    let lent = Zoned::now();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("1".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: lent.clone(),
        })),
    );
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    assert!(page.contains("One renewal left"), "{page}");
    assert!(page.contains("action=\"/conta/renovar\""));
    let token = csrf(&page).to_owned();
    let renew = |token: &str, barcode: &str| {
        request(
            address,
            "POST",
            "/conta/renovar",
            &format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&barcode={barcode}"),
        )
    };
    assert_status(&renew("forged", "0001"), 403);
    let renewed = renew(&token, "0001");
    assert_status(&renewed, 303);
    assert!(
        renewed.contains("location: /conta?renovado=0001#loans-title"),
        "{renewed}"
    );
    let page = request(address, "GET", "/conta?renovado=0001", &patron, "");
    let due = lent.date() + 14.days();
    assert!(
        page.contains(&format!("Renewed “Dom Casmurro”; it is now due {due}.")),
        "{page}"
    );
    assert!(page.contains("No renewals left"));
    assert!(!page.contains("action=\"/conta/renovar\""));

    let again = renew(&token, "0001");
    assert!(
        again.contains("location: /conta?recusa=too_many"),
        "{again}"
    );
    let page = request(address, "GET", "/conta?recusa=too_many", &patron, "");
    assert!(page.contains("This loan has no renewals left."));
    let unknown = renew(&token, "9999");
    assert!(unknown.contains("recusa=no_loan"), "{unknown}");
    // Without a patron session the renewal leads to the sign-in form.
    let visitor = request(
        address,
        "POST",
        "/conta/renovar",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        &format!("csrf={token}&barcode=0001"),
    );
    assert_status(&visitor, 303);
    assert!(visitor.contains("location: /conta/entrar"));
}

/// A patron whose enrolment ended, with Item `0001` on loan, in a library where such a patron
/// may not do `actions` alone.
fn expired(data: &Path, actions: &str) -> i64 {
    let ana = library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("5".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
                ("reservesallowed".to_owned(), Some("3".to_owned())),
            ],
        })),
    );
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::ExpiredPatronMayNot),
                ChoiceValue::OptionSet(OptionSet::from_text(actions).unwrap()),
            )],
        }),
    );
    lend_first_item(&store, ana, "2026-11-19T10:00:00-03:00");
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute("UPDATE patrons SET expires = '2020-01-31'", [])
        .unwrap();
    ana
}

/// The page, the form and the API answer the same.
#[test]
fn an_expired_patron_renews_alone_only_where_the_library_lets_them() {
    let why = "Your enrolment has ended. Renew it at the library desk to renew loans here again.";
    for (actions, refused) in [("hold", false), ("renew", true)] {
        let data = tempfile::tempdir().unwrap();
        let ana = expired(data.path(), actions);
        let (_server, address) = start_with_password(data.path(), ana);
        let patron = patron_sign_in(address);
        let page = request(address, "GET", "/conta", &patron, "");
        assert_eq!(page.contains(why), refused, "{page}");
        assert_eq!(
            page.contains("action=\"/conta/renovar\""),
            !refused,
            "{page}"
        );
        let token = api_token(address);
        let (_, _, loans) = api(
            address,
            "GET",
            "/api/v1/patron/loans",
            "/api/v1/patron/loans",
            Some(&token),
            "",
        );
        let path = format!("/api/v1/patron/loans/{}/renewal", loans[0]["item"]);
        let (status, _, answer) = api(
            address,
            "POST",
            &path,
            "/api/v1/patron/loans/{item}/renewal",
            Some(&token),
            "",
        );
        let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
        let form = format!("csrf={}&barcode=0001", csrf(&page));
        let posted = request(address, "POST", "/conta/renovar", &headers, &form);
        assert_status(&posted, 303);
        if refused {
            assert_eq!((status, &answer["reason"]), (409, &"expired".into()));
            assert!(
                posted.contains("location: /conta?recusa=expired"),
                "{posted}"
            );
        } else {
            assert_eq!(status, 200, "{answer}");
            assert!(
                posted.contains("location: /conta?renovado=0001"),
                "{posted}"
            );
            // Each says where it was asked, which decides the branch it is counted for.
            let asked: Vec<bool> = rusqlite::Connection::open(data.path().join("elzevir.db"))
                .unwrap()
                .prepare(
                    "SELECT coalesce(json_extract(command, '$.Circulation.Renew.through_api'), 0)
                     FROM audit_log WHERE kind = 'circ.renew' ORDER BY seq",
                )
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(asked, [true, false]);
        }
    }
}

/// What the library leaves out of renewals is not renewed on the page nor through the API
/// (docs/specs/circulation/renewal.md, item 9b).
#[test]
fn an_item_left_out_of_renewals_is_not_renewed_by_the_patron() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    for command in [
        CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("renewalsallowed".to_owned(), Some("5".to_owned())),
                ("renewalperiod".to_owned(), Some("7".to_owned())),
            ],
        }),
        CirculationCommand::ChangeNoRenewal(NoRenewalChange {
            items: NoRenewal::Collection(None),
            renews: false,
        }),
    ] {
        submit(&store, WriteCommand::Circulation(command));
    }
    lend_first_item(&store, ana, "2026-11-19T10:00:00-03:00");
    store.shutdown().unwrap();
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let page = request(address, "GET", "/conta", &patron, "");
    let posted = request(
        address,
        "POST",
        "/conta/renovar",
        &format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&barcode=0001", csrf(&page)),
    );
    assert!(
        posted.contains("location: /conta?recusa=left_out"),
        "{posted}"
    );
    let why = request(address, "GET", "/conta?recusa=left_out", &patron, "");
    assert!(
        why.contains("The library does not renew items like this one."),
        "{why}"
    );
    let token = api_token(address);
    let (_, _, loans) = api(
        address,
        "GET",
        "/api/v1/patron/loans",
        "/api/v1/patron/loans",
        Some(&token),
        "",
    );
    let (status, _, answer) = api(
        address,
        "POST",
        &format!("/api/v1/patron/loans/{}/renewal", loans[0]["item"]),
        "/api/v1/patron/loans/{item}/renewal",
        Some(&token),
        "",
    );
    assert_eq!((status, &answer["reason"]), (409, &"left_out".into()));
}

#[test]
fn an_expired_patron_reserves_alone_only_where_the_library_lets_them() {
    for (actions, refused) in [("renew", false), ("hold", true)] {
        let data = tempfile::tempdir().unwrap();
        let ana = expired(data.path(), actions);
        let (_server, address) = start_with_password(data.path(), ana);
        let token = api_token(address);
        let holds = "/api/v1/patron/holds";
        let hold = r#"{"instance": 1, "pickup": 1}"#;
        let patron = patron_sign_in(address);
        let page = "/conta/reservar/1";
        let form = request(address, "GET", page, &patron, "");
        let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = format!("csrf={}&pickup={}", csrf(&form), selected_option(&form));
        if refused {
            let (status, _, answer) = api(address, "POST", holds, holds, Some(&token), hold);
            assert_eq!((status, &answer["reason"]), (409, &"expired".into()));
            let posted = request(address, "POST", page, &headers, &body);
            assert_status(&posted, 422);
            assert!(
                posted.contains(
                    "Your enrolment has ended. Renew it at the library desk to place holds here again."
                ),
                "{posted}"
            );
        } else {
            let posted = request(address, "POST", page, &headers, &body);
            assert_status(&posted, 303);
        }
    }
}
