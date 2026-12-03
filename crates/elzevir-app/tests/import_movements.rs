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
