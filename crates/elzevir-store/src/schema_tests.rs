// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn migrations_apply_once_and_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    drop(open_writer(&path).unwrap());
    let connection = open_writer(&path).unwrap();
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, latest_version());
    let mode: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn a_commit_reaches_the_disk_before_the_screen_says_it_is_done() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    // The first opening writes a new database, and the second one finds it ready.
    for _ in 0..2 {
        let connection = open_writer(&path).unwrap();
        let setting = |name: &str| -> i64 {
            connection
                .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(setting("synchronous"), 2, "2 is FULL");
        assert_eq!(setting("fullfsync"), 1);
    }
}

#[test]
fn restore_preflight_accepts_legacy_and_current_images_and_refuses_future_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.sqlite");
    let original = Connection::open(&path).unwrap();
    original.execute_batch(MIGRATIONS.first().unwrap()).unwrap();
    original.pragma_update(None, "user_version", 1).unwrap();
    drop(original);
    assert_eq!(crate::inspect_snapshot(&path).unwrap().schema_version, 1);
    drop(open_writer(&path).unwrap());
    assert_eq!(
        crate::inspect_snapshot(&path).unwrap().schema_version,
        latest_version()
    );
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", latest_version() + 1)
        .unwrap();
    assert!(matches!(
        crate::inspect_snapshot(&path),
        Err(StoreError::SchemaTooNew { .. })
    ));
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let connection = open_writer(&path).unwrap();
    connection
        .pragma_update(None, "user_version", latest_version() + 1)
        .unwrap();
    drop(connection);
    assert!(matches!(
        open_writer(&path),
        Err(StoreError::SchemaTooNew { .. })
    ));
}

#[test]
fn migration_108_gives_news_and_pages_to_whoever_administers() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 107, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 107, 108, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted(
            "SELECT staff_id FROM staff_permissions WHERE permission = 'news_and_pages'
             ORDER BY staff_id"
        ),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions
             WHERE permission = 'news_and_pages' ORDER BY profile_id"
        ),
        [1]
    );
}

#[test]
fn migration_120_gives_purchase_suggestions_to_whoever_administers() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 119, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 119, 120, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'purchase_suggestions'"),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions
             WHERE permission = 'purchase_suggestions'"
        ),
        [1]
    );
}

#[test]
fn migrations_118_and_119_give_every_page_an_address_name() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 117, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO contents (id, kind, title, body, audience, published_on, updated_at)
             VALUES (1, 'page', 'Horário de funcionamento', 'x', 'opac', NULL, 0),
                    (2, 'news', 'Recesso', 'x', 'opac', '2026-12-01', 0),
                    (3, 'page', 'Horário de funcionamento', 'x', 'both', NULL, 0),
                    (4, 'page', '2026', 'x', 'staff', NULL, 0);",
        )
        .unwrap();
    migrate_range(&mut connection, 117, 119, false).unwrap();
    let mut statement = connection
        .prepare("SELECT id, slug FROM contents ORDER BY id")
        .unwrap();
    let slugs: Vec<(i64, Option<String>)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        slugs,
        [
            (1, Some("horario-de-funcionamento".to_owned())),
            (2, None),
            (3, Some("horario-de-funcionamento-2".to_owned())),
            (4, Some("page-4".to_owned())),
        ]
    );
    // The rebuilt table refuses a page without a name, a news item with one, a name that
    // breaks the rules and one another page has.
    for refused in [
        "INSERT INTO contents (kind, title, body, audience, updated_at) VALUES ('page', 'a', 'x', 'opac', 0)",
        "INSERT INTO contents (kind, title, body, audience, published_on, updated_at, slug) VALUES ('news', 'a', 'x', 'opac', '2026-12-01', 0, 'a')",
        "INSERT INTO contents (kind, title, body, audience, updated_at, slug) VALUES ('page', 'a', 'x', 'opac', 0, '123')",
        "INSERT INTO contents (kind, title, body, audience, updated_at, slug) VALUES ('page', 'a', 'x', 'opac', 0, 'Horario')",
        "INSERT INTO contents (kind, title, body, audience, updated_at, slug) VALUES ('page', 'a', 'x', 'opac', 0, 'a--b')",
        "INSERT INTO contents (kind, title, body, audience, updated_at, slug) VALUES ('page', 'a', 'x', 'opac', 0, 'page-4')",
    ] {
        assert!(connection.execute(refused, []).is_err(), "{refused}");
    }
    connection
        .execute(
            "INSERT INTO page_former_slugs (slug, page_id) VALUES ('horario', 1)",
            [],
        )
        .unwrap();
}

#[test]
fn migration_124_publishes_every_page_in_its_home_list_and_keeps_its_former_names() {
    // A content's id, state, `on_home` and `in_footer`.
    type PageColumns = (i64, Option<String>, Option<i64>, Option<i64>);
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 123, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO contents (id, kind, title, body, audience, published_on, updated_at, slug)
             VALUES (1, 'page', 'Horário', 'x', 'opac', NULL, 0, 'horario'),
                    (2, 'news', 'Recesso', 'x', 'opac', '2026-12-01', 0, NULL);
             INSERT INTO contents (id, kind, title, body, audience, place, updated_at)
             VALUES (3, 'block', 'Rodapé', 'x', 'opac', 'opac_footer', 0);
             INSERT INTO page_former_slugs (slug, page_id) VALUES ('horas', 1);
             INSERT INTO branches (id, name) VALUES (1, 'Centro');",
        )
        .unwrap();
    migrate_range(&mut connection, 123, 124, false).unwrap();
    let mut statement = connection
        .prepare("SELECT id, state, on_home, in_footer FROM contents ORDER BY id")
        .unwrap();
    let rows: Vec<PageColumns> = statement
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            (1, Some("published".to_owned()), Some(1), Some(0)),
            (2, None, None, None),
            (3, None, None, None),
        ]
    );
    let former: i64 = connection
        .query_row(
            "SELECT page_id FROM page_former_slugs WHERE slug = 'horas'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(former, 1);
    let page = "INSERT INTO contents (kind, title, body, audience, branch_id, published_on,
                    expires_on, updated_at, slug, state, on_home, in_footer)
                VALUES ('page', 'a', 'x', ";
    // A page without a state, a staff or one-branch page in the footer, a window that
    // ends before it starts and a news item with a state are refused.
    for refused in [
        format!("{page}'opac', NULL, NULL, NULL, 0, 'a', NULL, 1, 0)"),
        format!("{page}'staff', NULL, NULL, NULL, 0, 'b', 'draft', 0, 1)"),
        format!("{page}'opac', 1, NULL, NULL, 0, 'c', 'draft', 0, 1)"),
        format!("{page}'opac', NULL, '2026-12-10', '2026-12-09', 0, 'd', 'draft', 0, 0)"),
        format!("{page}'opac', NULL, NULL, NULL, 0, 'e', 'hidden', 0, 0)"),
        "INSERT INTO contents (kind, title, body, audience, published_on, updated_at, state)
         VALUES ('news', 'a', 'x', 'opac', '2026-12-01', 0, 'draft')"
            .to_owned(),
    ] {
        assert!(connection.execute(&refused, []).is_err(), "{refused}");
    }
    connection
        .execute(
            &format!("{page}'both', NULL, '2026-12-10', NULL, 0, 'f', 'draft', 0, 1)"),
            [],
        )
        .unwrap();
}

