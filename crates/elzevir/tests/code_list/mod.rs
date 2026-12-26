// SPDX-License-Identifier: GPL-3.0-or-later
//! Lending a list of codes on the patron record, with one line for each
//! (docs/specs/catalog/barcode-scan.md, items 21 to 26; W2-18).

use elzevir_app::loans::LoanDesk as _;
use elzevir_app::patrons::PatronDesk as _;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;

use super::*;

/// Up to forty loans for the patron, Items `0006` to `0030`, and a second fictional patron
/// who has `0007`.
fn thirty_items(data: &Path, patron: i64) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for number in 6..=30 {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: InstanceId(1),
                item: ItemData {
                    barcode: Some(format!("{number:04}")),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        );
    }
    let mut other = store.patron(PatronId(patron)).unwrap().unwrap().fields;
    let (desk, category) = (other.branch, other.category);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey {
                branch: Some(desk),
                category: Some(category),
                policy: None,
            },
            values: vec![("maxissueqty".to_owned(), Some("40".to_owned()))],
        })),
    );
    "W0002".clone_into(&mut other.cardnumber);
    "Espera".clone_into(&mut other.surname);
    let WriteOutput::Patrons(PatronOutput::Added(other)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(other))),
    ) else {
        panic!("no second patron");
    };
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(
            elzevir_app::loans::CheckoutRequest {
                patron: other,
                barcode: "0007".to_owned(),
                desk,
                on_site: false,
                automatic_renewal: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                at: jiff::Zoned::now(),
            },
        )),
    );
    store.shutdown().unwrap();
}

/// Posts one operation of `patron`'s record with the list of codes in its field.
fn record(address: SocketAddr, patron: i64, account: &str) -> impl Fn(&str, &str) -> String {
    let post = desk(address, patron, account);
    move |op, codes| {
        let codes = codes.replace('\n', "%0D%0A").replace(' ', "+");
        post(op, &format!("&codes={codes}"))
    }
}

/// The lines of the list: the code, whether it was refused, and the line whole.
fn listed(page: &str) -> Vec<(String, bool, &str)> {
    page.split_once("code-lines")
        .map_or("", |(_, rest)| rest.split_once("</ol>").unwrap().0)
        .split("<li class=\"strip-line")
        .skip(1)
        .map(|line| {
            let code = line.split_once("strip-code\">").unwrap().1;
            (
                code.split_once('<').unwrap().0.to_owned(),
                line.starts_with(" strip-refused"),
                line,
            )
        })
        .collect()
}

/// The list as kept in its field.
fn kept(page: &str) -> &str {
    let (_, field) = page.split_once("id=\"code-list\"").unwrap();
    let (_, text) = field.split_once('>').unwrap();
    text.split_once("</textarea>").unwrap().0.trim_start()
}

/// The barcodes on loan to the patron, in order.
fn on_loan(data: &Path, patron: i64) -> Vec<String> {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let loans = store
        .loans(PatronId(patron), None, date(2026, 11, 20))
        .unwrap();
    store.shutdown().unwrap();
    assert!(loans.iter().all(|loan| loan.renewals == 0), "{loans:?}");
    let mut barcodes: Vec<_> = loans.into_iter().map(|loan| loan.barcode).collect();
    barcodes.sort();
    barcodes
}

