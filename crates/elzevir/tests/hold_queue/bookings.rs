// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeping an Item for a patron between two days, on the pages of the staff
//! (docs/specs/circulation/bookings.md, items 2, 11 and 18 to 21; card H-01b).

use jiff::ToSpan as _;

use super::*;

const LIST: &str = "/equipe/circulacao/agendamentos";
const BOOKABLE: &str = "/equipe/circulacao/agendamentos/materiais";

/// The library of [`queued`] without holds. `fila` manages the bookings and `regras` says what
/// may be booked. Returns the patrons and the title.
fn unheld(data: &Path) -> (Vec<i64>, i64) {
    let (ids, instance) = queued(data);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "DELETE FROM holds;
         INSERT INTO circulation_rules (kind, value)
             VALUES ('maxissueqty', '5'), ('issuelength', '14');
         INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'manage_bookings' FROM staff_accounts WHERE login = 'fila';",
    )
    .unwrap();
    (ids, instance)
}

fn turn_on(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO module_settings (module, is_on, row_version) VALUES ('bookings', 1, 1)",
        [],
    )
    .unwrap();
}

fn get(address: SocketAddr, who: &str, path: &str) -> String {
    request(address, "GET", path, who, "")
}

/// Posts `fields` with the token of `page`.
fn post(address: SocketAddr, (who, page): (&str, &str), path: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        path,
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={}&{fields}", csrf(page)),
    )
}

/// `regras` says that the Items of the first policy may be booked.
fn may_be_booked(address: SocketAddr) {
    let rules = sign_in(address, "regras");
    let page = get(address, &rules, BOOKABLE);
    assert_status(&page, 200);
    let policy = after(&page, "name=\"politica\" value=\"");
    let fields = format!("op=politicas&politica={policy}");
    let saved = post(address, (&rules, &page), BOOKABLE, &fields);
    assert_status(&saved, 303);
    let page = get(address, &rules, BOOKABLE);
    assert!(
        page.contains(&format!("name=\"politica\" value=\"{policy}\" checked")),
        "{page}"
    );
}

/// The value the pickup of the form comes with.
fn pickup(page: &str) -> &str {
    after(page.split_once("name=\"pickup\"").unwrap().1, "value=\"")
}

#[test]
fn a_copy_is_booked_from_the_title_changed_and_cancelled() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = unheld(data.path());
    turn_on(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let title = format!("{LIST}/titulo/{instance}");

    // Nothing is for booking until the library says so.
    let page = get(address, &who, &title);
    assert!(
        page.contains("No copy of this title may be booked now"),
        "{page}"
    );
    may_be_booked(address);

    let catalog = get(address, &who, "/equipe/acervo");
    assert!(catalog.contains(&format!("href=\"{title}\"")), "{catalog}");
    let page = get(address, &who, &title);
    let desk = pickup(&page).to_owned();
    let (first, last) = (today() + 3.days(), today() + 5.days());
    let form = |patron: &str, (first, last): (jiff::civil::Date, jiff::civil::Date)| {
        format!("leitor={patron}&first-day={first}&last-day={last}&pickup={desk}&exemplar=")
    };
    let made = post(
        address,
        (&who, &page),
        &title,
        &form("W0001", (first, last)),
    );
    assert_status(&made, 303);
    let page = get(address, &who, &title);
    assert!(page.contains("The booking was made."), "{page}");
    // The calendar has three days taken for that copy, and none for the other.
    assert_eq!(page.matches("<td class=\"muted\">Booked</td>").count(), 3);
    let later = get(
        address,
        &who,
        &format!("{title}?desde={}", today() + 14.days()),
    );
    assert!(!later.contains(">Booked</td>"), "{later}");
    assert!(later.contains("Days before"), "{later}");

    // The days turned around are refused, and what was typed stays.
    let fields = form("W0002", (last, first));
    let refused = post(address, (&who, &page), &title, &fields);
    assert_status(&refused, 422);
    assert!(
        refused.contains("The booking ends before it begins."),
        "{refused}"
    );
    assert!(refused.contains("value=\"W0002\""), "{refused}");
    // The other copy takes the same days; for a third patron there is none.
    let page = get(address, &who, &title);
    let made = post(
        address,
        (&who, &page),
        &title,
        &form("W0002", (first, last)),
    );
    assert_status(&made, 303);
    let full = post(
        address,
        (&who, &page),
        &title,
        &form("W0003", (first, last)),
    );
    assert_status(&full, 422);
    assert!(full.contains("As much time is free from"), "{full}");

    // The list, the record of the patron and the page of the booking.
    let page = get(address, &who, &format!("{LIST}?unidade=todas"));
    assert!(page.contains("Leitor 01"), "{page}");
    assert!(page.contains("2 open bookings"), "{page}");
    let booking = after(&page, &format!("<a href=\"{LIST}/")).to_owned();
    let record = get(address, &who, &format!("/equipe/leitores/{}", ids[0]));
    assert!(record.contains("id=\"bookings-of-patron\""), "{record}");
    let own = format!("{LIST}/{booking}");
    assert!(record.contains(&format!("href=\"{own}\"")), "{record}");
    let page = get(address, &who, &own);
    let version = after(&page, "name=\"versao\" value=\"");
    let longer = format!(
        "op=alterar&versao={version}&first-day={first}&last-day={}&pickup={desk}&exemplar=",
        last + 1.day()
    );
    assert_status(&post(address, (&who, &page), &own, &longer), 303);
    // The version of before is no longer good.
    let stale = post(address, (&who, &page), &own, &longer);
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this booking"), "{stale}");
    let cancelled = post(address, (&who, &page), &own, "op=cancelar&motivo=");
    assert_status(&cancelled, 303);
    let page = get(address, &who, &format!("{LIST}?unidade=todas"));
    assert!(!page.contains(&format!("\"{own}\"")), "{page}");
    let gone = get(address, &who, &own);
    assert!(gone.contains("This booking is no longer open"), "{gone}");
    drop(server);
}

