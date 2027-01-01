// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing the marked loans of the patron record, or all of them, with what happened to
//! each (docs/specs/circulation/renewal.md, items 16 to 19; W2-04 and W2-17).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckoutRequest, LoanDesk as _, RenewRequest};
use elzevir_app::patrons::PatronDesk as _;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;

use super::*;

const LENT: [&str; 5] = ["0001", "0002", "0003", "0004", "0005"];

fn store(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn circulate(store: &ElzevirStore, command: CirculationCommand) -> CirculationOutput {
    match submit(store, WriteCommand::Circulation(command)) {
        WriteOutput::Circulation(output) => output,
        other => panic!("{other:?}"),
    }
}

/// Five loans of the patron, renewable once. `0001` was renewed already and another
/// fictional patron waits for `0002`. Returns the other patron.
fn five_loans(data: &Path, patron: i64) -> i64 {
    several_loans(data, patron);
    set_rules(
        data,
        &[
            ("renewalsallowed", Some("1")),
            ("renewalperiod", Some("7")),
            ("reservesallowed", Some("5")),
            ("holds_per_record", Some("1")),
        ],
    );
    let store = store(data);
    let mut other = store.patron(PatronId(patron)).unwrap().unwrap().fields;
    "W0002".clone_into(&mut other.cardnumber);
    "Espera".clone_into(&mut other.surname);
    let desk = other.branch;
    let WriteOutput::Patrons(PatronOutput::Added(other)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(other))),
    ) else {
        panic!("no second patron");
    };
    let at = Zoned::now();
    for barcode in LENT {
        circulate(
            &store,
            CirculationCommand::Checkout(CheckoutRequest {
                patron: PatronId(patron),
                barcode: barcode.to_owned(),
                desk,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at.clone(),
            }),
        );
    }
    circulate(
        &store,
        CirculationCommand::Renew(RenewRequest {
            barcode: "0001".to_owned(),
            override_limit: false,
            exception: None,
            desk: Some(desk),
            at: at.clone(),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        }),
    );
    circulate(
        &store,
        CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: other,
            barcode: "0002".to_owned(),
            level: HoldLevel::Item,
            pickup: desk,
            from: None,
            until: None,
            note: None,
            at,
            send: None,
            by_patron: false,
        }),
    );
    store.shutdown().unwrap();
    other.0
}

/// Posts the batch form of `patron`'s record: `fields` after the token.
fn batch(address: SocketAddr, patron: i64, account: &str) -> impl Fn(&str) -> String {
    let cookie = sign_in(address, account);
    let path = format!("/equipe/leitores/{patron}");
    let page = request(address, "GET", &path, &cookie, "");
    let token = value_after(&page, "name=\"csrf\" value=\"").to_owned();
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    move |fields| {
        request(
            address,
            "POST",
            &format!("{path}/emprestimos"),
            &headers,
            &format!("csrf={token}&{fields}"),
        )
    }
}

/// The barcodes with a renewal, in order.
fn renewed(data: &Path, patron: i64) -> Vec<String> {
    let store = store(data);
    let mut renewed: Vec<String> = store
        .loans(PatronId(patron), None, date(2026, 11, 20))
        .unwrap()
        .into_iter()
        .filter(|loan| loan.renewals == 1)
        .map(|loan| loan.barcode)
        .collect();
    renewed.sort();
    store.shutdown().unwrap();
    renewed
}

