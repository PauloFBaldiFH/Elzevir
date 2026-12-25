// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Return by" field of the patron record (docs/specs/circulation/checkout.md, items
//! 33 to 37; W2-16): only for who may choose the date, refused by the server when forged,
//! kept for the service when asked, and gone with the next patron.

use jiff::ToSpan;

use super::*;

/// The library of [`library`] with an account that may choose the due date, and a second
/// patron. Returns both patrons.
fn choosing(data: &Path) -> [i64; 2] {
    let first = library(data);
    several_loans(data, first);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "due".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::ChooseDueDate,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 'W0002', 'Leitora', branch_id, category_id, enrolled, expires FROM patrons",
            [],
        )
        .unwrap();
    [first, connection.last_insert_rowid()]
}

/// The field as the page shows it: the date and whether it is kept; `None` without one.
fn field(page: &str) -> Option<(String, bool)> {
    let strip = page.split_once("id=\"chosen-due\"")?.1;
    let strip = strip.split_once("</details>").unwrap().0;
    let day = value_after(strip, "name=\"due\" value=\"").to_owned();
    assert_eq!(strip.contains("data-in-force"), !day.is_empty(), "{strip}");
    Some((day, strip.contains("name=\"keep_due\" value=\"1\" checked")))
}

#[test]
fn the_date_is_chosen_only_with_the_permission_and_the_server_checks_it() {
    let data = tempfile::tempdir().unwrap();
    let [patron, _] = choosing(data.path());
    let (server, address) = start(data.path());

    let at_desk = desk(address, patron, "cir");
    let forged = at_desk("confirm%3A0001", "&due=2099-06-30");
    assert!(forged.starts_with("HTTP/1.0 422 "), "{forged}");
    assert!(
        forged.contains("This account does not have the Choose the due date permission."),
        "{forged}"
    );
    assert_eq!(field(&forged), None);

    let at_desk = desk(address, patron, "due");
    // What is not a date never lends with the loan period instead.
    let garbled = at_desk("lend", "0001&due=tomorrow");
    assert!(garbled.starts_with("HTTP/1.0 400 "), "{garbled}");
    let past = at_desk("lend", "0001&due=2020-01-02");
    assert!(
        past.contains("The date chosen, 2020-01-02, is before today, so the loan starts overdue.")
            && past.contains("value=\"confirm:0001\""),
        "{past}"
    );
    // The date stays in its field, to be corrected or confirmed.
    assert_eq!(field(&past), Some(("2020-01-02".to_owned(), false)));
    // After the loan period: the fact, its source and who can let it through.
    let beyond = at_desk("lend", "0001&due=2099-06-30");
    assert!(
        beyond.contains("The date chosen, 2099-06-30, is after the loan period, which ends ")
            && beyond.contains("loan period and the calendar of this policy")
            && beyond.contains("An account with the Desk exceptions permission can open it"),
        "{beyond}"
    );
    assert!(beyond.contains("name=\"authorizer_password\""), "{beyond}");
    let forged = at_desk("except%3A0001", "&due=2099-06-30&exception_note=forged");
    assert!(
        forged.contains("Nothing was done: the username and the password of who authorizes"),
        "{forged}"
    );
    drop(server);
}

/// The date serves every code of a list, and waits with the ones that were not lent.
#[test]
fn the_date_serves_a_whole_list_of_codes() {
    let data = tempfile::tempdir().unwrap();
    let [patron, next] = choosing(data.path());
    // The second Item waits for the other patron, so its loan asks to be confirmed.
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                created_at, priority, found)
             SELECT ?1, instance_id, id, holding_branch, '2026-11-01',
                    '2026-11-01T10:00:00Z', 0, 'W' FROM items WHERE barcode = '0002'",
            [next],
        )
        .unwrap();
    let (server, address) = start(data.path());
    let soon = jiff::Zoned::now()
        .checked_add(3.days())
        .unwrap()
        .date()
        .to_string();
    let until = format!("Lent until {soon}");
    let at_desk = desk(address, patron, "due");
    let list = at_desk("lend-list", &format!("&codes=0001%0D%0A0002&due={soon}"));
    assert_eq!(list.matches(&until).count(), 1, "{list}");
    assert!(list.contains("value=\"confirm:0002\""), "{list}");
    assert_eq!(field(&list), Some((soon.clone(), false)));
    let answer = at_desk("confirm%3A0002", &format!("&codes=0002&due={soon}"));
    assert!(answer.contains(&until), "{answer}");
    assert_eq!(field(&answer), Some((String::new(), false)));
    drop(server);
}

