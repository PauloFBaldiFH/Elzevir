// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit event evidence and all-or-nothing reading before native identity resolution.
use elzevir_app::import::{
    independent::source_digest,
    movements::{Plan, prepare},
};

const CSV: &str = include_str!("../../elzevir-store/tests/data/import-v4/movements.csv");
const RECIPE: &[u8] = include_bytes!("../../elzevir-store/tests/data/import-v4/movement-plan.json");

#[test]
fn approved_columns_preserve_keys_and_require_independent_consistent_event_evidence() {
    let valid = prepare(CSV.as_bytes(), Plan::parse(RECIPE).unwrap()).unwrap();
    let event = valid.rows().first().unwrap();
    assert_eq!((&*event.patron, &*event.item), ("001", "0007"));
    assert_eq!(event.renewals, 1);
    assert!(!format!("{event:?}").contains("0007"));
    for source in [
        CSV.replace("0007,lent", "0007,back"),
        CSV.replace("0008,back", "0008,lent"),
        CSV.replace("0007,lent", "0007,private-desk-note"),
        CSV.replace("2002-03-03T12:00Z[UTC]", "2002-01-03T12:00Z[UTC]"),
        CSV.replace("2002-02-17T12:00Z[UTC]", ""),
        CSV.replace("2001-01-30T12:00Z[UTC]", "2000-01-30T12:00Z[UTC]"),
        CSV.replace("l-3,001", "l-1,001"),
        CSV.replace(",0,,false", ",0,,unknown"),
        CSV.replace("2001-03-02T12:00Z[UTC]", "2001-03-02"),
    ] {
        let mut recipe: serde_json::Value = serde_json::from_slice(RECIPE).unwrap();
        recipe["source_sha256"] = source_digest(source.as_bytes()).into();
        let plan = Plan::parse(&serde_json::to_vec(&recipe).unwrap()).unwrap();
        let err = prepare(source.as_bytes(), plan).unwrap_err();
        assert!(err.starts_with("row "), "{err}");
        assert!(!err.contains("private-desk-note"));
    }
}

#[test]
fn a_changed_member_or_ambiguous_positional_recipe_refuses_the_selection() {
    let changed = CSV.replace("private-desk-note", "other");
    assert!(prepare(changed.as_bytes(), Plan::parse(RECIPE).unwrap()).is_err());
    let mut recipe: serde_json::Value = serde_json::from_slice(RECIPE).unwrap();
    recipe["columns"][2] = "patron".into();
    assert!(Plan::parse(&serde_json::to_vec(&recipe).unwrap()).is_err());
}

const COPY: &str = include_str!("../../elzevir-store/tests/data/import-v4/movements-copy.sql");
const VALUES: &str = include_str!("../../elzevir-store/tests/data/import-v4/movements-values.sql");

fn sql_recipe(reader: &str, source: &str) -> serde_json::Value {
    serde_json::json!({
        "version":1,"source_sha256":source_digest(source.as_bytes()),
        "loan_agency":"desk","patron_agency":"reader-register","item_system":"accession",
        "branch":1,"return_branch":1,"open_status":"lent","returned_status":"back",
        (reader):{"table":"loans_archive",
            "columns":["event","reader","copy","state","checkout","due","checkin","renewals","renewed","on_site","private_note"]},
        "columns":["loan","patron","item","status","issued","due","returned","renewals","renewed","on_site","omit"]
    })
}

#[test]
fn named_sql_selections_project_the_same_private_events_as_the_delimited_reader() {
    let csv = prepare(CSV.as_bytes(), Plan::parse(RECIPE).unwrap()).unwrap();
    for (reader, source) in [("copy", COPY), ("mariadb", VALUES)] {
        let recipe = sql_recipe(reader, source);
        let plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
        let events = prepare(source.as_bytes(), plan.clone()).unwrap();
        assert_eq!(events.rows().len(), csv.rows().len());
        for (actual, expected) in events.rows().iter().zip(csv.rows()) {
            let mut expected = expected.clone();
            expected.number -= 1;
            assert_eq!(actual, &expected);
        }
        let changed = source.replace("PrivateOperator", "SomeoneElse");
        assert!(prepare(changed.as_bytes(), plan).is_err());
    }
}

#[test]
fn the_original_delimited_receipt_is_still_valid() {
    // SHA-256 of the compact JSON tuple ["movements-v1", original version 1 plan].
    let plan = Plan::parse(RECIPE).unwrap();
    let receipt = elzevir_app::import::independent::fingerprint(&("movements-v1", plan)).unwrap();
    assert_eq!(
        receipt,
        "f38834e41f78e0a3274db30b06ccfac091b3f28485393ea2c5f84efec1e7c0b1"
    );
}

