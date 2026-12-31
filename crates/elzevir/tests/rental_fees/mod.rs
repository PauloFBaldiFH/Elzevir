// SPDX-License-Identifier: GPL-3.0-or-later
//! What the desk and the patron read of the fees of a loan and of its renewal, before and
//! after they are charged (docs/specs/circulation/rental-fees.md, items 9 to 12).

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};

use super::several_items::three_items;
use super::*;

/// Three Items lent for 14 days at 2.00 each, with the choices of `on` turned on.
fn renting(data: &Path, fee: &str, on: &[ChoiceKey]) -> i64 {
    let ana = three_items(data, false);
    let store = open(data);
    let values = [
        ("rental_fee", fee),
        ("maxissueqty", "5"),
        ("issuelength", "14"),
        ("renewalsallowed", "3"),
        ("renewalperiod", "7"),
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
    for choice in on {
        let row_version = store.rows().unwrap().version(*choice);
        submit(
            &store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(*choice),
                value: ChoiceValue::Boolean(true),
                row_version,
                reason: Some("Council of November".to_owned()),
            }),
        );
    }
    store.shutdown().unwrap();
    ana
}

/// How much the account of `patron` was charged in debits of `kind`, in cents.
fn charged(data: &Path, patron: i64, kind: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT coalesce(sum(amount), 0) FROM account_lines
             WHERE patron_id = ?1 AND debit_type = ?2",
            (patron, kind),
            |row| row.get(0),
        )
        .unwrap()
}

/// Posts one operation of `patron`'s record as the staff at the first branch.
fn desk(address: SocketAddr, patron: i64) -> impl Fn(&str) -> String {
    let staff = sign_in(address, "cir");
    let path = format!("/equipe/leitores/{patron}");
    let page = request(address, "GET", &path, &staff, "");
    let token = csrf(&page).to_owned();
    let headers = format!("{staff}Content-Type: application/x-www-form-urlencoded\r\n");
    move |fields| {
        request(
            address,
            "POST",
            &format!("{path}/circulacao"),
            &headers,
            &format!("csrf={token}&desk=1&{fields}"),
        )
    }
}

#[test]
fn the_desk_reads_the_fee_before_and_after_it_is_charged() {
    let data = tempfile::tempdir().unwrap();
    let ana = renting(data.path(), "2.00", &[]);
    let (_server, address) = start(data.path());
    let post = desk(address, ana);
    let staff = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &staff, "");
    assert!(page.contains("· loan fee 2.00"), "{page}");

    let lent = post("op=lend&barcode=0001");
    assert_status(&lent, 200);
    assert!(lent.contains("Loan fee of 2.00 added"), "{lent}");
    assert!(lent.contains("Circulation rules"), "{lent}");
    assert_eq!(charged(data.path(), ana, "RENT"), 200);
    assert!(lent.contains(", renewing costs 2.00"), "{lent}");

    let renewed = post("op=renew%3A0001");
    assert_status(&renewed, 200);
    assert!(renewed.contains("Renewal fee of 2.00 added"), "{renewed}");
    assert_eq!(charged(data.path(), ana, "RENT_RENEW"), 200);
}

#[test]
fn a_library_that_charges_nothing_reads_nothing_of_fees() {
    let data = tempfile::tempdir().unwrap();
    let ana = renting(data.path(), "0", &[]);
    let (_server, address) = start(data.path());
    let lent = desk(address, ana)("op=lend&barcode=0001");
    assert_status(&lent, 200);
    for word in ["loan fee", "Loan fee", "renewing costs"] {
        assert!(!lent.contains(word), "{word}: {lent}");
    }
}

#[test]
fn the_desk_confirms_the_fee_where_the_library_asks_it() {
    let data = tempfile::tempdir().unwrap();
    let ana = renting(data.path(), "2.00", &[ChoiceKey::ConfirmRentalFee]);
    let (_server, address) = start(data.path());
    let post = desk(address, ana);
    let asked = post("op=lend&barcode=0001");
    assert!(
        asked.contains("This loan has a fee of 2.00")
            && asked.contains("tell the patron the amount and confirm"),
        "{asked}"
    );
    assert_eq!(charged(data.path(), ana, "RENT"), 0);
    let lent = post("op=confirm%3A0001");
    assert_status(&lent, 200);
    assert!(lent.contains("Loan fee of 2.00 added"), "{lent}");
    assert_eq!(charged(data.path(), ana, "RENT"), 200);
}

#[test]
fn the_fees_of_a_list_pass_the_debt_limit_only_where_the_library_lets_them() {
    for (on, lent, total) in [
        (&[][..], "Lent from the list: 1 of 3.", 600),
        (
            &[ChoiceKey::ListAsksDebtOnce][..],
            "Lent from the list: 3 of 3.",
            1800,
        ),
    ] {
        let data = tempfile::tempdir().unwrap();
        // Over the 5.00 that Koha lets a patron owe.
        let ana = renting(data.path(), "6.00", on);
        let (_server, address) = start(data.path());
        let page = desk(address, ana)("op=lend-list&codes=0001%0D%0A0002%0D%0A0003");
        assert!(page.contains(lent), "{page}");
        assert_eq!(charged(data.path(), ana, "RENT"), total, "{page}");
    }
}

#[test]
fn the_patron_reads_what_a_renewal_costs_and_the_api_says_it_was_charged() {
    let data = tempfile::tempdir().unwrap();
    let ana = renting(data.path(), "2.00", &[]);
    let (_server, address) = start_with_password(data.path(), ana);
    let lent = desk(address, ana)("op=lend&barcode=0001");
    assert_status(&lent, 200);

    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains(", renewing costs 2.00"), "{account}");

    let token = api_token(address);
    let loans = "/api/v1/patron/loans";
    let (status, _, listed) = api(address, "GET", loans, loans, Some(token.as_str()), "");
    assert_eq!(status, 200, "{listed}");
    let loan = listed
        .as_array()
        .or_else(|| listed["loans"].as_array())
        .and_then(|loans| loans.first())
        .unwrap();
    assert_eq!(loan["renewal_fee"], 200, "{listed}");
    let path = format!("{loans}/{}/renewal", loan["item"]);
    let template = "/api/v1/patron/loans/{item}/renewal";
    let (status, _, renewed) = api(address, "POST", &path, template, Some(token.as_str()), "");
    assert_eq!(status, 200, "{renewed}");
    assert_eq!(renewed["fee"], 200, "{renewed}");
    assert_eq!(charged(data.path(), ana, "RENT_RENEW"), 200);
}