#[test]
fn renewing_all_renews_what_it_can_and_explains_the_rest() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    five_loans(data.path(), patron);
    let (server, address) = start(data.path());

    let page = batch(address, patron, "cir")("op=renew-all");
    // Something was renewed, so the page is not a refusal.
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    let said = lines(&page);
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said[0].starts_with("3 loans renewed until "), "{said:?}");
    // One line for each reason, with the record's own words: fact, source, next step. The
    // other patron is never named.
    let of = |barcode: &str| {
        let start = format!("Not renewed: Dom Casmurro ({barcode}). ");
        said.iter()
            .find_map(|line| line.strip_prefix(start.as_str()))
            .unwrap_or_else(|| panic!("{barcode}: {said:?}"))
    };
    let at_desk = desk(address, patron, "cir");
    for barcode in ["0001", "0002"] {
        let alone = at_desk(&format!("renew%3A{barcode}"), "");
        assert_eq!(lines(&alone), [of(barcode)], "{barcode}");
    }
    assert!(
        of("0001").contains("the rule allows 1. Source:"),
        "{said:?}"
    );
    assert!(!page.contains("Espera"), "{page}");
    // The answer stays in the section, and lists every loan.
    assert!(
        page.contains(r#"data-section="emprestimos">"#),
        "the Loans section is open: {page}"
    );
    assert_eq!(page.matches("data-loan-row=").count(), 5);

    // Nothing is left to renew: the whole answer is a refusal, and the loans with the same
    // reason share one line.
    let again = batch(address, patron, "cir")("op=renew-all");
    assert!(again.starts_with("HTTP/1.0 422 "), "{again}");
    let said = lines(&again);
    assert_eq!(said.len(), 2, "{said:?}");
    let many = said.iter().find(|line| line.contains("(0001)")).unwrap();
    assert!(
        ["0003", "0004", "0005"]
            .iter()
            .all(|barcode| many.contains(barcode)),
        "{many}"
    );
    drop(server);
    assert_eq!(
        renewed(data.path(), patron),
        ["0001", "0003", "0004", "0005"]
    );
}

#[test]
fn only_marked_loans_of_this_patron_are_renewed() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let other = five_loans(data.path(), patron);
    let (server, address) = start(data.path());
    let post = batch(address, patron, "cir");

    // No mark and an unknown operation change nothing.
    let none = post("op=renew-marked");
    assert!(none.starts_with("HTTP/1.0 422 "), "{none}");
    assert_eq!(
        lines(&none),
        ["Mark at least one loan to renew, or renew all."]
    );
    assert!(post("op=return-all").starts_with("HTTP/1.0 400 "));
    let forged = request(
        address,
        "POST",
        &format!("/equipe/leitores/{patron}/emprestimos"),
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            sign_in(address, "cir")
        ),
        "csrf=other&op=renew-all",
    );
    assert!(forged.starts_with("HTTP/1.0 403 "), "{forged}");

    // The marks of this record reach no loan from another patron's record.
    let elsewhere = batch(address, other, "cir")("loan=0003&op=renew-marked");
    assert_eq!(
        lines(&elsewhere),
        ["Not renewed: 0003 is no longer on loan to this patron."]
    );

    let marked = post("loan=0003&loan=0005&op=renew-marked");
    assert!(marked.starts_with("HTTP/1.0 200 "), "{marked}");
    let said = lines(&marked);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("2 loans renewed until "), "{said:?}");

    // A patron without loans has no such section.
    let empty = request(
        address,
        "GET",
        &format!("/equipe/leitores/{other}?secao=emprestimos"),
        &sign_in(address, "cir"),
        "",
    );
    assert!(empty.starts_with("HTTP/1.0 200 "), "{empty}");
    assert!(!empty.contains("data-section=\"emprestimos\""), "{empty}");
    drop(server);
    assert_eq!(renewed(data.path(), patron), ["0001", "0003", "0005"]);
}

/// Lends the first four Items ten days ago for seven days at 1.00 a day late.
fn four_late_loans(data: &Path, patron: i64) {
    several_loans(data, patron);
    set_rules(
        data,
        &[
            ("issuelength", Some("7")),
            ("renewalperiod", Some("14")),
            ("renewalsallowed", Some("1")),
            ("fine", Some("1.00")),
            ("chargeperiod", Some("1")),
        ],
    );
    let store = store(data);
    let desk = store
        .patron(PatronId(patron))
        .unwrap()
        .unwrap()
        .fields
        .branch;
    for barcode in &LENT[..4] {
        circulate(
            &store,
            CirculationCommand::Checkout(CheckoutRequest {
                patron: PatronId(patron),
                barcode: (*barcode).to_owned(),
                desk,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: Zoned::now()
                    .checked_sub(jiff::Span::new().days(10))
                    .unwrap(),
            }),
        );
    }
    store.shutdown().unwrap();
}