/// The desk is offered the loan until the day before, and takes it with one yes (item 11).
#[test]
fn the_checkout_is_offered_until_the_day_before_the_booking() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = unheld(data.path());
    turn_on(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    may_be_booked(address);
    let title = format!("{LIST}/titulo/{instance}");
    let page = get(address, &who, &title);
    let item: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT id FROM items WHERE barcode = '0002'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let (first, last) = (today() + 3.days(), today() + 5.days());
    let made = post(
        address,
        (&who, &page),
        &title,
        &format!(
            "leitor=W0001&first-day={first}&last-day={last}&pickup={}&exemplar={item}",
            pickup(&page)
        ),
    );
    assert_status(&made, 303);

    let record = format!("/equipe/leitores/{}", ids[1]);
    let loans = format!("{record}/circulacao");
    let page = get(address, &who, &record);
    let desk = after(page.split_once("name=\"desk\"").unwrap().1, "value=\"");
    let fields = format!("op=lend&barcode=0002&desk={desk}");
    let asked = post(address, (&who, &page), &loans, &fields);
    assert!(asked.contains("Someone booked this item from"), "{asked}");
    assert!(asked.contains("It can be lent until"), "{asked}");
    assert!(!asked.contains("Leitor 01"), "{asked}");
    let agreed = after(&asked, "name=\"asked\" value=\"").replace(' ', "+");
    let yes = post(
        address,
        (&who, &asked),
        &loans,
        &format!("op=confirm%3A0002&barcode=&desk={desk}&asked={agreed}"),
    );
    assert!(
        yes.starts_with("HTTP/1.0 303 ") || yes.starts_with("HTTP/1.0 200 "),
        "{yes}"
    );
    let due: String = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT due FROM loans", [], |row| row.get(0))
        .unwrap();
    let before = (first - 1.day()).to_string();
    assert!(due.starts_with(&before), "{due}");
    drop(server);
}

#[test]
fn with_the_module_off_or_without_the_permission_nothing_is_there() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance) = unheld(data.path());
    let title = format!("{LIST}/titulo/{instance}");
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    for path in [LIST, title.as_str(), BOOKABLE] {
        assert_status(&get(address, &who, path), 404);
    }
    for path in ["/equipe/acervo", "/equipe/circulacao"] {
        let page = get(address, &who, path);
        assert!(!page.contains("agendamentos"), "{page}");
    }
    drop(server);

    turn_on(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "res");
    for path in [LIST, title.as_str(), BOOKABLE] {
        assert_status(&get(address, &who, path), 403);
    }
    let catalog = get(address, &who, "/equipe/acervo");
    assert!(!catalog.contains("agendamentos"), "{catalog}");
    let record = get(address, &who, &format!("/equipe/leitores/{}", ids[0]));
    assert!(!record.contains("bookings-of-patron"), "{record}");
    drop(server);
}

/// The form has times only where something is lent by the hour (items 30 and 35).
#[test]
fn what_is_lent_by_the_hour_is_booked_by_the_hour() {
    let data = tempfile::tempdir().unwrap();
    let (_, instance) = unheld(data.path());
    turn_on(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let title = format!("{LIST}/titulo/{instance}");
    may_be_booked(address);
    let page = get(address, &who, &title);
    assert!(!page.contains("name=\"from-hour\""), "{page}");
    drop(server);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO circulation_rules (kind, value) VALUES ('lengthunit', 'hours')",
        [],
    )
    .unwrap();
    drop(db);

    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let page = get(address, &who, &title);
    let desk = pickup(&page).to_owned();
    let day = today() + 3.days();
    let form = |patron: &str, from: &str, until: &str| {
        format!(
            "leitor={patron}&first-day={day}&last-day={day}&from-hour={from}&until-hour={until}\
             &pickup={desk}&exemplar="
        )
    };
    let missing = post(address, (&who, &page), &title, &form("W0001", "10:00", ""));
    assert_status(&missing, 422);
    assert!(missing.contains("One of the times is missing"), "{missing}");
    assert!(missing.contains("value=\"10:00\""), "{missing}");
    for until in ["12:00", "13:00"] {
        let fields = form("W0001", "10:00", until);
        assert_status(&post(address, (&who, &page), &title, &fields), 303);
    }
    let page = get(address, &who, &title);
    assert!(page.contains("Booked 10:00 to 12:00"), "{page}");
    let full = post(
        address,
        (&who, &page),
        &title,
        &form("W0001", "11:00", "12:00"),
    );
    assert_status(&full, 422);
    assert!(full.contains("As much time is free from"), "{full}");
    assert!(full.contains(" 12:00."), "{full}");
    let booking = after(&page, &format!("<a href=\"{LIST}/"));
    let one = get(address, &who, &format!("{LIST}/{booking}"));
    assert!(one.contains("name=\"from-hour\" value=\"10:00\""), "{one}");
    drop(server);
}