#[test]
fn sql_movements_require_a_single_reader_and_complete_distinct_bindings() {
    for (reader, other) in [("copy", "mariadb"), ("mariadb", "copy")] {
        let recipe = sql_recipe(reader, "");
        let mut mixed = recipe.clone();
        mixed[other] = recipe[reader].clone();
        assert!(Plan::parse(mixed.to_string().as_bytes()).is_err());
        for (key, value) in [("encoding", "utf8"), ("delimiter", "comma")] {
            let mut ambiguous = recipe.clone();
            ambiguous[key] = value.into();
            assert!(Plan::parse(ambiguous.to_string().as_bytes()).is_err());
        }
        for name in ["event", ""] {
            let mut repeated = recipe.clone();
            repeated[reader]["columns"][1] = name.into();
            assert!(Plan::parse(repeated.to_string().as_bytes()).is_err());
        }
    }
}

#[test]
fn invalid_sql_evidence_refuses_the_whole_selection_without_disclosing_values() {
    let refuse = |reader: &str, sql: &str| {
        let recipe = sql_recipe(reader, sql);
        let plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
        let error = prepare(sql.as_bytes(), plan).unwrap_err();
        for value in ["PrivateOperator", "private-desk-note", "0007", "l-3"] {
            assert!(!error.contains(value));
        }
    };
    for (reader, source) in [("copy", COPY), ("mariadb", VALUES)] {
        for changed in [
            source.replace("l-3", "l-1"),
            source.replace("2001-03-30T12:00Z[UTC]", "2001-03-30 12:00"),
            source.replace("2002-02-17T12:00Z[UTC]", ""),
            source.replace("loans_archive", "elsewhere"),
            source.replace("private_note", "unapproved"),
            source.replace("lent", "unknown"),
        ] {
            refuse(reader, &changed);
        }
    }
    refuse("copy", &COPY.replace("001", r"0\t1"));
    refuse(
        "copy",
        &format!("{COPY}COPY other (x) FROM stdin;\nPrivateOperator\n"),
    );
    refuse("copy", &COPY.replace("reader, copy", "copy, reader"));
    refuse(
        "mariadb",
        &format!("{VALUES}INSERT INTO other (x) VALUES ("),
    );
    refuse("mariadb", &VALUES.replace("'l-3'", "NULL"));
    refuse("mariadb", &VALUES.replace("'l-3'", "X'FF'"));
    refuse("mariadb", &VALUES.replace("'l-3'", "NOW()"));
    refuse(
        "mariadb",
        "CREATE TABLE loans_archive(event text,reader text,copy text,state text,checkout text,due text,checkin text,renewals int,renewed text,on_site text,private_note text);",
    );
}

#[test]
fn movement_limits_apply_across_selected_blocks() {
    use elzevir_app::import::movements::MAX_ROWS;
    let read = |reader: &str, sql: &str| {
        let plan = Plan::parse(sql_recipe(reader, sql).to_string().as_bytes()).unwrap();
        prepare(sql.as_bytes(), plan)
    };
    for (reader, block) in [
        ("copy", COPY.split_inclusive("\\.\n").nth(1).unwrap()),
        ("mariadb", VALUES.split_inclusive(';').nth(1).unwrap()),
    ] {
        let mut sql = String::new();
        for i in 0..MAX_ROWS {
            sql.push_str(&block.replace("l-1", &i.to_string()));
        }
        assert_eq!(read(reader, &sql).unwrap().rows().len(), MAX_ROWS);
        sql.push_str(block);
        assert!(read(reader, &sql).unwrap_err().contains("row limit"));
    }
}

#[test]
fn copy_budget_counts_even_omitted_fields_of_selected_rows() {
    let read = |sql: &str| {
        let plan = Plan::parse(sql_recipe("copy", sql).to_string().as_bytes()).unwrap();
        prepare(sql.as_bytes(), plan)
    };
    let block = COPY.split_inclusive("\\.\n").nth(1).unwrap();
    let row = block.lines().nth(1).unwrap();
    let note = "a".repeat(1024 * 1024 - row.len() + "private-desk-note".len());
    let block = block.replace("private-desk-note", &note);
    let mut sql = String::new();
    for i in 0..8 {
        sql.push_str(&block.replace("l-1", &format!("l-{i}")));
    }
    assert_eq!(read(&sql).unwrap().rows().len(), 8);
    let excess = sql.replacen("l-0", "l-00", 1);
    assert!(read(&excess).unwrap_err().contains("COPY input limit"));
}

#[test]
fn deferral_requires_explicit_approval_and_changes_no_reader_evidence() {
    for (source, mut recipe) in [
        (CSV, serde_json::from_slice(RECIPE).unwrap()),
        (COPY, sql_recipe("copy", COPY)),
        (VALUES, sql_recipe("mariadb", VALUES)),
    ] {
        let parse =
            |recipe: &serde_json::Value| Plan::parse(recipe.to_string().as_bytes()).unwrap();
        let strict = parse(&recipe);
        recipe["defer_missing_references"] = false.into();
        assert_eq!(strict, parse(&recipe));
        recipe["defer_missing_references"] = true.into();
        let deferred = parse(&recipe);
        let digest =
            |p: &Plan| elzevir_app::import::independent::fingerprint(&("movements-v1", p)).unwrap();
        assert_ne!(digest(&strict), digest(&deferred));
        assert_eq!(
            prepare(source.as_bytes(), strict).unwrap().rows(),
            prepare(source.as_bytes(), deferred).unwrap().rows()
        );
    }
}
