// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans of the desk in a report (docs/specs/operations/reports.md, "Loans in a report").

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, sign_in, start};
use super::{STUDIO, import, run, shelve};

#[test]
fn a_report_of_loans_says_its_branches_and_asks_for_the_desk() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
            VALUES (71, 'P71', 'Fictional', 71, 71, '2024-01-01', '2030-01-01');
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (90, 7001, 71, 71, '2026-03-02T09:05:07-03:00[America/Sao_Paulo]',
             '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0);
         INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due, on_site,
                                     returned_at, return_branch_id, category_id, loan_id) VALUES
            (7002, NULL, 72, '2026-03-01T10:00:00-03:00[America/Sao_Paulo]',
             '2026-03-15T23:59:00-03:00[America/Sao_Paulo]', 0,
             '2026-03-05T18:40:00-03:00[America/Sao_Paulo]', 71, 71, 80),
            (7003, NULL, 72, '2026-03-01T10:00:00-03:00[America/Sao_Paulo]',
             '2026-03-15T23:59:00-03:00[America/Sao_Paulo]', 0,
             '2026-03-05T18:40:00-03:00[America/Sao_Paulo]', 72, 71, 81);",
    )
    .unwrap();
    let grant = |sql: &str| {
        let account = "(SELECT id FROM staff_accounts WHERE login = 'sender')";
        db.execute(&sql.replace("ACCOUNT", account), []).unwrap();
    };
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let loans = json!({
        "version": 2, "entity": "loan", "questions": [{"name": "since"}],
        "show": {"rows": {
            "columns": [
                {"field": "item.barcode"}, {"field": "issued_at"}, {"field": "due_on"},
                {"field": "returned_at"}, {"field": "open"}, {"field": "category"}
            ],
            "order": [{"by": "issued_at"}]
        }},
        "filter": {"where": {"field": "issued_at", "is": {"at_least": {"question": "since"}}}}
    });
    assert_status(&import(addr, &sender, "Loans", &loans), 303);
    let path = format!("{STUDIO}/1/rodar");
    let ask = |form: &str| run(addr, &sender, &path, &format!("q.since=2026-03-01{form}"));

    let refused = ask("");
    assert_status(&refused, 403);
    assert!(refused.contains("This report reads “Loan”, which needs the permission “"));
    assert!(!refused.contains("report-lines") && !refused.contains("C0001"));
    let file = ask("&format=csv");
    assert_status(&file, 403);
    assert!(!file.contains("C0001"));

    grant("INSERT INTO staff_permissions (staff_id, permission) VALUES (ACCOUNT, 'operate_desk')");
    let nowhere = ask("");
    assert_status(&nowhere, 200);
    assert!(nowhere.contains("This account has no report branches"));
    assert!(!nowhere.contains("C0001"));

    grant("INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (ACCOUNT, 71)");
    let page = ask("");
    assert_status(&page, 200);
    // A day is asked as a day, and the third loan never passed by this branch.
    assert!(page.contains(r#"<input type="date" id="q-since""#));
    assert!(page.contains("2 lines in the whole report."), "{page}");
    assert!(page.contains("Loans counted here are those lent or returned at: East."));
    let returned = "<td>C0002</td><td>2026-03-01 10:00</td><td>2026-03-15</td>\
                    <td>2026-03-05 18:40</td><td>No</td><td>Adult</td>";
    let open = "<td>C0001</td><td>2026-03-02 09:05</td><td>2026-03-16</td><td></td>\
                <td>Yes</td><td>Adult</td>";
    let (first, second) = (page.find(returned), page.find(open));
    assert!(first.is_some() && first < second, "{page}");

    let file = ask("&format=csv");
    assert_status(&file, 200);
    assert!(
        file.contains("C0001,2026-03-02 09:05:07,2026-03-16,,Yes,Adult"),
        "{file}"
    );
}
