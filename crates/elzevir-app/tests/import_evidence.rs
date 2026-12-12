// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic development cases for inspection without a system profile.
use elzevir_app::import::inspection::{self, Reader};
use serde_json::{Value, json};
use std::{fmt::Write, io::BufReader};

fn inspect(reader: &str, data: &str) -> Result<Value, String> {
    let source = BufReader::with_capacity(1, data.as_bytes());
    let report = inspection::read(source, Reader::parse(reader)?)?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[test]
fn opaque_fields_use_all_rows_without_exposing_the_header_or_values() {
    let data = "secret,secret,\n9780306406157,0007,\"first\nline\"\n978-0-321-49694-2,0008,private\n9780140328721,0007,\n";
    let report = inspect("columns-csv", data).unwrap();
    assert_eq!(report["rows"], 3);
    assert_eq!(report["version"], 1);
    let columns = &report["columns"];
    assert_eq!(columns[0]["candidates"], json!(["Instance.catalog.isbn"]));
    assert_eq!(columns[0]["assessment"], "likely");
    assert_eq!(columns[1]["distinct"], 2);
    assert_eq!(columns[1]["leading_zeroes"], 3);
    assert_eq!(columns[1]["assessment"], "unmapped");
    assert_eq!(columns[2]["filled"], 2);
    for private in ["secret", "private", "9780306406157", "0007", "first"] {
        assert!(!report.to_string().contains(private));
    }
}

#[test]
fn alternatives_and_repeated_destinations_never_resolve_by_position() {
    let report = inspect(
        "columns-semicolon",
        "Code-barres;ISBN;TÍTULO;Titre;Edición\n9780306406157;9780306406157;one;two;three\n",
    )
    .unwrap();
    let columns = &report["columns"];
    assert_eq!(
        columns[0]["candidates"],
        json!(["Item.catalog.barcode", "Instance.catalog.isbn"])
    );
    for i in 0..4 {
        assert_eq!(columns[i]["competing"], true);
        assert_eq!(columns[i]["assessment"], "ambiguous");
    }
    assert_eq!(columns[4]["header_target"], "Instance.editionStatement");
    let swapped = inspect("columns-csv", "ISBN,barcode\n9780306406157,9780306406157\n").unwrap();
    assert_eq!(swapped["columns"][0]["assessment"], "ambiguous");
}

#[test]
fn contradictory_sparse_and_repeated_values_hold_back_a_suggestion() {
    for (name, values, assessment) in [
        ("isbn", "9780306406157", "likely"),
        ("isbn", "9780306406158", "incompatible"),
        ("isbn", "private9780306406157", "incompatible"),
        ("isbn", "9780306406157\nx\nwrong", "ambiguous"),
        (
            "x",
            "0-306-40615-2\n9780306406157\n9780140328721",
            "ambiguous",
        ),
        ("x", "0-306-40615-2\n0321496949\n0140328726", "ambiguous"),
        ("isbn", "9780306406157\n \n ", "ambiguous"),
        ("isbn", "", "ambiguous"),
        ("ignore", "private", "unmapped"),
    ] {
        let report = inspect("columns-tsv", &format!("{name}\n{values}\n")).unwrap();
        assert_eq!(report["columns"][0]["assessment"], assessment, "{report}");
    }
}

#[test]
fn saturation_preserves_late_contradictions_and_rejects_broken_input() {
    let mut data = "x,isbn\n".to_owned();
    for n in 0..256 {
        writeln!(data, "{n},9780306406157").unwrap();
    }
    let before = inspect("columns-csv", &data).unwrap();
    assert_eq!(before["columns"][0]["distinct"], 256);
    data.push_str("256,invalid\n");
    let after = inspect("columns-csv", &data).unwrap();
    assert_eq!(after["columns"][0]["distinct"], Value::Null);
    assert_eq!(after["columns"][1]["assessment"], "ambiguous");
    for suffix in ["private", "a,b,c", "\"private"] {
        let error = inspect("columns-csv", &format!("{data}{suffix}")).unwrap_err();
        assert!(!error.contains("private"));
    }
    assert!(inspect("columns-csv", "").is_err());
}

#[test]
fn adapter_independent_evidence_rejects_private_read_errors() {
    use elzevir_app::import::evidence::analyze;
    let rows = [
        Ok(vec![String::from("q")]),
        Ok(vec![String::from("9780306406157")]),
        Err("secret decoder context"),
    ];
    let error = analyze(rows).err().unwrap().to_string();
    assert!(error.contains("row 3"));
    assert!(!error.contains("secret"));
    let rows = [
        vec!["q".to_owned()],
        vec!["0007".to_owned()],
        vec![" 0007 ".to_owned()],
    ];
    let report = analyze(rows.into_iter().map(Ok::<_, ()>)).unwrap();
    let table = inspect("columns-csv", "q\n0007\n 0007 \n").unwrap();
    assert_eq!(table["columns"], json!(report.columns));
    assert_eq!(table["columns"][0]["distinct"], 2);
    assert_eq!(table["columns"][0]["min_bytes"], 4);
    assert_eq!(table["columns"][0]["max_bytes"], 6);
}