#[test]
fn migration_139_gives_currencies_to_whoever_administers_and_keeps_one_active() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 138, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 138, 139, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'currencies'"),
        [1]
    );
    assert_eq!(
        granted("SELECT profile_id FROM staff_profile_permissions WHERE permission = 'currencies'"),
        [1]
    );
    let insert = |code: &str, rate: i64, state: &str| {
        connection.execute(
            "INSERT INTO currencies (code, symbol, symbol_first, symbol_space, rate, state)
             VALUES (?1, '$', 1, 0, ?2, ?3)",
            rusqlite::params![code, rate, state],
        )
    };
    insert("BRL", 100_000, "active").unwrap();
    insert("USD", 543_000, "offered").unwrap();
    assert!(
        insert("EUR", 100_000, "active").is_err(),
        "a second active currency"
    );
    assert!(
        insert("EUR", 610_000, "active").is_err(),
        "an active rate other than 1"
    );
    assert!(
        insert("eur", 610_000, "offered").is_err(),
        "lower-case code"
    );
    assert!(insert("EUR", 0, "offered").is_err(), "rate zero");
    assert!(insert("USD", 1, "archived").is_err(), "a code twice");
}

#[test]
fn migration_142_gives_budgets_and_funds_to_whoever_administers() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 141, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 141, 142, false).unwrap();
    let granted = |sql: &str| -> Vec<(i64, String)> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let expected: Vec<(i64, String)> = ["all_funds", "budgets", "funds"]
        .into_iter()
        .map(|permission| (1, permission.to_owned()))
        .collect();
    assert_eq!(
        granted(
            "SELECT staff_id, permission FROM staff_permissions
             WHERE permission IN ('budgets', 'funds', 'all_funds') ORDER BY 1, 2"
        ),
        expected
    );
    assert_eq!(
        granted(
            "SELECT profile_id, permission FROM staff_profile_permissions
             WHERE permission IN ('budgets', 'funds', 'all_funds') ORDER BY 1, 2"
        ),
        expected
    );
    let budget = |first: &str, last: &str, total: Option<i64>| {
        connection.execute(
            "INSERT INTO budgets (description, first_day, last_day, total, active, locked)
             VALUES ('2027', ?1, ?2, ?3, 1, 0)",
            rusqlite::params![first, last, total],
        )
    };
    budget("2027-01-01", "2027-12-31", Some(1_000_000_000)).unwrap();
    assert!(
        budget("2027-01-01", "2026-12-31", None).is_err(),
        "days out of order"
    );
    assert!(
        budget("2027-1-1", "2027-12-31", None).is_err(),
        "a day not written in full"
    );
    assert!(
        budget("2027-01-01", "2027-12-31", Some(0)).is_err(),
        "a total of zero"
    );
    let fund = |code: &str, key: &str, allocated: i64, access: &str| {
        connection.execute(
            "INSERT INTO funds (budget_id, code, code_key, name, allocated, access)
             VALUES (1, ?1, ?2, 'Livros', ?3, ?4)",
            rusqlite::params![code, key, allocated, access],
        )
    };
    fund("LIV", "liv", 600_000_000, "anyone").unwrap();
    assert!(
        fund("Liv", "liv", 0, "anyone").is_err(),
        "a code twice in a budget"
    );
    assert!(
        fund("REV", "rev", -1, "anyone").is_err(),
        "a negative amount"
    );
    assert!(fund("REV", "rev", 0, "nobody").is_err(), "an unknown rule");
    assert!(
        connection
            .execute("UPDATE funds SET parent_id = id", [])
            .is_err(),
        "a fund under itself"
    );
    assert!(
        connection.execute("DELETE FROM budgets", []).is_err(),
        "a budget with funds"
    );
}

#[test]
fn migration_152_gives_vendors_to_whoever_administers_and_keeps_claims_reachable() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 151, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 151, 152, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'vendors'"),
        [1]
    );
    assert_eq!(
        granted("SELECT profile_id FROM staff_profile_permissions WHERE permission = 'vendors'"),
        [1]
    );
    connection
        .execute(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Agência', 1, '')",
            [],
        )
        .unwrap();
    let contact = |place: i64, email: &str, claims: bool, primary: bool| {
        connection.execute(
            "INSERT INTO vendor_contacts (vendor_id, place, name, position, phone, other_phone,
                 email, notes, serial_claims, serials_primary)
             VALUES (1, ?1, '', '', '', '', ?2, '', ?3, ?4)",
            rusqlite::params![place, email, claims, primary],
        )
    };
    contact(0, "a@example.org", true, true).unwrap();
    assert!(
        contact(1, "", true, false).is_err(),
        "claims without an address"
    );
    assert!(
        contact(1, "b@example.org", false, true).is_err(),
        "a second primary contact for serials"
    );
    assert!(
        connection
            .execute(
                "INSERT INTO vendors (name, active, notes) VALUES ('', 1, '')",
                []
            )
            .is_err(),
        "a vendor without a name"
    );
    connection.execute("DELETE FROM vendors", []).unwrap();
    assert!(granted("SELECT vendor_id FROM vendor_contacts").is_empty());
}

#[test]
fn migration_155_gives_library_lists_to_whoever_catalogues() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 154, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'catalogo', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'cataloguing'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Catalogação'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'cataloguing'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 154, 155, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'public_lists'"),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'public_lists'"
        ),
        [1]
    );
    let list = |name: &str, sort: &str| {
        connection.execute(
            "INSERT INTO record_lists (name, sort, created_at, changed_at) VALUES (?1, ?2, 0, 0)",
            [name, sort],
        )
    };
    list("Novidades", "added").unwrap();
    assert!(list("", "title").is_err(), "a list without a name");
    assert!(list(&"a".repeat(101), "title").is_err(), "a name too long");
    assert!(
        list("Outra", "copyrightdate").is_err(),
        "a sort it does not know"
    );
}

#[test]
fn migration_156_gives_labels_and_cards_to_whoever_catalogues_and_adds_the_factory_sheets() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 155, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'catalogo', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'cataloguing'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Catalogação'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'cataloguing'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 155, 156, false).unwrap();
    let rows = |sql: &str| -> Vec<String> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        rows(
            "SELECT CAST(staff_id AS TEXT) FROM staff_permissions
              WHERE permission = 'labels_and_cards'"
        ),
        ["1"]
    );
    assert_eq!(
        rows(
            "SELECT CAST(profile_id AS TEXT) FROM staff_profile_permissions
              WHERE permission = 'labels_and_cards'"
        ),
        ["1"]
    );
    assert_eq!(
        rows("SELECT kind || ' ' || factory FROM print_sheets ORDER BY id"),
        ["labels a4_labels_65", "cards a4_cards_10"]
    );
    // The checks keep each value in range, whatever the domain was told.
    for (what, sql) in [
        (
            "a sheet without a name",
            "INSERT INTO print_sheets (kind, unit, page_width, page_height, label_width,
                 label_height, top_margin, left_margin, top_padding, left_padding, columns,
                 rows, column_gap, row_gap)
             VALUES ('labels', 'mm', 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 0, 0)",
        ),
        ("a hundred columns", "UPDATE print_sheets SET columns = 100"),
        ("a negative gap", "UPDATE print_sheets SET row_gap = -1"),
        ("an unknown unit", "UPDATE print_sheets SET unit = 'agate'"),
        (
            "an offset past 50 mm",
            "INSERT INTO printer_adjustments (name, unit, offset_across, offset_down,
                 creep_across, creep_down)
             VALUES ('Laser', 'mm', 50001, 0, 0, 0)",
        ),
    ] {
        assert!(connection.execute(sql, []).is_err(), "{what}");
    }
    connection
        .execute_batch(
            "INSERT INTO print_sheets (kind, name, unit, page_width, page_height, label_width,
                 label_height, top_margin, left_margin, top_padding, left_padding, columns,
                 rows, column_gap, row_gap)
             VALUES ('labels', 'Lombada', 'cm', 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 0, 0)",
        )
        .unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO print_sheets (kind, name, unit, page_width, page_height,
                     label_width, label_height, top_margin, left_margin, top_padding,
                     left_padding, columns, rows, column_gap, row_gap)
                 VALUES ('labels', 'LOMBADA', 'cm', 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 0, 0)",
                [],
            )
            .is_err(),
        "a name taken by a sheet of the same kind, ignoring case"
    );
}

