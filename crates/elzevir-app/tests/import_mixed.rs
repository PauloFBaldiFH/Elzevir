// SPDX-License-Identifier: GPL-3.0-or-later
//! Source-local class selection and dependency accounting.
use elzevir_app::import::mixed::{Class, Plan, review};

const SOURCE: &[u8] = include_bytes!("../../elzevir-store/tests/data/import-v4/mixed.sql");
const PLAN: &str = include_str!("../../elzevir-store/tests/data/import-v4/mixed-plan.json");

#[test]
fn all_seven_selections_keep_typed_keys_and_count_unresolved_edges() {
    let plan: Plan = serde_json::from_str(PLAN).unwrap();
    for mask in 1..8 {
        let mut classes = Vec::new();
        for (bit, class) in [
            (1, Class::Catalog),
            (2, Class::Patrons),
            (4, Class::Authorities),
        ] {
            if mask & bit != 0 {
                classes.push(class);
            }
        }
        let result = review(SOURCE, &plan, &classes, true).unwrap();
        assert_eq!(result.descriptions.ready, if mask & 1 != 0 { 2 } else { 0 });
        assert_eq!(result.items.ready, if mask & 1 != 0 { 3 } else { 0 });
        assert_eq!(result.patrons.ready, if mask & 2 != 0 { 2 } else { 0 });
        assert_eq!(result.authorities.ready, if mask & 4 != 0 { 2 } else { 0 });
        assert_eq!(result.contributions.ready, usize::from(mask & 5 == 5));
        assert_eq!(
            result.contributions.pending,
            if mask & 1 == 0 {
                0
            } else if mask & 4 == 0 {
                2
            } else {
                1
            }
        );
        assert_eq!(result.open, usize::from(mask & 3 == 3));
        assert_eq!(result.returned, usize::from(mask & 3 == 3));
        assert_eq!(result.movements.ready, if mask & 3 == 3 { 2 } else { 0 });
        assert_eq!(result.movements.pending, if mask & 3 == 3 { 1 } else { 3 });
    }
}

#[test]
fn duplicate_parent_blocks_its_children_and_their_dependent_movements() {
    let plan = serde_json::from_str(PLAN).unwrap();
    let source = String::from_utf8(SOURCE.to_vec())
        .unwrap()
        .replace("01\tVolume sintético", "01\tVolume sintético\n01\tRepeated");
    let report = review(
        source.as_bytes(),
        &plan,
        &[Class::Catalog, Class::Authorities, Class::Patrons],
        true,
    )
    .unwrap();
    assert_eq!(report.descriptions.pending, 2);
    assert_eq!(report.items.pending, 2);
    assert_eq!(report.contributions.pending, 2);
    assert_eq!(report.movements.pending, 3);
    assert_eq!(report.outside_selection, 2);
}

#[test]
fn invalid_layout_truncation_and_unsupported_key_encoding_refuse_the_report() {
    let plan = serde_json::from_str(PLAN).unwrap();
    let source = std::str::from_utf8(SOURCE).unwrap();
    for invalid in [
        source.replace("COPY descriptions (id,", "COPY descriptions (other,"),
        format!("{source}COPY incomplete (x) FROM stdin;\nprivate-value\n"),
        source.replace("01\tVolume", "private\\040value\tVolume"),
    ] {
        let error = review(invalid.as_bytes(), &plan, &[Class::Catalog], false).unwrap_err();
        assert!(!error.contains("private"));
    }
    assert!(review(SOURCE, &plan, &[], false).is_err());
    assert!(review(SOURCE, &plan, &[Class::Catalog, Class::Catalog], false).is_err());
}

#[test]
fn same_table_name_in_two_members_is_scoped_before_resolving_item_parents() {
    let other = "b".repeat(64);
    let mut plan: serde_json::Value = serde_json::from_str(PLAN).unwrap();
    plan["items"]["table"] = "descriptions".into();
    plan["members"] = serde_json::json!({"items": other});
    let plan = serde_json::from_value(plan).unwrap();
    let second =
        b"COPY descriptions (id,description,accession) FROM stdin;\n1\t02\t001\n2\t77\t002\n\\.\n";
    let run = |complete| {
        elzevir_app::import::mixed::review_set(
            "primary",
            &plan,
            &[Class::Catalog],
            false,
            |member| match member {
                "primary" => Ok(SOURCE),
                m if m == other && complete => Ok(second.as_slice()),
                _ => Err("missing member".into()),
            },
        )
    };
    let report = run(true).unwrap();
    assert_eq!(report.items.ready, 1);
    assert_eq!(report.items.pending, 1);
    assert!(run(false).is_err());
}

