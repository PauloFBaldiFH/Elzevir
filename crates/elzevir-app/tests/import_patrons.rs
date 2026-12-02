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

#[test]
fn explicit_registration_marc_fields_preserve_leading_zeroes_and_refuse_unmapped_or_repeated_values()
 {
    let mut plan: serde_json::Value = serde_json::from_str(PLAN).unwrap();
    let obj = plan.as_object_mut().unwrap();
    obj.remove("delimiter");
    obj.remove("encoding");
    obj.insert(
        "marc".into(),
        serde_json::json!({"transport":"xml","selectors":["001","999$a","999$b","999$c","999$p"]}),
    );
    let plan = Plan::parse(&serde_json::to_vec(&plan).unwrap()).unwrap();
    let xml = r#"<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">0001</controlfield><datafield tag="999" ind1=" " ind2=" "><subfield code="a">002</subfield><subfield code="b">Synthetic</subfield><subfield code="p">private</subfield></datafield></record>"#;
    let rows = prepare(xml.as_bytes(), &plan).unwrap();
    assert_eq!(rows[0].id, "0001");
    assert_eq!(rows[0].fields.cardnumber, "002");
    for code in ["a", "z"] {
        let input = xml.replace("code=\"p\"", &format!("code=\"{code}\""));
        let err = prepare(input.as_bytes(), &plan).unwrap_err();
        assert!(!err.contains("private"));
    }
}

#[test]
fn registration_in_a_mixed_copy_source_uses_only_the_approved_table_and_layout() {
    let mut recipe: serde_json::Value = serde_json::from_str(PLAN).unwrap();
    let fields = recipe.as_object_mut().unwrap();
    fields.remove("encoding");
    fields.remove("delimiter");
    fields.insert("copy".into(),serde_json::json!({"table":"registrations","columns":["id","card","name","mail","password"]}));
    let plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
    let sql = "COPY staff (id,name) FROM stdin;\n01\tPrivateOperator\n\\.\nCOPY registrations (id,card,name,mail,password) FROM stdin;\n01\t00071\tSynthetic\t\\N\tPrivateSecret\n\\.\n";
    let rows = prepare(sql.as_bytes(), &plan).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].fields.cardnumber, "00071");
    assert!(rows[0].fields.email.is_none());
    for bad in [
        sql.replace("card,name", "name,card"),
        sql.replace("Synthetic", ""),
        format!("{sql}COPY x (id) FROM stdin;\n"),
    ] {
        assert!(prepare(bad.as_bytes(), &plan).is_err());
    }
}
