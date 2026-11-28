// SPDX-License-Identifier: GPL-3.0-or-later
//! Private patron projection uses explicit positional bindings and native validation.
use elzevir_app::import::patron::{Plan, prepare};

const PLAN: &str = r#"{"version":1,"source_sha256":"1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef","agency":"legacy","delimiter":"tab","encoding":"utf8","branch":1,"category":2,"enrolled":"2026-01-02","columns":["external_id","cardnumber","surname","email","omit"]}"#;

#[test]
fn registration_uses_native_fields_and_keeps_credentials_out_of_the_candidate() {
    let plan = Plan::parse(PLAN.as_bytes()).unwrap();
    let input =
        b"x\ty\tz\tmail\tpassword\n0001\t002\tSynthetic\ta@example.invalid\tprivate-secret\n";
    let rows = prepare(input.as_slice(), &plan).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "0001");
    assert_eq!(rows[0].fields.cardnumber, "002");
    assert_eq!(rows[0].fields.branch.0, 1);
    assert_eq!(rows[0].fields.category.0, 2);
    assert!(
        !serde_json::to_string(&rows[0].fields)
            .unwrap()
            .contains("private-secret")
    );
}

#[test]
fn duplicate_or_unmapped_claims_refuse_every_row_without_echoing_values() {
    let plan = Plan::parse(PLAN.as_bytes()).unwrap();
    let row = "0001\t002\tPrivate\ta@example.invalid\tignored\n";
    for source in [
        format!("x\ty\tz\te\tp\n{row}{row}"),
        format!("x\ty\tz\te\tp\n{row}other\t002\tPrivate\ta@example.invalid\tignored\n"),
        format!("x\ty\tz\te\tp\n{row}other\t003\tPrivate\tmalformed-private\tignored\n"),
        format!("x\ty\tz\te\tp\n{row}other\t003\tPrivate\n"),
    ] {
        let error = prepare(source.as_bytes(), &plan).err().unwrap();
        assert!(error.contains("row 3"));
        assert!(!error.contains("Private") && !error.contains("002"));
    }
    for dest in ["password", "permissions", "cardnumber"] {
        assert!(Plan::parse(PLAN.replace("\"omit\"", &format!("\"{dest}\"")).as_bytes()).is_err());
    }
}