#[test]
fn migration_159_lets_whoever_receives_issues_claim_them_and_counts_from_zero() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 158, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'periodicos', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'receive_issues'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Periódicos'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'receive_issues'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 158, 159, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'claim_issues'"),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'claim_issues'"
        ),
        [1]
    );
    let columns = granted(
        "SELECT count(*) FROM pragma_table_info('serial_issues')
         WHERE name IN ('claims', 'claimed_on')",
    );
    assert_eq!(columns, [2]);
}

#[test]
fn migration_160_takes_the_claim_text_and_keeps_the_librarys_texts() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 159, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO notice_texts (kind, subject, body) VALUES ('HOLD', 'Reserva', '{items}');",
        )
        .unwrap();
    assert!(
        connection
            .execute_batch("INSERT INTO notice_texts VALUES ('CLAIM', 'Reclamação', '{issues}');")
            .is_err()
    );
    migrate_range(&mut connection, 159, 160, false).unwrap();
    connection
        .execute_batch("INSERT INTO notice_texts VALUES ('CLAIM', 'Reclamação', '{issues}');")
        .unwrap();
    let kinds: Vec<String> = connection
        .prepare("SELECT kind FROM notice_texts ORDER BY kind")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["CLAIM", "HOLD"]);
    // A claim goes to a vendor's e-mail only: there is no short text for it.
    assert!(
        connection
            .execute_batch("INSERT INTO notice_short_texts VALUES ('CLAIM', 'x');")
            .is_err()
    );
}

#[test]
fn migration_164_keeps_the_history_of_a_deleted_item_and_lets_cataloguers_delete() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 163, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'catalogo', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'cataloguing'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Catalogação'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'cataloguing'), (2, 'circulation');
             INSERT INTO branches (id, name) VALUES (1, 'Central');",
        )
        .unwrap();
    let use_of = |connection: &Connection, item: i64| {
        connection.execute(
            "INSERT INTO local_uses (item_id, branch_id, used_at) VALUES (?1, 1, '2026-12-11')",
            [item],
        )
    };
    // Before, the history must name an Item that exists.
    assert!(use_of(&connection, 999).is_err());
    migrate_range(&mut connection, 163, 164, false).unwrap();
    let rows = |connection: &Connection, sql: &str| -> Vec<String> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        rows(
            &connection,
            "SELECT CAST(staff_id AS TEXT) FROM staff_permissions
              WHERE permission = 'delete_items'"
        ),
        ["1"]
    );
    assert_eq!(
        rows(
            &connection,
            "SELECT CAST(profile_id AS TEXT) FROM staff_profile_permissions
              WHERE permission = 'delete_items'"
        ),
        ["1"]
    );
    history_keeps_a_gone_items_number(&connection);
    // Every step can run again, keeping what the tables hold.
    migrate_range(&mut connection, 163, 164, false).unwrap();
    assert_eq!(
        rows(
            &connection,
            "SELECT CAST(count(*) AS TEXT) FROM local_uses
             UNION ALL SELECT CAST(count(*) AS TEXT) FROM returned_loans
             UNION ALL SELECT CAST(count(*) AS TEXT) FROM transfers"
        ),
        ["1", "1", "1"]
    );
}

/// The history tables after migration 164: they name an Item that is gone, and keep their
/// other references and the transfers' triggers.
fn history_keeps_a_gone_items_number(connection: &Connection) {
    let rows = |sql: &str| -> Vec<String> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    // Now the ended loans, transfers and holds, the notices and the local uses keep an
    // Item's number once it is gone; the other references stay.
    connection
        .execute(
            "INSERT INTO local_uses (item_id, branch_id, used_at) VALUES (999, 1, '2026-12-11')",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO returned_loans (item_id, branch_id, issued_at, due, on_site,
                                         returned_at, return_branch_id)
             VALUES (999, 1, '2026-12-01', '2026-12-08', 0, '2026-12-05', 1)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (999, 1, 1, 'Manual', '2026-12-11')",
            [],
        )
        .unwrap();
    assert!(
        connection
            .execute(
                "INSERT INTO local_uses (item_id, branch_id, used_at) VALUES (1, 2, 'x')",
                [],
            )
            .is_err(),
        "a branch that does not exist"
    );
    for table in [
        "returned_loans",
        "transfers",
        "ended_holds",
        "notice_items",
        "local_uses",
    ] {
        let to_items = rows(&format!(
            "SELECT \"table\" FROM pragma_foreign_key_list('{table}') WHERE \"table\" = 'items'"
        ));
        assert!(to_items.is_empty(), "{table} still refers to items");
    }
    assert_eq!(
        rows(
            "SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'transfers'
              ORDER BY name"
        ),
        [
            "availability_transfer_added",
            "availability_transfer_changed",
            "availability_transfer_removed"
        ]
    );
}

#[test]
fn migration_163_brings_the_factory_spine_design_on_the_factory_sheet() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 163, false).unwrap();
    let (factory, name, sheet, design): (String, Option<String>, String, String) = connection
        .query_row(
            "SELECT d.factory, d.name, s.factory, d.design
             FROM label_designs d JOIN print_sheets s ON s.id = d.sheet_id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (factory.as_str(), name, sheet.as_str()),
        ("spine", None, "a4_labels_65")
    );
    let design: elzevir_domain::label_design::Design = serde_json::from_str(&design).unwrap();
    assert_eq!(
        design,
        elzevir_domain::label_design::Design::factory_spine()
    );
    assert!(
        connection
            .execute(
                "INSERT INTO label_designs (name, design) VALUES ('X', 'not json')",
                []
            )
            .is_err(),
        "the design is a JSON document"
    );
    // The switch keeps each Koha layout's number as kind 18 (item 51).
    connection
        .execute_batch("INSERT INTO koha_keys VALUES (18, '7', 1);")
        .unwrap();
    assert!(
        connection
            .execute_batch("INSERT INTO koha_keys VALUES (19, '7', 1);")
            .is_err()
    );
}

#[test]
fn migration_167_sets_the_factory_design_and_sheet_as_printing_defaults() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 167, false).unwrap();
    let (design, sheet): (String, String) = connection
        .query_row(
            "SELECT d.factory, s.factory FROM label_print_defaults p
             JOIN label_designs d ON d.id = p.design_id
             JOIN print_sheets s ON s.id = p.sheet_id",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((design.as_str(), sheet.as_str()), ("spine", "a4_labels_65"));
    assert!(
        connection
            .execute_batch("INSERT INTO label_print_defaults (id) VALUES (2);")
            .is_err(),
        "the defaults are one row"
    );
}

#[test]
fn migration_171_keeps_the_ended_holds_of_a_deleted_instance() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 170, false).unwrap();
    connection
        .execute_batch("INSERT INTO branches (id, name) VALUES (1, 'Central');")
        .unwrap();
    let ended = |connection: &Connection, instance: i64| {
        connection.execute(
            "INSERT INTO ended_holds (instance_id, pickup_id, placed_on, ended_at, outcome)
             VALUES (?1, 1, '2026-12-01', '2026-12-02', 'CANCELLED')",
            [instance],
        )
    };
    // Before, an ended hold must name an Instance that exists.
    assert!(ended(&connection, 999).is_err());
    migrate_range(&mut connection, 170, 171, false).unwrap();
    // Now it keeps the number of an Instance that is gone (item-batches.md, item 32).
    ended(&connection, 999).unwrap();
    connection
        .execute(
            "INSERT INTO deleted_instances (id, work_id, title, marcxml, deleted_at)
             VALUES (999, 7, 'Registro fictício', '<record/>', '2026-12-12T00:00:00Z')",
            [],
        )
        .unwrap();
    // Every step can run again, keeping what the tables hold.
    migrate_range(&mut connection, 170, 171, false).unwrap();
    let counts: (i64, i64) = connection
        .query_row(
            "SELECT (SELECT count(*) FROM ended_holds), (SELECT count(*) FROM deleted_instances)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (1, 1));
    let index: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'ended_holds_by_patron'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index, 1);
}