/// A text no Item has as its barcode leaves the date in the field, and the Item offered from
/// the catalog instead (desk-search.md, item 5) is lent until it.
#[test]
fn the_date_serves_an_item_offered_by_the_catalog_search() {
    let data = tempfile::tempdir().unwrap();
    let [patron, _] = choosing(data.path());
    let (server, address) = start(data.path());
    let soon = jiff::Zoned::now()
        .checked_add(3.days())
        .unwrap()
        .date()
        .to_string();
    let at_desk = desk(address, patron, "due");
    let unknown = at_desk("lend", &format!("words+of+a+title&due={soon}"));
    assert!(unknown.contains("No item has this barcode."), "{unknown}");
    assert_eq!(field(&unknown), Some((soon.clone(), false)));
    let lent = at_desk("lend%3A0001", &format!("&due={soon}"));
    assert!(lent.contains(&format!("Lent until {soon}")), "{lent}");
    assert_eq!(field(&lent), Some((String::new(), false)));
    drop(server);
}

#[test]
fn a_kept_date_serves_the_next_readings_and_goes_with_the_next_patron() {
    let data = tempfile::tempdir().unwrap();
    let [patron, next] = choosing(data.path());
    let (server, address) = start(data.path());
    let soon = jiff::Zoned::now()
        .checked_add(3.days())
        .unwrap()
        .date()
        .to_string();
    let cookie = sign_in(address, "due");
    let get = |path: &str| request(address, "GET", path, &cookie, "");
    let record = format!("/equipe/leitores/{patron}");
    let page = get(&record);
    assert_eq!(field(&page), Some((String::new(), false)));
    let fields = format!(
        "csrf={}&desk={}",
        value_after(&page, "name=\"csrf\" value=\""),
        value_after(&page, "name=\"desk\" value=\"")
    );
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| {
        request(
            address,
            "POST",
            &format!("{record}/circulacao"),
            &headers,
            &format!("{fields}&{body}"),
        )
    };

    // For one reading: lent until the date, and the field is empty again.
    let once = post(&format!("op=lend&barcode=0001&due={soon}"));
    assert!(once.contains(&format!("Lent until {soon}")), "{once}");
    assert_eq!(field(&once), Some((String::new(), false)));
    // The same Item read twice, the date still on the form that was sent again.
    let twice = post(&format!("op=lend&barcode=0001&due={soon}"));
    assert!(
        twice.contains(&format!("due {soon}. Nothing was")),
        "{twice}"
    );
    assert_eq!(field(&twice), Some((String::new(), false)));
    // For the service: the answer keeps it, and so does the record opened again.
    let kept = post(&format!("op=confirm:0002&due={soon}&keep_due=1"));
    assert!(kept.contains(&format!("Lent until {soon}")), "{kept}");
    assert_eq!(field(&kept), Some((soon.clone(), true)));
    assert_eq!(field(&get(&record)), Some((soon.clone(), true)));
    // An empty field stops keeping it.
    post("op=renew:0002");
    assert_eq!(field(&get(&record)), Some((String::new(), false)));

    // Another patron's record opens without it, and the way back does not bring it.
    post(&format!("op=confirm:0003&due={soon}&keep_due=1"));
    assert_eq!(field(&get(&record)), Some((soon.clone(), true)));
    let other = get(&format!("/equipe/leitores/{next}"));
    assert_eq!(field(&other), Some((String::new(), false)));
    assert_eq!(field(&get(&record)), Some((String::new(), false)));

    let history = get(&format!("{record}/historico"));
    assert!(
        history.contains(&format!(
            "Lent 0003 with the due date {soon} asked for at the desk"
        )),
        "{history}"
    );
    drop(server);
}
