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
    let sql = "COPY staff (id,name) FROM stdin;\n01\tPrivateOperator\n\\.\nCOPY registrations (id,card,name,mail,password) FROM stdin;\n01\t00071\tSynthetic\t\\N\tPrivateSecret\n\\.\n";
    recipe["source_sha256"] =
        elzevir_app::import::independent::source_digest(sql.as_bytes()).into();
    let plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
    let rows = prepare(sql.as_bytes(), &plan).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].fields.cardnumber, "00071");
    assert!(rows[0].fields.email.is_none());
    for bad in [
        sql.replace("card,name", "name,card"),
        sql.replace("Synthetic", ""),
        format!("{sql}COPY x (id) FROM stdin;\n"),
    ] {
        recipe["source_sha256"] =
            elzevir_app::import::independent::source_digest(bad.as_bytes()).into();
        let invalid_plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
        assert!(prepare(bad.as_bytes(), &invalid_plan).is_err());
    }
}

fn values_recipe(sql: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "version":1,"source_sha256":elzevir_app::import::independent::source_digest(sql),
        "agency":"legacy","branch":1,"category":2,"enrolled":"2026-01-02",
        "mariadb":{"table":"people","columns":["key_id","card","family","mail","private_data"]},
        "columns":["external_id","cardnumber","surname","email","omit"]
    })
}

#[test]
fn mariadb_uses_named_columns_and_never_decodes_omitted_credentials() {
    let sql =
        br"CREATE TABLE people (card text, family text, mail text, key_id text, private_data blob);
        INSERT INTO people VALUES ('009','O''Brien',NULL,'001',X'FF');
        INSERT INTO people (key_id,private_data,family,mail,card)
            VALUES ('002','PrivateSecret','Synthetic','s@example.invalid','010');
        INSERT INTO other (x) VALUES ('ignored');";
    let plan = Plan::parse(values_recipe(sql).to_string().as_bytes()).unwrap();
    assert!(plan.is_mixed_source());
    let rows = prepare(sql.as_slice(), &plan).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "001");
    assert_eq!(rows[0].fields.cardnumber, "009");
    assert_eq!(rows[0].fields.surname, "O'Brien");
    assert_eq!(rows[0].fields.email, None);
    assert_eq!(rows[1].number, 2);
    assert_eq!(rows[1].fields.email.as_deref(), Some("s@example.invalid"));
    assert!(
        !serde_json::to_string(&rows[1].fields)
            .unwrap()
            .contains("PrivateSecret")
    );
    assert!(prepare([sql.as_slice(), b" "].concat().as_slice(), &plan).is_err());
}

#[test]
fn mariadb_requires_one_reader_and_an_explicit_decision_per_distinct_column() {
    use serde_json::json;
    for (path, value) in [
        ("/mariadb/table", json!("a.b.people")),
        ("/mariadb/columns/4", json!("KEY_ID")),
        ("/mariadb/columns/2", json!("*")),
        (
            "/mariadb/columns",
            json!(["key_id", "card", "family", "mail"]),
        ),
        ("/columns/4", json!("password")),
    ] {
        let mut recipe = values_recipe(b"");
        *recipe.pointer_mut(path).unwrap() = value;
        assert!(Plan::parse(recipe.to_string().as_bytes()).is_err());
    }
    for (reader, settings) in [
        ("copy", values_recipe(b"")["mariadb"].clone()),
        ("delimiter", json!("comma")),
        ("encoding", json!("utf8")),
    ] {
        let mut recipe = values_recipe(b"");
        recipe[reader] = settings;
        assert!(Plan::parse(recipe.to_string().as_bytes()).is_err());
    }
}

#[test]
fn mariadb_refuses_layout_drift_ambiguous_tables_and_late_errors_privately() {
    let header = "INSERT INTO people (key_id,card,family,mail,private_data) VALUES";
    let first = format!("{header} ('001','009','PrivateSurname',NULL,'PrivateSecret');");
    let ddl =
        "CREATE TABLE people (key_id text,card text,family text,mail text,private_data blob);";
    let read = |sql: &str| {
        let plan = Plan::parse(values_recipe(sql.as_bytes()).to_string().as_bytes()).unwrap();
        prepare(sql.as_bytes(), &plan)
    };
    assert!(read(ddl).unwrap().is_empty());
    for bad in [
        ddl.replace("private_data", "other"),
        ddl.replace("blob", "blob, extra text"),
        first.replace("people", "operators"),
        "INSERT INTO people VALUES ('001','009','X',NULL,NULL);".into(),
        format!(
            "{first} INSERT INTO people (key_id,card,family,mail) VALUES ('002','010','X',NULL);"
        ),
        format!(
            "{first} INSERT INTO people (key_id,card,family,mail,extra) VALUES ('002','010','X',NULL,NULL);"
        ),
        format!("{first} INSERT INTO other.people (id) VALUES (1);"),
        format!("{first} INSERT INTO other (id) VALUES ("),
        format!("{first} {header} ('001','010','X',NULL,NULL);"),
        format!("{first} {header} ('002','009','X',NULL,NULL);"),
        format!("{first} {header} (NULL,'010','X',NULL,NULL);"),
        format!("{first} {header} ('002','010','',NULL,NULL);"),
        format!("{first} {header} ('002','010','X','PrivateInvalid',NULL);"),
        format!("{first} {header} ('002','010',X'FF',NULL,NULL);"),
        format!("{first} {header} ('002','010',NOW(),NULL,NULL);"),
    ] {
        let error = read(&bad).expect_err("invalid dump accepted");
        assert!(!error.contains("Private") && !error.contains("009"));
    }
}

#[test]
fn mariadb_counts_kept_bytes_and_rows_across_statements() {
    use elzevir_app::import::patron::{MAX_BYTES, MAX_ROWS};
    use std::fmt::Write;

    let read = |sql: &str| {
        let mut recipe = values_recipe(sql.as_bytes());
        recipe["columns"][3] = serde_json::json!("staff_note");
        let plan = Plan::parse(recipe.to_string().as_bytes()).unwrap();
        prepare(sql.as_bytes(), &plan)
    };
    // Four bytes per identifier, one for surname, and a note under 1000 characters.
    let len = MAX_BYTES / MAX_ROWS - 9;
    let note = "€".repeat(len / 3) + &"a".repeat(len % 3);
    let header = "INSERT INTO people (key_id,card,family,mail,private_data) VALUES";
    let mut sql = String::new();
    for i in 0..MAX_ROWS {
        write!(sql, "{header} ('{i:04}','{i:04}','X','{note}','ignored');").unwrap();
    }
    assert_eq!(read(&sql).unwrap().len(), MAX_ROWS);
    let extra_byte = sql.replacen("'X'", "'XX'", 1);
    assert!(
        read(&extra_byte)
            .unwrap_err()
            .contains("decoded selection bytes")
    );
    let shorter = sql.replacen(&note, "x", 1);
    let extra_row = format!("{shorter}{header} ('a','b','X',NULL,NULL);");
    assert!(read(&extra_row).unwrap_err().contains("record limit"));
}