#[test]
fn migration_182_lets_whoever_edits_subscriptions_renew_them_and_check_their_expiry() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 181, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'periodicos', ''), (2, 'recebimento', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'edit_subscriptions'),
                 (2, 'staff_interface'), (2, 'receive_issues');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Periódicos'), (2, 'Recebimento');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'edit_subscriptions'), (2, 'receive_issues');",
        )
        .unwrap();
    migrate_range(&mut connection, 181, 182, false).unwrap();
    let granted = |sql: &str| -> Vec<(i64, String)> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let expected = [
        (1, "check_expiry".to_owned()),
        (1, "renew_subscriptions".to_owned()),
    ];
    assert_eq!(
        granted(
            "SELECT staff_id, permission FROM staff_permissions
             WHERE permission IN ('renew_subscriptions', 'check_expiry') ORDER BY 1, 2"
        ),
        expected
    );
    assert_eq!(
        granted(
            "SELECT profile_id, permission FROM staff_profile_permissions
             WHERE permission IN ('renew_subscriptions', 'check_expiry') ORDER BY 1, 2"
        ),
        expected
    );
    // The step runs again, for fixtures that rebuild an older schema.
    connection
        .execute_batch(include_str!("subscription_renewal.sql"))
        .unwrap();
}

#[test]
fn migration_184_reads_a_vendor_of_task_10_4_as_a_new_one_starts_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 183, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Agência Fictícia', 1, '');
             INSERT INTO vendor_contacts (vendor_id, place, name, position, phone, other_phone,
                 email, notes, serial_claims, serials_primary)
             VALUES (1, 0, 'Ana', '', '', '', 'ana@example.org', '', 1, 1);",
        )
        .unwrap();
    migrate_range(&mut connection, 183, 184, false).unwrap();
    let stored = crate::vendors::read_vendor(&connection, elzevir_app::vendors::VendorId(1))
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.vendor.purchasing,
        elzevir_domain::acquisitions::purchasing::Purchasing::new_vendor()
    );
    let contact = &stored.vendor.contacts[0];
    assert!(contact.serial_claims && contact.serials_primary);
    assert!(!contact.orders && !contact.acquisitions_claims && !contact.acquisitions_primary);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 183, 184, false).unwrap();
}

#[test]
fn migration_186_gives_the_contracts_permission_to_vendors_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 185, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'compras', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'vendors'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Aquisição'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'vendors'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 185, 186, false).unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions WHERE permission = 'contracts'";
    let profiles =
        "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'contracts'";
    assert_eq!(holders(&connection, accounts), [1]);
    assert_eq!(holders(&connection, profiles), [1]);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 185, 186, false).unwrap();
    assert_eq!(holders(&connection, accounts), [1]);
}

#[test]
fn migration_203_gives_delete_baskets_to_administration_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 202, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'compras', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Compras');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');",
        )
        .unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions
                    WHERE permission = 'delete_baskets' ORDER BY 1";
    let profiles = "SELECT profile_id FROM staff_profile_permissions
                    WHERE permission = 'delete_baskets' ORDER BY 1";
    for _ in 0..2 {
        // The step runs again, for fixtures that rebuild an older schema.
        migrate_range(&mut connection, 202, 203, false).unwrap();
        assert_eq!(holders(&connection, accounts), [1]);
        assert_eq!(holders(&connection, profiles), [1]);
    }
}

#[test]
fn migration_210_makes_basket_groups_gives_their_permission_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 209, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'compras', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Compras');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');",
        )
        .unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions
                    WHERE permission = 'basket_groups' ORDER BY 1";
    let profiles = "SELECT profile_id FROM staff_profile_permissions
                    WHERE permission = 'basket_groups' ORDER BY 1";
    for _ in 0..2 {
        // The step runs again, for fixtures that rebuild an older schema.
        migrate_range(&mut connection, 209, 210, false).unwrap();
        assert_eq!(holders(&connection, accounts), [1]);
        assert_eq!(holders(&connection, profiles), [1]);
    }
    // A group is named, with 1 to 50 characters.
    connection
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');",
        )
        .unwrap();
    let named = connection.execute(
        "INSERT INTO basket_groups (vendor_id, name) VALUES (1, 'Grupo')",
        [],
    );
    assert_eq!(named.unwrap(), 1);
    let empty_name = connection.execute(
        "INSERT INTO basket_groups (vendor_id, name) VALUES (1, '')",
        [],
    );
    assert!(empty_name.is_err());
}

/// Migration 225 gives the desk exception to whoever has circulation, and its register
/// keeps a retired name apart from the offered ones (desk-exceptions.md, items 2 and 5).
#[test]
fn migration_225_gives_the_desk_exception_to_circulation_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 224, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'balcao', ''), (2, 'catalogo', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'circulation'), (2, 'cataloguing');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Balcão'), (2, 'Catálogo');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'circulation'), (2, 'cataloguing');",
        )
        .unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions
                    WHERE permission = 'desk_exception' ORDER BY 1";
    let profiles = "SELECT profile_id FROM staff_profile_permissions
                    WHERE permission = 'desk_exception' ORDER BY 1";
    for _ in 0..2 {
        migrate_range(&mut connection, 224, 225, false).unwrap();
        assert_eq!(holders(&connection, accounts), [1]);
        assert_eq!(holders(&connection, profiles), [1]);
    }
    let insert = |name: &str, retired: i64| {
        connection.execute(
            "INSERT INTO desk_exception_reasons (name, retired) VALUES (?1, ?2)",
            rusqlite::params![name, retired],
        )
    };
    assert_eq!(insert("Prazo de curso", 1).unwrap(), 1);
    assert_eq!(insert("PRAZO DE CURSO", 0).unwrap(), 1);
    assert!(insert("prazo de curso", 0).is_err());
    assert!(insert("", 0).is_err());
}

#[test]
fn migration_226_adds_the_debt_rows_empty_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 225, false).unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, 225, 226, false).unwrap();
        let row: (Option<i64>, Option<i64>) = connection
            .query_row(
                "SELECT allow_fine_override, all_fines_need_override
                 FROM circulation_settings WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(row, (None, None));
    }
    // A boolean column takes 0 or 1 only.
    assert!(
        connection
            .execute(
                "UPDATE circulation_settings SET allow_fine_override = 2 WHERE id = 1",
                [],
            )
            .is_err()
    );
}