#[test]
fn conflicting_open_loans_block_each_other_even_if_one_patron_is_absent() {
    let source = std::str::from_utf8(SOURCE)
        .unwrap()
        .replace("M3\t99\t03", "M3\t99\t02");
    let plan = serde_json::from_str(PLAN).unwrap();
    let report = review(
        source.as_bytes(),
        &plan,
        &[Class::Patrons, Class::Catalog],
        true,
    )
    .unwrap();
    assert_eq!(report.movements.ready, 1);
    assert_eq!(report.movements.pending, 2);
    assert_eq!(report.open, 0);
    assert_eq!(report.returned, 1);
}

#[test]
fn mariadb_catalog_reconciles_named_keys_in_source_order_independent_layouts() {
    let plan: Plan = serde_json::from_str(r#"{"version":1,"reader":"mariadb_values","descriptions":{"table":"records","id":"legacy"},"items":{"table":"copies","id":"code","description":"owner"}}"#).unwrap();
    let source = "CREATE TABLE copies (code text,owner text); INSERT INTO copies (owner,code) VALUES ('01','a'),('1','b'),('missing','c'),(NULL,'d'); INSERT INTO copies VALUES ('a','01'); INSERT INTO records (legacy) VALUES ('01'),('1'),('1'); INSERT INTO private (x) VALUES ('unselected');";
    let run = |sql: &str| review(sql.as_bytes(), &plan, &[Class::Catalog], false);
    let result = run(source).unwrap();
    assert_eq!(
        (result.descriptions.ready, result.descriptions.pending),
        (1, 2)
    );
    assert_eq!((result.items.ready, result.items.pending), (0, 5));
    let result = run(&source.replace("('a','01')", "('e','01')")).unwrap();
    assert_eq!((result.items.ready, result.items.pending), (2, 3));
    assert_eq!(result.outside_selection, 1);
    for tail in [
        " INSERT INTO hidden VALUES (",
        " INSERT INTO copies (code) VALUES ('x');",
        " INSERT INTO db.copies (code,owner) VALUES ('x','01');",
    ] {
        assert!(run(&format!("{source}{tail}")).is_err());
    }
}

#[test]
fn mariadb_movement_dates_distinguish_sql_null_from_text_and_require_both_dependencies() {
    let plan: Plan = serde_json::from_str(r#"{"version":1,"reader":"mariadb_values",
        "descriptions":{"table":"titles","id":"n"},"items":{"table":"units","id":"n","description":"t"},
        "patrons":{"table":"people","id":"n"},"movements":{"table":"events","id":"n","patron":"p","item":"u","returned":"r"}}"#).unwrap();
    let sql = br"INSERT INTO events (r,n,p,u) VALUES (NULL,1,8,3),('2026-02-01 13:15:20',2,8,4),('\\N',3,8,4),('',4,8,3),('2026-02-30',5,8,3);
        INSERT INTO titles (n) VALUES (1); INSERT INTO units (n,t) VALUES (3,1),(4,1);
        INSERT INTO people (n) VALUES (8);";
    let report = review(
        sql.as_slice(),
        &plan,
        &[Class::Catalog, Class::Patrons],
        true,
    )
    .unwrap();
    assert_eq!(
        (report.open, report.returned, report.movements.pending),
        (1, 1, 3)
    );
    let catalog = review(sql.as_slice(), &plan, &[Class::Catalog], false).unwrap();
    assert_eq!((catalog.items.ready, catalog.outside_selection), (2, 6));
}

#[test]
fn mariadb_empty_tables_require_the_selected_layout_and_invalid_keys_refuse_the_whole_review() {
    let plan: Plan = serde_json::from_str(
        r#"{"version":1,"reader":"mariadb_values","descriptions":{"table":"r","id":"id"}}"#,
    )
    .unwrap();
    let run = |sql: &str| review(sql.as_bytes(), &plan, &[Class::Catalog], false);
    assert_eq!(
        run("CREATE TABLE r (id text);").unwrap().descriptions.ready,
        0
    );
    for source in [
        "CREATE TABLE r (wrong text);",
        "CREATE TABLE other (id text);",
        "INSERT INTO r (id) VALUES (NOW());",
        "INSERT INTO r (id) VALUES (0xff);",
    ] {
        assert!(run(source).is_err());
    }
    assert!(
        run(&format!(
            "INSERT INTO r (id) VALUES ('{}');",
            "x".repeat(257)
        ))
        .is_err()
    );
}