/// The record's batch, its one renewal and the renewal desk say the overdue fine they
/// charged, and the fines are closed (renewal.md, item 6a).
#[test]
fn renewing_late_loans_says_the_fine_charged() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    four_late_loans(data.path(), patron);
    let (server, address) = start(data.path());
    let fine_of = |said: &[&str]| -> i64 {
        said.iter()
            .find_map(|line| line.strip_prefix("Overdue fine: "))
            .unwrap_or_else(|| panic!("{said:?}"))
            .trim_end_matches('.')
            .replace('.', "")
            .parse()
            .unwrap()
    };

    let marked = batch(address, patron, "cir")("loan=0001&loan=0002&op=renew-marked");
    let two = fine_of(&lines(&marked));
    let one = fine_of(&lines(&desk(address, patron, "cir")("renew%3A0003", "")));
    assert_eq!(two, one * 2, "the batch says one total");

    let cookie = sign_in(address, "cir");
    let path = "/equipe/circulacao/renovacao";
    let page = request(address, "GET", path, &cookie, "");
    let token = value_after(&page, "name=\"csrf\" value=\"");
    let scanned = request(
        address,
        "POST",
        path,
        &format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&barcode=0004"),
    );
    assert_eq!(fine_of(&lines(&scanned)), one);
    drop(server);

    let store = store(data.path());
    let owed: Vec<i64> = store
        .account(PatronId(patron))
        .unwrap()
        .iter()
        .map(|line| line.outstanding.0)
        .collect();
    assert_eq!(owed, [one; 4]);
    store.shutdown().unwrap();
}

/// With the library's choice, paying the fines at the desk renews the loans, and the record
/// says until when, or why one was not (renewal.md, item 6d).
#[test]
fn paying_the_fines_says_which_loans_it_renewed() {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    };
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    four_late_loans(data.path(), patron);
    let store = store(data.path());
    // The library's own setup already saved a choice.
    let row_version = store.circulation_row().unwrap().row_version;
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::RenewWhenFineIsPaid),
            value: ChoiceValue::Boolean(true),
            row_version,
            reason: None,
        }),
    );
    let at = Zoned::now();
    circulate(&store, CirculationCommand::ChargeOverdues { at });
    // One loan has no renewal left.
    let once = store
        .loans(PatronId(patron), None, date(2026, 11, 20))
        .unwrap()[0]
        .item;
    store.shutdown().unwrap();
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    database
        .execute("UPDATE loans SET renewals = 1 WHERE item_id = ?1", [once.0])
        .unwrap();
    let owed: i64 = database
        .query_row("SELECT sum(outstanding) FROM account_lines", [], |row| {
            row.get(0)
        })
        .unwrap();
    drop(database);

    let (_server, address) = start(data.path());
    let cookie = sign_in(address, "adm");
    let record = format!("/equipe/leitores/{patron}");
    let page = request(address, "GET", &record, &cookie, "");
    let paid = request(
        address,
        "POST",
        &format!("{record}/conta"),
        &format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "csrf={}&desk={}&send={}&op=pay&amount={}.{:02}",
            value_after(&page, "name=\"csrf\" value=\""),
            value_after(&page, "name=\"desk\" value=\""),
            value_after(&page, "name=\"send\" value=\""),
            owed / 100,
            owed % 100
        ),
    );
    let said = lines(&paid);
    assert_eq!(said.len(), 4, "{said:?}");
    assert!(said[0].starts_with("Paid "), "{said:?}");
    assert!(said[1].starts_with("3 loans renewed until "), "{said:?}");
    // Paid a moment before, so the desk does not ask for it again (account.md, item 9).
    assert!(
        said[2].starts_with("Overdue fine: ") && said[2].ends_with(", already settled."),
        "{said:?}"
    );
    assert!(
        said[3].starts_with("Not renewed: ") && said[3].contains("renewed 1 time"),
        "{said:?}"
    );
}