#[test]
fn the_migration_of_the_opac_languages_keeps_what_was_chosen_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (OPAC_LANGUAGES_VERSION - 1, OPAC_LANGUAGES_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept = |connection: &Connection| -> (Option<String>, String) {
        connection
            .query_row(
                "SELECT opac_languages, language_selector FROM appearance WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(kept(&connection), (None, "both".to_owned()));
    connection
        .execute(
            "UPDATE appearance SET opac_languages = 'pt-BR,en', language_selector = 'top'",
            [],
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(
        kept(&connection),
        (Some("pt-BR,en".to_owned()), "top".to_owned())
    );
}

#[test]
fn the_migration_of_the_written_forms_keeps_what_was_chosen_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (WRITTEN_FORMS_VERSION - 1, WRITTEN_FORMS_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept = |connection: &Connection| -> [String; 3] {
        connection
            .query_row(
                "SELECT date_form, time_form, amount_form FROM appearance WHERE id = 1",
                [],
                |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?]),
            )
            .unwrap()
    };
    assert_eq!(kept(&connection), ["language", "24", "language"]);
    connection
        .execute(
            "UPDATE appearance SET date_form = 'mdy', time_form = '12', amount_form = 'space_comma'",
            [],
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(kept(&connection), ["mdy", "12", "space_comma"]);
}

#[test]
fn the_migration_of_the_search_engines_keeps_what_was_chosen_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (DISCOVERY_VERSION - 1, DISCOVERY_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept = |connection: &Connection| -> (bool, Option<String>) {
        connection
            .query_row(
                "SELECT search_engines, description FROM appearance WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(kept(&connection), (true, None));
    connection
        .execute(
            "UPDATE appearance SET search_engines = 0, description = 'Do bairro.'",
            [],
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(kept(&connection), (false, Some("Do bairro.".to_owned())));
}

#[test]
fn the_migration_of_the_record_reports_keeps_them_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (RECORD_REPORTS_VERSION - 1, RECORD_REPORTS_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let choice = |connection: &Connection| -> String {
        connection
            .query_row(
                "SELECT record_reports FROM catalog_settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(choice(&connection), "nobody");
    connection
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             UPDATE catalog_settings SET record_reports = 'anyone';
             INSERT INTO record_reports (instance_id, note, reported_at) VALUES (1, 'Errado.', 1);",
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(choice(&connection), "anyone");
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM record_reports", [], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn the_migration_of_the_staff_reports_keeps_who_reported_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (STAFF_REPORTS_VERSION - 1, STAFF_REPORTS_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO record_reports (instance_id, note, reported_at) VALUES (1, 'Errado.', 1);",
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO record_reports (instance_id, note, reported_at, staff_id, told)
             VALUES (1, 'Outro.', 2, 7, 1);",
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept: (i64, i64, i64) = connection
        .query_row(
            "SELECT count(*), sum(told), max(staff_id) FROM record_reports",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(kept, (2, 1, 7));
}

#[test]
fn migration_190_gives_the_order_permissions_to_administration_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 189, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'vendors');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Compras');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'vendors');",
        )
        .unwrap();
    migrate_range(&mut connection, 189, 190, false).unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<(i64, String)> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id, permission FROM staff_permissions
                    WHERE permission IN ('orders', 'all_orders') ORDER BY 1, 2";
    let profiles = "SELECT profile_id, permission FROM staff_profile_permissions
                    WHERE permission IN ('orders', 'all_orders') ORDER BY 1, 2";
    let granted = [(1, "all_orders".to_owned()), (1, "orders".to_owned())];
    assert_eq!(holders(&connection, accounts), granted);
    assert_eq!(holders(&connection, profiles), granted);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 189, 190, false).unwrap();
    assert_eq!(holders(&connection, accounts), granted);
}

#[test]
fn migration_200_gives_receiving_to_administration_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 199, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'compras', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Compras');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');",
        )
        .unwrap();
    migrate_range(&mut connection, 199, 200, false).unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions WHERE permission = 'receive'";
    let profiles = "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'receive'";
    assert_eq!(holders(&connection, accounts), [1]);
    assert_eq!(holders(&connection, profiles), [1]);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 199, 200, false).unwrap();
    assert_eq!(holders(&connection, accounts), [1]);
}

#[test]
fn migration_192_lets_whoever_edits_subscriptions_keep_routing_lists() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 191, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'periodicos', ''), (2, 'recebimento', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'edit_subscriptions'),
                 (2, 'staff_interface'), (2, 'receive_issues');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Periódicos'), (2, 'Recebimento');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'edit_subscriptions'), (2, 'receive_issues');",
        )
        .unwrap();
    migrate_range(&mut connection, 191, 192, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'routing_lists'"),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'routing_lists'"
        ),
        [1]
    );
    // The step runs again, for fixtures that rebuild an older schema.
    connection
        .execute_batch(include_str!("routing_lists.sql"))
        .unwrap();
}

#[test]
fn migration_194_adds_the_routing_slip_place_and_keeps_pages_with_their_names_and_history() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 193, false).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             INSERT INTO contents (id, kind, title, body, audience, updated_at, slug, state,
                                   on_home, in_footer)
                 VALUES (4, 'page', 'Horário', 'x', 'opac', 0, 'horario', 'published', 1, 0);
             INSERT INTO contents (id, kind, title, body, audience, place, updated_at)
                 VALUES (5, 'block', 'Rodapé', 'x', 'opac', 'opac_footer', 0);
             INSERT INTO page_former_slugs (slug, page_id) VALUES ('horas', 4);
             INSERT INTO content_versions (id, page_id, title, format, body, saved_at)
                 VALUES (7, 4, 'Horas', 'markdown', 'antes', 0);",
        )
        .unwrap();
    // Before, the place does not exist.
    let slip = "INSERT INTO contents (kind, title, body, audience, place, updated_at)
                VALUES ('block', 'Prazo', 'x', 'staff', 'staff_routing_slip', 0)";
    assert!(connection.execute(slip, []).is_err());
    migrate_range(&mut connection, 193, 194, false).unwrap();
    connection.execute(slip, []).unwrap();
    let count = |sql: &str| -> i64 { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM contents"), 3);
    assert_eq!(
        count("SELECT page_id FROM page_former_slugs WHERE slug = 'horas'"),
        4
    );
    assert_eq!(
        count("SELECT page_id FROM content_versions WHERE id = 7"),
        4
    );
    // The slip belongs to the staff interface.
    assert!(
        connection
            .execute(
                "INSERT INTO contents (kind, title, body, audience, place, updated_at)
                 VALUES ('block', 'Prazo', 'x', 'opac', 'staff_routing_slip', 0)",
                [],
            )
            .is_err()
    );
}

/// Migration 196 (docs/specs/catalog/import-recipe.md, "Keeping preserved cells and
/// lineage", points 9 and 12): a source row goes with its Instance, the last row of an
/// ended activity takes the activity, an open one stays, and one cursor has one open
/// activity.
#[test]
fn migration_196_keeps_import_lineage_as_long_as_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let connection = open_writer(&dir.path().join("elzevir.db")).unwrap();
    let digest = "a".repeat(64);
    connection
        .execute_batch(&format!(
            "INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro'), (2, 'Iracema');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro'), (2, 2, 'Iracema');
             INSERT INTO import_activities (id, batch, selection, kind, origin, member_sha256,
                 recipe_sha256, engine, started_at, ended_at)
             VALUES (1, 'b1', 's1', 'source_set', 'planilha', '{digest}', '{digest}', '{{}}',
                     '2026-12-17T10:00:00Z', '2026-12-17T10:05:00Z'),
                    (2, 'b2', 's2', 'source_set', 'planilha', '{digest}', '{digest}', '{{}}',
                     '2026-12-17T11:00:00Z', NULL);
             INSERT INTO import_source_rows (origin, system, external_id, instance_id,
                 activity_id, row_sha256, preserved)
             VALUES ('planilha', 'tabular.key', '[[\"id\",\"1\"]]', 1, 1, '{digest}',
                     '[[\"estante\",\"A3\"]]'),
                    ('planilha', 'tabular.key', '[[\"id\",\"2\"]]', 2, 2, '{digest}', '[]');"
        ))
        .unwrap();
    let count = |table: &str| -> i64 {
        connection
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let duplicate_open = connection.execute(
        "INSERT INTO import_activities (batch, selection, kind, origin, member_sha256,
             recipe_sha256, engine, started_at)
         VALUES ('b2', 's2', 'source_set', 'planilha', ?1, ?1, '{}', '2026-12-17T11:01:00Z')",
        [&digest],
    );
    assert!(duplicate_open.is_err());
    let not_an_array = connection.execute(
        "UPDATE import_source_rows SET preserved = '{\"estante\":\"A3\"}' WHERE instance_id = 1",
        [],
    );
    assert!(not_an_array.is_err());
    connection
        .execute_batch("DELETE FROM instances WHERE id = 1; DELETE FROM instances WHERE id = 2;")
        .unwrap();
    assert_eq!(count("import_source_rows"), 0);
    let left: Vec<i64> = connection
        .prepare("SELECT id FROM import_activities")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(left, vec![2]);
}

