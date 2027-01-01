// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own bookings, on the OPAC and through the API
//! (docs/specs/circulation/bookings.md, items 28 and 29).

use super::hold_last_day::taking_holds;
use super::*;

const PAGE: &str = "/conta/agendamentos";
const API: &str = "/api/v1/patron/bookings";

/// Turns the module on, with two bookings of `patron` and one of somebody else.
fn booked(data: &Path, patron: i64) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO module_settings (module, is_on, row_version) VALUES ('bookings', 1, 1);
         INSERT INTO patrons (cardnumber, surname, branch_id, category_id, enrolled, expires)
         SELECT 'FICT-OTHER', 'Fictional other', branch_id, category_id, enrolled, expires
         FROM patrons WHERE id = {patron};
         INSERT INTO bookings (id, patron_id, instance_id, item_id, pickup_id, starts, ends, made_at)
         SELECT n.id, coalesce(n.patron, (SELECT min(id) FROM patrons WHERE id <> {patron})),
                1, 1, 1, n.day || 'T00:00:00', n.day || 'T23:59:59',
                '2026-12-01T10:00:00+00:00[UTC]'
         FROM (SELECT 1 AS id, {patron} AS patron, '2999-12-20' AS day
               UNION ALL SELECT 2, {patron}, '2999-12-10'
               UNION ALL SELECT 3, NULL, '2999-12-15') n;"
    ))
    .unwrap();
}

fn open_ones(data: &Path) -> Vec<i64> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut statement = db.prepare("SELECT id FROM bookings ORDER BY id").unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn the_patron_sees_and_cancels_their_own_bookings_alone() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    booked(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains(PAGE), "{account}");
    let page = request(address, "GET", PAGE, &patron, "");
    let at = |booking: &str| page.find(&format!("name=\"agendamento\" value=\"{booking}\""));
    // By the day they begin.
    assert!(at("2").unwrap() < at("1").unwrap(), "{page}");
    assert_eq!(at("3"), None);

    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let cancel = |booking: i64, token: &str| {
        let body = format!("csrf={token}&agendamento={booking}");
        request(address, "POST", PAGE, &headers, &body)
    };
    assert_status(&cancel(2, "other"), 403);
    let refused = cancel(3, &token);
    assert!(refused.contains("aviso=encerrado"), "{refused}");
    let done = cancel(2, &token);
    assert!(done.contains("aviso=cancelado"), "{done}");
    assert_eq!(open_ones(data.path()), [1, 3]);
}

#[test]
fn the_api_lists_and_cancels_them() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    booked(data.path(), ana);
    let (_server, address) = start_with_password(data.path(), ana);
    let token = api_token(address);
    let me = Some(token.as_str());
    let (status, _, list) = api(address, "GET", API, API, me, "");
    assert_eq!(status, 200);
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["booking"], 2);
    assert_eq!(list[0]["first_day"], "2999-12-10");
    let cancel = |booking: i64| {
        let path = format!("{API}/{booking}");
        api(address, "DELETE", &path, &format!("{API}/{{id}}"), me, "").0
    };
    assert_eq!(cancel(3), 404);
    assert_eq!(cancel(1), 204);
    assert_eq!(cancel(1), 404);
    assert_eq!(open_ones(data.path()), [2, 3]);
}

#[test]
fn with_the_module_off_there_is_no_page() {
    let data = tempfile::tempdir().unwrap();
    let ana = taking_holds(data.path());
    let (_server, address) = start_with_password(data.path(), ana);
    let patron = patron_sign_in(address);
    assert_status(&request(address, "GET", PAGE, &patron, ""), 404);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(!account.contains(PAGE), "{account}");
    let token = api_token(address);
    assert_eq!(api(address, "GET", API, API, Some(&token), "").0, 404);
}
