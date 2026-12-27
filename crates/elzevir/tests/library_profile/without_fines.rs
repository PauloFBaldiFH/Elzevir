// SPDX-License-Identifier: GPL-3.0-or-later
//! The library without fines (docs/specs/operations/library-profiles.md, items 29 to 32).

use super::*;

/// The page zeroes the rules that charge, says how many fines stay owed, and the choices
/// about fines say they have no effect.
#[test]
fn a_library_without_fines_zeroes_the_rules_and_forgives_nothing() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let sql = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    sql.execute_batch(
        "INSERT INTO branches (id, name) VALUES (7, 'North');
         INSERT INTO circulation_rules (kind, value) VALUES ('fine', '0.50');
         INSERT INTO circulation_rules (kind, value, branch_id) VALUES ('fine', '0.25', 7);
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (3, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, category_id, branch_id, surname, enrolled, expires)
             VALUES (5, 'F1', 3, 7, 'Sample', '2026-01-01', '2030-01-01');
         INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                                    branch_id, created_at, updated_at)
             VALUES (5, 'OVERDUE', 'RETURNED', 900, 900, 7,
                     '2026-12-01T10:00:00-03:00[America/Bahia]',
                     '2026-12-01T10:00:00-03:00[America/Bahia]');",
    )
    .unwrap();
    drop(sql);
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let get = |path: &str| request(address, "GET", path, &admin, "");
    assert_says(&get(PROFILE), &["Library without fines"]);
    let quiet = "no circulation rule of your library charges an overdue fine";
    assert!(!get(PAGE).contains(quiet));

    let page = get(&format!("{PROFILE}?perfil=without-fines"));
    assert_status(&page, 200);
    assert_says(
        &page,
        &["fine is still owed", "It does not forgive", "North"],
    );
    assert!(!page.contains("Sample"), "the page names no patron");
    let boxes = marked(&page);
    assert!(boxes.contains(&"fine".to_owned()), "{boxes:?}");
    assert!(boxes.contains(&"fine_7_-_-".to_owned()), "{boxes:?}");
    let (token, read) = (csrf(&page), read(&page));
    let mut fields = vec![
        ("csrf", token.as_str()),
        ("perfil", "without-fines"),
        ("lido", read.as_str()),
        ("reason", "The council decided"),
    ];
    fields.extend(boxes.iter().map(|name| ("marcar", name.as_str())));
    assert_status(&post(address, &admin, PROFILE, &fields), 303);
    assert_says(
        &get("/equipe/admin/escolhas/historico"),
        &["Library profile applied: Library without fines"],
    );
    assert_says(&get(PAGE), &[quiet]);
    // What was owed is still owed.
    let again = get(&format!("{PROFILE}?perfil=without-fines"));
    assert_says(&again, &["fine is still owed"]);
    drop(server);
}