#[test]
fn migration_199_gives_the_invoice_permissions_to_administration_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 198, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'compras', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Compras');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'orders');",
        )
        .unwrap();
    migrate_range(&mut connection, 198, 199, false).unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<(i64, String)> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id, permission FROM staff_permissions
                    WHERE permission LIKE '%invoices' ORDER BY 1, 2";
    let profiles = "SELECT profile_id, permission FROM staff_profile_permissions
                    WHERE permission LIKE '%invoices' ORDER BY 1, 2";
    let granted = [
        (1, "delete_invoices".to_owned()),
        (1, "invoices".to_owned()),
        (1, "reopen_invoices".to_owned()),
    ];
    assert_eq!(holders(&connection, accounts), granted);
    assert_eq!(holders(&connection, profiles), granted);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 198, 199, false).unwrap();
    assert_eq!(holders(&connection, accounts), granted);
}

#[test]
fn migration_201_keeps_adjustments_with_their_invoice_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 201, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria', 1, '');
             INSERT INTO invoices (id, vendor_id, number, number_key) VALUES (1, 1, 'A', 'a');
             INSERT INTO invoice_adjustments (invoice_id, amount, reason, encumber_while_open)
                 VALUES (1, -2500000, NULL, 0), (1, 0, 'Desconto', 1);
             INSERT INTO adjustment_reasons (name, name_key) VALUES ('Desconto', 'desconto');",
        )
        .unwrap();
    // Neither an amount nor a reason is not kept.
    assert!(
        connection
            .execute(
                "INSERT INTO invoice_adjustments (invoice_id, amount, encumber_while_open)
                 VALUES (1, 0, 0)",
                [],
            )
            .is_err()
    );
    // A reason's key is unique.
    assert!(
        connection
            .execute(
                "INSERT INTO adjustment_reasons (name, name_key) VALUES ('DESCONTO', 'desconto')",
                [],
            )
            .is_err()
    );
    connection
        .execute("DELETE FROM invoices WHERE id = 1", [])
        .unwrap();
    let left: i64 = connection
        .query_row("SELECT count(*) FROM invoice_adjustments", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0, "adjustments go with their invoice");
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 200, 201, false).unwrap();
}

#[test]
fn migration_202_gives_merging_invoices_to_administration_holders_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 201, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'chefia', ''), (2, 'notas', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'administration'), (2, 'invoices');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Chefia'), (2, 'Notas');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'invoices');",
        )
        .unwrap();
    migrate_range(&mut connection, 201, 202, false).unwrap();
    let holders = |connection: &Connection, sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let accounts = "SELECT staff_id FROM staff_permissions WHERE permission = 'merge_invoices'";
    let profiles =
        "SELECT profile_id FROM staff_profile_permissions WHERE permission = 'merge_invoices'";
    assert_eq!(holders(&connection, accounts), [1]);
    assert_eq!(holders(&connection, profiles), [1]);
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 201, 202, false).unwrap();
    assert_eq!(holders(&connection, accounts), [1]);
}

#[test]
fn migration_209_keeps_receipts_with_their_line_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 209, false).unwrap();
    let insert = |connection: &Connection, sql: &str| connection.execute(sql, []);
    connection
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .unwrap();
    // A receipt names a day and an invoice together, or neither.
    assert!(
        insert(
            &connection,
            "INSERT INTO order_line_receipts (line_id, received_on) VALUES (1, '2027-01-05')"
        )
        .is_err()
    );
    insert(
        &connection,
        "INSERT INTO order_line_receipts (line_id, invoice_price) VALUES (1, 5000000)",
    )
    .unwrap();
    insert(&connection, "DELETE FROM order_line_receipts").unwrap();
    // It names a line that exists.
    connection
        .execute_batch("PRAGMA foreign_keys = ON;")
        .unwrap();
    assert!(
        insert(
            &connection,
            "INSERT INTO order_line_receipts (line_id) VALUES (99)"
        )
        .is_err()
    );
    // The step runs again, for fixtures that rebuild an older schema.
    migrate_range(&mut connection, 208, 209, false).unwrap();
    let count: i64 = connection
        .query_row("SELECT count(*) FROM order_line_receipts", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn migration_215_gives_oclc_numbers_their_own_kind() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let connection = open_writer(&path).unwrap();
    // Kind 5 is a system control number; the prefixed values are OCLC numbers that the
    // MARC import read before they had a kind of their own.
    connection
        .execute_batch(
            "INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro'), (2, 'Iracema');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro'), (2, 2, 'Iracema');
             INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES
                 (1, 0, 5, '(OCoLC)123'),
                 (1, 1, 5, ' (OCoLC)ocm456'),
                 (1, 2, 1, '(OCoLC)not an OCLC number'),
                 (2, 0, 5, '(BR-PaBPM)789'),
                 (2, 1, 5, 'ocolc 10');",
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 214).unwrap();
    drop(connection);
    let connection = open_writer(&path).unwrap();
    let kinds: Vec<(i64, String)> = connection
        .prepare("SELECT kind, value FROM instance_identifiers ORDER BY instance_id, position")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kinds,
        [
            (8, "(OCoLC)123".to_owned()),
            (8, " (OCoLC)ocm456".to_owned()),
            (1, "(OCoLC)not an OCLC number".to_owned()),
            (5, "(BR-PaBPM)789".to_owned()),
            (5, "ocolc 10".to_owned()),
        ]
    );
    let versions: Vec<i64> = connection
        .prepare("SELECT row_version FROM instances ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(versions, [2, 1]);
}

#[test]
fn migration_249_gives_the_privacy_policy_to_system_holders_and_runs_again() {
    let before = PRIVACY_POLICY_VERSION - 1;
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'direcao', ''), (2, 'prazos', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'system'), (2, 'circulation_policy');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Prazos');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'system'), (2, 'circulation_policy');",
        )
        .unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, PRIVACY_POLICY_VERSION, false).unwrap();
        for sql in [
            "SELECT group_concat(staff_id) FROM staff_permissions
              WHERE permission = 'privacy_policy'",
            "SELECT group_concat(profile_id) FROM staff_profile_permissions
              WHERE permission = 'privacy_policy'",
        ] {
            let holders: String = connection.query_row(sql, [], |row| row.get(0)).unwrap();
            assert_eq!(holders, "1");
        }
        let saved: Option<String> = connection
            .query_row(
                "SELECT service_idle FROM circulation_settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(saved, None);
    }
    // The end of a service cannot be turned off, here either.
    let save = |name: &str| {
        connection.execute(
            "UPDATE circulation_settings SET service_idle = ?1 WHERE id = 1",
            [name],
        )
    };
    assert!(save("minutes_0").is_err());
    assert_eq!(save("minutes_60").unwrap(), 1);
}