#[test]
fn thirty_codes_answer_thirty_lines_in_order_and_lend_nothing_twice() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    thirty_items(data.path(), patron);
    let (server, address) = start(data.path());
    let post = record(address, patron, "cir");

    // Thirty codes, from the last to the first, one of them of no Item and one lent to
    // another patron, with blank lines and spaces.
    let mut codes: Vec<String> = (1..=30)
        .rev()
        .map(|number| format!("{number:04}"))
        .collect();
    "NONE".clone_into(&mut codes[10]);
    let list = codes.join(" \n\n ");
    let page = post("lend-list", &list);
    assert!(page.starts_with("HTTP/1.0 200 "), "{page}");
    assert_eq!(lines(&page), ["Lent from the list: 28 of 30."], "{page}");
    let said = listed(&page);
    let order: Vec<_> = said.iter().map(|(code, ..)| code.as_str()).collect();
    assert_eq!(order, codes);
    for (code, refused, line) in &said {
        match code.as_str() {
            "NONE" => {
                assert!(refused, "{line}");
                assert!(line.contains("No item has this barcode"), "{line}");
                assert!(!line.contains("<button"), "{line}");
            }
            "0007" => {
                assert!(refused, "{line}");
                assert!(line.contains("Another patron has this item"), "{line}");
                // Only a check-in frees it, so no button offers to confirm.
                assert!(!line.contains("<button"), "{line}");
                assert!(!line.contains("Espera"), "{line}");
            }
            _ => {
                assert!(!refused, "{line}");
                assert!(line.contains("Lent until"), "{line}");
                assert!(line.contains("Dom Casmurro"), "{line}");
            }
        }
    }
    // What was not lent stays in the list, in its order.
    assert_eq!(kept(&page), "NONE\n0007");

    // The same list again lends and renews nothing, and says why code by code.
    let again = post("lend-list", &list);
    assert!(again.starts_with("HTTP/1.0 422 "), "{again}");
    assert_eq!(lines(&again), ["Lent from the list: 0 of 30."], "{again}");
    let said = listed(&again);
    assert_eq!(said.len(), 30);
    assert!(said.iter().all(|(_, refused, _)| *refused));
    assert_eq!(
        again.matches("The patron already has this item").count(),
        28
    );
    assert_eq!(kept(&again), "NONE\n0007");

    drop(server);
    let expected: Vec<_> = (1..=30)
        .filter(|number| ![7, 20].contains(number))
        .map(|number| format!("{number:04}"))
        .collect();
    assert_eq!(on_loan(data.path(), patron), expected);
}

#[test]
fn the_limits_are_said_before_anything_is_lent_and_the_list_stays() {
    let data = tempfile::tempdir().unwrap();
    let patron = library(data.path());
    let (server, address) = start(data.path());
    let post = record(address, patron, "cir");

    let empty = post("lend-list", " \n\n");
    assert!(empty.starts_with("HTTP/1.0 422 "), "{empty}");
    assert_eq!(
        lines(&empty),
        ["The list has no code. Write or paste one barcode per line."]
    );
    let long = vec!["0001"; 101].join("\n");
    let over = post("lend-list", &long);
    assert!(over.starts_with("HTTP/1.0 422 "), "{over}");
    assert!(
        lines(&over)[0].starts_with("The list has 101 codes and the limit is 100 at a time"),
        "{over}"
    );
    assert!(listed(&over).is_empty(), "{over}");
    assert_eq!(kept(&over).replace('\r', ""), long);

    // The category's limit of one loan stops the second code and not the third, which has
    // its own answer; each line says what the same code says alone.
    let page = post("lend-list", "0001\n0002\nNONE");
    let said = listed(&page);
    assert_eq!(
        said.iter()
            .map(|(_, refused, _)| *refused)
            .collect::<Vec<_>>(),
        [false, true, true],
        "{page}"
    );
    let alone = desk(address, patron, "cir")("lend", "0002");
    assert!(said[1].2.contains(lines(&alone)[0]), "{page}");
    assert!(!said[1].2.contains(r#"value="confirm:0002""#), "{page}");
    assert_eq!(kept(&page), "0002\nNONE");
    // Another operation of the record leaves the list as it was.
    let renewed = post("renew%3A0001", "0002\nNONE");
    assert_eq!(kept(&renewed).replace('\r', ""), "0002\nNONE");
    // Who may open an exception goes past the limit from the line, with the reason, and the
    // code leaves the list.
    let post = record(address, patron, "exc");
    let page = post("lend-list", "0002\nNONE");
    let line = listed(&page)[0].2;
    assert!(line.contains(r#"value="confirm:0002""#), "{page}");
    let asked = post("confirm%3A0002", "0002\nNONE");
    assert!(asked.contains(r#"value="except:0002""#), "{asked}");
    assert_eq!(kept(&asked).replace('\r', ""), "0002\nNONE");
    let confirmed = post("except%3A0002", "0002\nNONE&exception_note=Teacher");
    assert!(confirmed.contains("Lent until"), "{confirmed}");
    assert_eq!(kept(&confirmed), "NONE");
    drop(server);
    assert_eq!(on_loan(data.path(), patron), ["0001", "0002"]);
}