/// The place of the closed OPAC (maintenance.md, item 3) rebuilds `contents`, and what hangs
/// from it has to come through: the former addresses, the earlier versions and the texts in
/// other languages.
#[test]
fn the_place_of_the_closed_opac_keeps_what_hangs_from_the_contents() {
    let before = OPAC_MAINTENANCE_VERSION - 1;
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO contents (id, kind, title, body, audience, updated_at, slug, state,
                                   on_home, in_footer)
                 VALUES (7, 'page', 'Horário', 'Aberta', 'opac', 0, 'horario', 'published', 0, 0);
             INSERT INTO page_former_slugs (slug, page_id) VALUES ('horas', 7);
             INSERT INTO content_versions (id, page_id, title, format, body, saved_at)
                 VALUES (3, 7, 'Horas', 'markdown', 'Fechada', 0);
             INSERT INTO content_translations (content_id, language, title, format, body,
                                               updated_at, row_version)
                 VALUES (7, 'en', 'Hours', 'markdown', 'Open', 0, 4);
             INSERT INTO contents (id, kind, title, body, audience, place, updated_at)
                 VALUES (8, 'block', 'Nada', 'x', 'opac', 'opac_no_results', 0);",
        )
        .unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, OPAC_MAINTENANCE_VERSION, false).unwrap();
        for (sql, kept) in [
            (
                "SELECT title || slug FROM contents WHERE id = 7",
                "Horáriohorario",
            ),
            (
                "SELECT title || place FROM contents WHERE id = 8",
                "Nadaopac_no_results",
            ),
            (
                "SELECT slug FROM page_former_slugs WHERE page_id = 7",
                "horas",
            ),
            (
                "SELECT title || id FROM content_versions WHERE page_id = 7",
                "Horas3",
            ),
            (
                "SELECT language || title || body || row_version FROM content_translations
                  WHERE content_id = 7",
                "enHoursOpen4",
            ),
        ] {
            let found: String = connection.query_row(sql, [], |row| row.get(0)).unwrap();
            assert_eq!(found, kept, "{sql}");
        }
    }
    connection
        .execute_batch(
            "INSERT INTO contents (kind, title, body, audience, place, updated_at)
                 VALUES ('block', 'Voltamos', 'Segunda', 'opac', 'opac_maintenance', 0);",
        )
        .unwrap();
}

/// Migration 353 (docs/specs/opac/searches-without-result.md, items 19 and 23): the new
/// place, and what goes with a content when its table is rebuilt.
#[test]
fn the_migration_of_the_empty_search_keeps_what_follows_a_content() {
    let mut connection = Connection::open_in_memory().unwrap();
    let before = MISSED_DAYS_VERSION - 1;
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             INSERT INTO contents (id, kind, title, body, audience, updated_at, slug, state,
                                   on_home, in_footer)
                 VALUES (4, 'page', 'Horário', 'x', 'opac', 0, 'horario', 'published', 1, 0);
             INSERT INTO page_former_slugs (slug, page_id) VALUES ('horas', 4);
             INSERT INTO content_versions (id, page_id, title, format, body, saved_at)
                 VALUES (7, 4, 'Horas', 'markdown', 'antes', 0);
             INSERT INTO content_translations (content_id, language, title, format, body,
                                               updated_at, row_version)
                 VALUES (4, 'en', 'Hours', 'markdown', 'open', 0, 3);",
        )
        .unwrap();
    let block = "INSERT INTO contents (kind, title, body, audience, place, updated_at)
                 VALUES ('block', 'Nada', 'x', 'opac', 'opac_no_results', 0)";
    assert!(connection.execute(block, []).is_err());
    for from in [before, before] {
        connection
            .pragma_update(None, "user_version", from)
            .unwrap();
        migrate_range(&mut connection, before, MISSED_DAYS_VERSION, false).unwrap();
    }
    connection.execute(block, []).unwrap();
    let count = |sql: &str| -> i64 { connection.query_row(sql, [], |row| row.get(0)).unwrap() };
    for kept in [
        "SELECT count(*) FROM page_former_slugs WHERE slug = 'horas' AND page_id = 4",
        "SELECT count(*) FROM content_versions WHERE id = 7 AND page_id = 4",
        "SELECT count(*) FROM content_translations
          WHERE content_id = 4 AND language = 'en' AND row_version = 3",
        "SELECT count(*) FROM catalog_settings WHERE missed_search_days IS NULL",
    ] {
        assert_eq!(count(kept), 1, "{kept}");
    }
    let days = |days: i64| {
        connection.execute(
            "UPDATE catalog_settings SET missed_search_days = ?1",
            [days],
        )
    };
    assert!(days(366).is_err() && days(-1).is_err() && days(0).is_ok());
}

#[test]
fn the_migration_of_the_full_text_keeps_what_was_chosen_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (FULL_TEXT_VERSION - 1, FULL_TEXT_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept = |connection: &Connection| -> [Option<String>; 5] {
        connection
            .query_row(
                "SELECT proxy_address, proxy_sites, resolver_address, resolver_label,
                        resolver_kinds
                 FROM appearance WHERE id = 1",
                [],
                |row| {
                    Ok([
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ])
                },
            )
            .unwrap()
    };
    assert_eq!(kept(&connection), [const { None }; 5]);
    connection
        .execute("UPDATE appearance SET resolver_kinds = 'serial'", [])
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(kept(&connection)[4].as_deref(), Some("serial"));
}

#[test]
fn the_migration_of_the_cash_registers_marks_what_is_named_cash_and_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (CASH_REGISTERS_VERSION - 1, CASH_REGISTERS_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "DELETE FROM patron_payment_methods;
             INSERT INTO patron_payment_methods (name) VALUES ('Dinheiro'), ('Card');",
        )
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let cash = |connection: &Connection| -> Vec<(String, bool)> {
        connection
            .prepare("SELECT name, is_cash FROM patron_payment_methods ORDER BY name")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let marked = [("Card".to_owned(), false), ("Dinheiro".to_owned(), true)];
    assert_eq!(cash(&connection), marked);
    // What the library unmarked stays so.
    connection
        .execute("UPDATE patron_payment_methods SET is_cash = 0", [])
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert!(cash(&connection).iter().all(|(_, is_cash)| !is_cash));
}

#[test]
fn migration_398_gives_the_cash_register_to_who_took_the_money_and_runs_again() {
    let before = CASH_CHOICES_VERSION - 1;
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'direcao', ''), (2, 'balcao', ''), (3, 'acervo', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'money_policy'), (2, 'receive_payments'), (3, 'cataloguing');
             DELETE FROM staff_profiles;
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'money_policy'), (2, 'receive_payments');",
        )
        .unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, CASH_CHOICES_VERSION, false).unwrap();
        for table in [
            "SELECT group_concat(staff_id) FROM staff_permissions",
            "SELECT group_concat(profile_id) FROM staff_profile_permissions",
        ] {
            for (permission, expected) in [
                ("cash_sessions", "2"),
                ("close_cash_of_others", "1"),
                ("cash_registers", "1"),
            ] {
                let sql = format!("{table} WHERE permission = '{permission}'");
                let holders: String = connection.query_row(&sql, [], |row| row.get(0)).unwrap();
                assert_eq!(holders, expected, "{permission}");
            }
        }
        // Nothing is chosen for the library.
        let chosen: i64 = connection
            .query_row(
                "SELECT count(*) FROM circulation_settings
                  WHERE difference_closed_alone IS NOT NULL OR require_cash_session IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(chosen, 0);
    }
}

#[test]
fn the_migration_of_the_courses_gives_them_to_the_back_office_and_runs_again() {
    let before = COURSES_VERSION - 1;
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'retaguarda', ''), (2, 'balcao', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'circulation_back_office'), (2, 'operate_desk');
             DELETE FROM staff_profiles;
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Retaguarda'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'circulation_back_office'), (2, 'operate_desk');
             INSERT INTO courses (id, name) VALUES (1, 'Curso');
             INSERT INTO course_offerings (id, course_id, first_day) VALUES (1, 1, '2026-03-01');",
        )
        .unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, COURSES_VERSION, false).unwrap();
        for table in [
            "SELECT group_concat(staff_id) FROM staff_permissions",
            "SELECT group_concat(profile_id) FROM staff_profile_permissions",
        ] {
            for permission in ["course_reserves", "course_items_add", "course_items_remove"] {
                let sql = format!("{table} WHERE permission = '{permission}'");
                let holders: String = connection.query_row(&sql, [], |row| row.get(0)).unwrap();
                assert_eq!(holders, "1", "{permission}");
            }
        }
        // A period from before is on, and says nothing else yet.
        let kept: (bool, String) = connection
            .query_row("SELECT is_on, term FROM course_offerings", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(kept, (true, String::new()));
    }
}

/// Runs the migration `version` twice over a library with one account and one profile of the
/// back office of circulation, and checks who holds each of `permissions` after each time.
fn the_back_office_alone_receives(version: i64, permissions: &[&str]) {
    let mut connection = Connection::open_in_memory().unwrap();
    let before = version - 1;
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'retaguarda', 'x'), (2, 'balcao', 'x');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'circulation_back_office'), (2, 'operate_desk');
             DELETE FROM staff_profiles;
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Retaguarda'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'circulation_back_office'), (2, 'operate_desk');",
        )
        .unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, version, false).unwrap();
        for table in [
            "SELECT group_concat(staff_id) FROM staff_permissions",
            "SELECT group_concat(profile_id) FROM staff_profile_permissions",
        ] {
            for permission in permissions {
                let sql = format!("{table} WHERE permission = '{permission}'");
                let holders: String = connection.query_row(&sql, [], |row| row.get(0)).unwrap();
                assert_eq!(holders, "1", "{permission}");
            }
        }
    }
}

#[test]
fn the_migration_of_the_partner_libraries_gives_them_to_the_back_office_and_runs_again() {
    the_back_office_alone_receives(PARTNERS_VERSION, &["interlibrary_partners"]);
}

#[test]
fn the_migration_of_the_requests_gives_them_to_the_back_office_and_runs_again() {
    let both = ["interlibrary_view", "interlibrary_requests"];
    the_back_office_alone_receives(REQUESTS_VERSION, &both);
}

#[test]
fn the_migration_of_the_other_catalogs_keeps_what_was_chosen_when_it_runs_again() {
    let mut connection = Connection::open_in_memory().unwrap();
    let (before, version) = (ELSEWHERE_VERSION - 1, ELSEWHERE_VERSION);
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    let kept = |connection: &Connection| -> String {
        connection
            .query_row("SELECT elsewhere FROM appearance WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let start = elzevir_domain::elsewhere::Place::START;
    assert_eq!(crate::elsewhere::read(&kept(&connection)), start);
    connection
        .execute("UPDATE appearance SET elsewhere = ''", [])
        .unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    assert_eq!(kept(&connection), "");
}

#[test]
fn migration_403_keeps_the_receipts_as_they_are_and_runs_again() {
    let before = RECEIPT_NUMBERS_VERSION - 1;
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    for _ in 0..2 {
        migrate_range(&mut connection, before, RECEIPT_NUMBERS_VERSION, false).unwrap();
        // No way of numbering is chosen, and no series starts.
        let chosen: i64 = connection
            .query_row(
                "SELECT (SELECT count(*) FROM receipt_series)
                      + (SELECT count(*) FROM circulation_settings
                          WHERE receipt_numbering IS NOT NULL OR numbered_credits IS NOT NULL
                             OR open_receipt_after_payment IS NOT NULL)
                      + (SELECT count(receipt_number) FROM account_lines)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(chosen, 0);
    }
}

/// Migrates to the one before `version`, then runs `version` twice, with `change` between.
fn run_twice(version: i64, change: &str) -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    let before = version - 1;
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, before, false).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .unwrap();
    connection.execute_batch(change).unwrap();
    migrate_range(&mut connection, before, version, false).unwrap();
    connection
}

#[test]
fn the_choices_of_the_showcases_and_of_the_next_shelf_stay_when_their_migrations_run_again() {
    let popular = run_twice(
        POPULAR_VERSION,
        "UPDATE catalog_settings SET popular_titles = 1;",
    );
    let kept: bool = popular
        .query_row("SELECT popular_titles FROM catalog_settings", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(kept);
    let shelf = run_twice(
        NEXT_SHELF_VERSION,
        "UPDATE catalog_settings SET next_shelf = 'shown,branch';",
    );
    let kept: String = shelf
        .query_row("SELECT next_shelf FROM catalog_settings", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, "shown,branch");
    let searches = run_twice(
        OWN_SEARCHES_VERSION,
        "UPDATE catalog_settings SET own_searches = 0;",
    );
    let kept: bool = searches
        .query_row("SELECT own_searches FROM catalog_settings", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(!kept);
}

#[test]
fn what_the_staff_and_the_public_reported_stays_when_the_migrations_run_again() {
    let staff = run_twice(
        STAFF_REPORTS_VERSION,
        "INSERT INTO record_reports (instance_id, note, staff_id, reported_at, told)
         VALUES (1, 'Errado.', 7, 1, 1);",
    );
    let kept: (i64, bool) = staff
        .query_row("SELECT staff_id, told FROM record_reports", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(kept, (7, true));
    let pages = run_twice(
        PAGE_PROBLEMS_VERSION,
        "UPDATE catalog_settings SET page_problems = 'patrons';
         INSERT INTO page_problems (note, reported_at) VALUES ('Errado.', 1);",
    );
    let kept: (String, i64) = pages
        .query_row(
            "SELECT page_problems, (SELECT count(*) FROM page_problems) FROM catalog_settings",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, ("patrons".to_owned(), 1));
}

#[test]
fn the_requests_for_any_edition_stay_when_their_migration_runs_again() {
    let requests = run_twice(
        HOLD_REQUESTS_VERSION,
        "INSERT INTO hold_requests (placed_on) VALUES ('2026-12-24');",
    );
    let kept: (i64, i64) = requests
        .query_row(
            "SELECT (SELECT count(*) FROM hold_requests),
                    (SELECT count(*) FROM holds WHERE request_id IS NULL)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (1, 0));
}

/// A merge can put a new migration in the middle of the list without a conflict, which would
/// give a number that libraries already ran to other SQL. Every entry from 229 on says its
/// number, so the numbers written must follow one another up to the last entry.
#[test]
fn the_migrations_stand_in_the_order_of_their_numbers() {
    const FIRST: usize = 229;
    let (_, list) = include_str!("schema.rs")
        .split_once("const MIGRATIONS: &[&str] = &[")
        .unwrap();
    let (list, _) = list.split_once("\n];").unwrap();
    let written: Vec<usize> = list
        .lines()
        .filter_map(|line| {
            line.strip_prefix("    // ")?
                .split_once(':')?
                .0
                .parse()
                .ok()
        })
        .skip_while(|number| *number < FIRST)
        .collect();
    let expected: Vec<usize> = (FIRST..=MIGRATIONS.len()).collect();
    assert_eq!(
        written, expected,
        "a migration is out of its place in MIGRATIONS, or has no `// N:` comment"
    );
}

#[test]
fn active_koha_hold_numbers_do_not_replace_earlier_keys() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 485, true).unwrap();
    connection
        .execute_batch("INSERT INTO koha_keys VALUES (1, 'ADU', 9), (6, '23', 4), (30, '10', 7);")
        .unwrap();
    migrate_range(&mut connection, 485, 486, false).unwrap();
    connection
        .execute("INSERT INTO koha_keys VALUES (31, '23', 8)", [])
        .unwrap();
    let mut statement = connection
        .prepare("SELECT kind, local_id FROM koha_keys ORDER BY kind")
        .unwrap();
    let keys = statement
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(keys, [(1, 9), (6, 4), (30, 7), (31, 8)]);
}
