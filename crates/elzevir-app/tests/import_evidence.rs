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
    assert_eq!(report["version"], 4);
    assert_eq!(report["detectors"], "identifiers-8");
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
        // A heading and one check digit stay below the threshold (B-12).
        ("isbn", "9780306406157", "ambiguous"),
        ("isbn", "9780306406157\n9780140328721", "likely"),
        ("isbn", "9780306406157\n9780306406157", "ambiguous"),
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

const BOOK: &str = r#"<record xmlns="http://www.loc.gov/MARC21/slim">
<leader>00000nam a2200000 a 4500</leader>
<datafield tag="100" ind1="1" ind2=" "><subfield code="a">PrivateName</subfield></datafield>
<datafield tag="245" ind1="1" ind2="0"><subfield code="a">PrivateBook</subfield></datafield>
<datafield tag="952" ind1=" " ind2=" "><subfield code="a">A</subfield><subfield code="y">BK</subfield></datafield>
</record>"#;
const AUTH: &str = r"=LDR  00000nz  a2200000n  4500
=100  1\$aPrivateName
=400  1\$aPrivateVariant
=500  1\$aPrivateRelated
";

fn quoted(cell: &str) -> String {
    format!("\"{}\"", cell.replace('"', "\"\""))
}

#[test]
fn record_evidence_separates_embedded_classes_and_counts_rows_once() {
    let book = quoted(BOOK);
    let authority = quoted(AUTH);
    let source =
        format!("u,v,w\n1,{book},\n2,{authority},\n3,{book},{authority}\n4,,\n5,{book},<broken\n");
    let report = inspect("columns-csv", &source).unwrap();
    let records = &report["records"];
    assert_eq!(records["classification"], "mixed");
    assert_eq!(
        records["rows"],
        json!({"catalog":1,"authorities":1,"both":1,"neither":1,"unresolved":1})
    );
    assert_eq!(
        records["locations"][1],
        json!({"row":3,"column":2,"transport":"mnemonic","outcome":"authority"})
    );
    let field = &report["columns"][1]["embedded"];
    assert_eq!(field["marcxml"], 3);
    assert_eq!(field["mnemonic"], 1);
    assert_eq!(field["catalog"], 3);
    assert_eq!(field["items"], 3);
    assert_eq!(field["authorities"], 1);
    assert_eq!(field["variants"], 1);
    assert_eq!(field["references"], 1);
    assert!(!report.to_string().contains("Private"));
}

#[test]
fn record_evidence_requires_one_complete_record_before_counting_any_details() {
    let collection = |content: &str| {
        format!(r#"<collection xmlns="http://www.loc.gov/MARC21/slim">{content}</collection>"#)
    };
    let cells = [
        collection(""),
        collection(&BOOK.repeat(2)),
        format!("{BOOK}<private/>"),
        format!("<!DOCTYPE record>{BOOK}"),
        BOOK.replace("http://www.loc.gov/MARC21/slim", "urn:private"),
        format!("{AUTH}\n{AUTH}"),
        format!("{AUTH}private"),
    ];
    for cell in cells {
        let data = format!("x\n{}\n", quoted(&cell));
        let report = inspect("columns-csv", &data).unwrap();
        let embedded = &report["columns"][0]["embedded"];
        assert_eq!(embedded["invalid"], 1, "{report}");
        for key in ["catalog", "authorities", "items", "variants", "references"] {
            assert_eq!(embedded[key], 0);
        }
        assert_eq!(report["records"]["rows"]["unresolved"], 1);
        assert_eq!(report["records"]["classification"], "undetermined");
        assert!(!report.to_string().to_lowercase().contains("private"));
    }
}

#[test]
fn record_evidence_abstains_when_the_native_projection_or_leader_disagrees() {
    for cell in [
        AUTH.replace("00000nz", "00000nx"),
        AUTH.replace("00000nz ", "00000nzm"),
        BOOK.replace("100", "245"),
        AUTH.replace("=100", "=400"),
        format!("{AUTH}=100  1\\$aPrivateDuplicate"),
        BOOK.replace("00000nam", "00000nz "),
        BOOK.replace("00000nam", "00000na "),
        BOOK.replace("00000nam", "00000nxm"),
        BOOK.replace("245", "130"),
        BOOK.replace("100", "200"),
        BOOK.replace("PrivateBook", "  "),
        BOOK.replace("code=\"y\"", "code=\"p\""),
    ] {
        let report = inspect("columns-tsv", &format!("q\n{}\n", quoted(&cell))).unwrap();
        assert_eq!(
            report["records"]["locations"][0]["outcome"], "unresolved",
            "{report}"
        );
        assert_eq!(report["records"]["classification"], "undetermined");
        assert_eq!(report["columns"][0]["embedded"]["unresolved"], 1);
    }
}

#[test]
fn record_evidence_is_independent_of_transport_and_conservative_about_coverage() {
    let text = quoted("=LDR  00000nam a2200000 a 4500\n=245  10$aPrivateBook");
    let xml = quoted(&format!("\u{feff}  {BOOK}"));
    let authority = quoted(AUTH);
    let heading = quoted(
        r#"<record xmlns="http://www.loc.gov/MARC21/slim">
<leader>00000nz  a2200000n  4500</leader>
<datafield tag="100" ind1="1" ind2=" "><subfield code="a">PrivateName</subfield></datafield>
</record>"#,
    );
    for (source, class) in [
        (format!("p;q\n{xml};a\n{text};b\n"), "catalog"),
        (format!("p;q\na;{heading}\nb;{authority}\n"), "authorities"),
        (format!("p;q\na;{xml}\nb;\n"), "undetermined"),
        (format!("p;q\n{xml};a\n{xml};{xml}\n"), "undetermined"),
        (format!("p;ISBN\na;{xml}\n"), "undetermined"),
        (format!("p;q\n{xml};<broken\n"), "undetermined"),
        (format!("p;q\n{authority};<broken\n{xml};a\n"), "mixed"),
    ] {
        let report = inspect("columns-semicolon", &source).unwrap();
        assert_eq!(report["records"]["classification"], class, "{report}");
    }
    let report = inspect(
        "columns-csv",
        &format!("q\n{xml}\n9780306406157\n9780140328721\n9780321496942\n"),
    )
    .unwrap();
    assert_eq!(report["columns"][0]["assessment"], "ambiguous");
}

#[test]
fn record_evidence_observes_late_changes_beyond_the_location_page() {
    let mut data = "x,y\n".to_owned();
    for i in 0..51 {
        writeln!(data, "{i},{}", quoted(BOOK)).unwrap();
    }
    writeln!(data, "z,{}", quoted(AUTH)).unwrap();
    let report = inspect("columns-csv", &data).unwrap();
    let locations = report["records"]["locations"].as_array().unwrap();
    assert_eq!(locations.len(), 50);
    assert_eq!(
        locations[49],
        json!({"row":51,"column":2,"transport":"xml","outcome":"catalog"})
    );
    assert_eq!(report["records"]["classification"], "mixed");
    assert_eq!(report["columns"][1]["embedded"]["authorities"], 1);
    data.push_str("\"Private");
    assert!(
        !inspect("columns-csv", &data)
            .unwrap_err()
            .contains("Private")
    );
}

#[test]
fn opaque_serials_and_dois_need_independent_complete_spellings() {
    let input = "x,x,\n0378-5955,10.1000/Private.A,03785955\n2434-561x,10.12345/b-c,42\n2049-3630,10.9999/v2/3,17\n";
    let report = inspect("columns-csv", input).unwrap();
    let c = &report["columns"];
    assert_eq!(c[0]["candidates"], json!(["Instance.catalog.issn"]));
    assert_eq!(c[0]["valid_issns"], 3);
    assert_eq!(c[0]["hyphenated_issns"], 3);
    assert_eq!(c[0]["assessment"], "likely");
    assert_eq!(c[1]["candidates"], json!(["Instance.catalog.doi"]));
    assert_eq!(c[1]["doi_patterns"], 3);
    assert_eq!(c[1]["assessment"], "likely");
    assert_eq!(c[2]["valid_issns"], 1);
    assert_eq!(c[2]["assessment"], "unmapped");
    for s in ["0378", "2434", "Private", "10.9999"] {
        assert!(!report.to_string().contains(s));
    }
}

#[test]
fn labels_sparsity_and_canonical_duplicates_limit_identifier_evidence() {
    for (name, values, expected) in [
        // One row under a heading stays below the threshold (B-12).
        ("ISSN", "2434 561x", "ambiguous"),
        ("ISSN", "2434 561x\n0378-5955", "likely"),
        (
            "ISSN",
            "0000-0000\n0378-5956\n0378-5955 note",
            "incompatible",
        ),
        ("x", "03785955\n2434561X\n20493630", "ambiguous"),
        ("x", "2434-561X\n2434-561x\n0378-5955", "ambiguous"),
        ("DOI", "10.1234/journal_1", "ambiguous"),
        ("DOI", "10.1234/journal_1\n10.1234/journal_2", "likely"),
        (
            "DOI",
            "10.123/x\n10.1234567890/a\n10.1000/\n10.1000/x note",
            "incompatible",
        ),
        (
            "DOI",
            "https://doi.org/10.1234/abc\n10.1234/x;10.4567/y",
            "incompatible",
        ),
        ("x", "10.1234/a\n10.1234/A\n10.1234/b", "ambiguous"),
        ("doi", "10.1234/a\n \n ", "ambiguous"),
        ("ISSN", "0378-5955\n10.1000/example", "ambiguous"),
    ] {
        let r = inspect("columns-tsv", &format!("{name}\n{values}\n")).unwrap();
        assert_eq!(r["columns"][0]["assessment"], expected, "{r}");
    }
}

#[test]
fn issn_and_doi_hypotheses_weigh_spellings_and_refute_the_placeholder() {
    let score = |name: &str, values: &str| {
        let r = inspect("columns-tsv", &format!("{name}\n{values}\n")).unwrap();
        let column = &r["columns"][0];
        (
            column["assessment"].as_str().unwrap().to_owned(),
            column["hypotheses"][0]["score"].as_i64().unwrap(),
        )
    };
    // Three hyphenated values without a heading reach the threshold, two
    // do not.
    assert_eq!(
        score("x", "0378-5955\n2434-561X\n2049-3630"),
        ("likely".to_owned(), -425 + 3 * 532)
    );
    assert_eq!(
        score("x", "0378-5955\n2434-561X"),
        ("ambiguous".to_owned(), -425 + 2 * 532)
    );
    // Compact values weigh less, and without a hyphen and a heading the
    // column is not even proposed as ISSN (version 3 veto).
    assert_eq!(
        score("ISSN", "03785955\n2434561X\n20493630"),
        ("ambiguous".to_owned(), -425 + 549 + 3 * 246)
    );
    assert_eq!(
        score("ISSN", "03785955\n2434561X\n20493630\n00287644"),
        ("likely".to_owned(), -425 + 549 + 4 * 246)
    );
    // Without a heading, compact values never make ISSN likely, however
    // many there are.
    let compact: Vec<String> = (0..8)
        .map(|n| issn_with_check_digit(&format!("1234{n:03}")))
        .collect();
    let r = inspect("columns-tsv", &format!("x\n{}\n", compact.join("\n"))).unwrap();
    assert_eq!(r["columns"][0]["hypotheses"][0]["passes_threshold"], true);
    assert_eq!(r["columns"][0]["assessment"], "ambiguous");
    // A failing check digit counts against ISSN.
    assert_eq!(
        score("ISSN", "0378-5955\n2434-561X\n0378-5956"),
        ("ambiguous".to_owned(), -425 + 549 + 2 * 532 - 651)
    );
    // DOI names fold case before counting.
    assert_eq!(
        score("x", "10.1234/a\n10.1234/A\n10.1234/b\n10.1234/c"),
        ("likely".to_owned(), -425 + 3 * 663)
    );

    let r = inspect("columns-tsv", "ISSN\n0000-0000\n0378-5955\n2434-561X\n").unwrap();
    let h = &r["columns"][0]["hypotheses"][0];
    assert_eq!(h["refuted"], true);
    assert_eq!(h["passes_threshold"], false);
    assert_eq!(
        h["features"][2],
        json!({"name": "issn_placeholder", "count": 1})
    );
    assert_ne!(r["columns"][0]["assessment"], "likely");
}

#[test]
fn mixed_and_competing_identifier_columns_keep_all_candidates_and_late_failures() {
    let report = inspect(
        "columns-semicolon",
        "x;DOI;ISSN\n9780306406157;10.1234/a;0378-5955\n0378-5955;;\n10.1234/b;;\n",
    )
    .unwrap();
    let c = &report["columns"];
    assert_eq!(
        c[0]["candidates"],
        json!([
            "Instance.catalog.isbn",
            "Instance.catalog.issn",
            "Instance.catalog.doi"
        ])
    );
    for field in c.as_array().unwrap() {
        assert_eq!(field["competing"], true);
        assert_eq!(field["assessment"], "ambiguous");
    }
    let mut values = String::from("a,b\n");
    for n in 0..300 {
        writeln!(values, "10.1234/id-{n},0378-5955").unwrap();
    }
    values.push_str("10.1234/a note,2434-561x\n");
    let report = inspect("columns-csv", &values).unwrap();
    assert_eq!(report["columns"][0]["doi_patterns"], 300);
    assert_eq!(report["columns"][0]["canonical_dois_up_to_three"], 3);
    assert_eq!(report["columns"][0]["assessment"], "ambiguous");
    assert_eq!(report["columns"][1]["canonical_issns_up_to_three"], 2);
}

#[test]
fn doi_recognition_stops_at_the_byte_limit_and_keeps_unsupported_syntax_private() {
    let at_limit = format!("10.1234/{}", "a".repeat(248));
    let data = format!("doi\n{at_limit}\n{at_limit}x\n10.1234/x//y\n10.1234/é\n10.1234/end.\n");
    let report = inspect("columns-tsv", &data).unwrap();
    assert_eq!(report["columns"][0]["doi_patterns"], 1);
    assert_eq!(report["columns"][0]["assessment"], "ambiguous");
    assert!(!report.to_string().contains("10.1234"));
}

#[test]
fn isbn_hypotheses_sum_named_features_without_values() {
    let report = inspect(
        "columns-tsv",
        "isbn\tx\n9780306406157\t0-306-40615-2\n0-14-032872-6\t0306406152\n",
    )
    .unwrap();
    let h = &report["columns"][0]["hypotheses"][0];
    assert_eq!(h["target"], "Instance.catalog.isbn");
    assert_eq!(
        h["features"],
        json!([
            {"name": "heading", "count": 1, "weight": 549},
            {"name": "isbn13_check_digit", "count": 1, "weight": 663},
            {"name": "isbn10_check_digit", "count": 1, "weight": 344},
        ])
    );
    assert_eq!(h["score"], -425 + 549 + 663 + 344);
    assert_eq!(h["passes_threshold"], true);
    // The score passes, but the second column also claims ISBN: the policy
    // keeps its veto.
    assert_eq!(report["columns"][0]["competing"], true);
    assert_eq!(report["columns"][0]["assessment"], "ambiguous");
    // Two spellings of one number are one distinct value.
    let other = &report["columns"][1]["hypotheses"][0];
    assert_eq!(
        other["features"],
        json!([{"name": "isbn10_check_digit", "count": 1, "weight": 344}])
    );
    assert_eq!(other["passes_threshold"], false);
    assert!(!report.to_string().contains("9780306406157"));
}

#[test]
fn an_ismn_refutes_the_isbn_hypothesis_and_is_proposed_instead() {
    let ismns = "x\n979-0-060-11561-5\n9790001234566\n9790500018766\n";
    let report = inspect("columns-tsv", ismns).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["valid_isbns"], 0);
    assert_eq!(c["hypotheses"][0]["refuted"], true);
    assert_eq!(
        c["hypotheses"][0]["features"],
        json!([{"name": "ismn_prefix", "count": 3}])
    );
    // The same cells support the ISMN hypothesis.
    let ismn = &c["hypotheses"][1];
    assert_eq!(ismn["target"], "Instance.catalog.ismn");
    assert_eq!(
        ismn["features"],
        json!([{"name": "ismn13_check_digit", "count": 3, "weight": 663}])
    );
    assert_eq!(ismn["score"], -425 + 3 * 663);
    assert_eq!(ismn["passes_threshold"], true);
    assert_eq!(c["valid_ismns"], 3);
    assert_eq!(c["candidates"], json!(["Instance.catalog.ismn"]));
    assert_eq!(c["assessment"], "likely");
    let mixed = "isbn\n9780306406157\n9780140328721\n9790060115615\n";
    let report = inspect("columns-tsv", mixed).unwrap();
    assert_eq!(report["columns"][0]["assessment"], "ambiguous");
    assert_eq!(
        report["columns"][0]["candidates"],
        json!(["Instance.catalog.isbn", "Instance.catalog.ismn"])
    );
    assert_eq!(
        report["columns"][0]["hypotheses"][0]["passes_threshold"],
        false
    );
    // Music numbers under an ISBN heading fail as ISBNs.
    let misnamed = ismns.replacen('x', "isbn", 1);
    let c = &inspect("columns-tsv", &misnamed).unwrap()["columns"][0];
    assert_eq!(
        c["candidates"],
        json!(["Instance.catalog.isbn", "Instance.catalog.ismn"])
    );
    assert_eq!(c["assessment"], "incompatible");
}

#[test]
fn an_ismn_heading_names_the_destination_whatever_its_values() {
    // Both forms of one number, a second ISMN, a failing check digit and
    // one ISBN, under a heading that names ISMN.
    let data = "I.S.M.N.\tx\n979-0-060-11561-5\t1\nM-060-11561-5\t2\nm 0001 2345 8\t3\nM-060-11561-4\t4\n9780306406157\t5\n";
    let report = inspect("columns-tsv", data).unwrap();
    assert_eq!(report["detectors"], "identifiers-8");
    let c = &report["columns"][0];
    let ismn = c["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["target"] == "Instance.catalog.ismn")
        .unwrap();
    assert_eq!(
        ismn["features"],
        json!([
            {"name": "heading", "count": 1, "weight": 549},
            {"name": "ismn13_check_digit", "count": 1, "weight": 663},
            {"name": "ismn10_check_digit", "count": 1, "weight": 331},
            {"name": "invalid_check_digit", "count": 1, "weight": -651},
        ])
    );
    assert_eq!(ismn["score"], -425 + 549 + 663 + 331 - 651);
    assert_eq!(ismn["refuted"], false);
    assert_eq!(c["header_target"], "Instance.catalog.ismn");
    assert_eq!(c["valid_ismns"], 3);
    assert_eq!(
        c["candidates"],
        json!(["Instance.catalog.ismn", "Instance.catalog.isbn"])
    );
    assert_eq!(c["assessment"], "ambiguous");
    for private in ["9790060115615", "060-11561", "0001 2345", "I.S.M.N."] {
        assert!(!report.to_string().contains(private), "{private}");
    }
    // Other numbers carry no ISMN hypothesis.
    assert!(report["columns"][1].get("hypotheses").is_none());
    // A heading with no valid ISMN warns; the destination still takes it.
    let c = &inspect("columns-tsv", "ismn\nM-060-11561-4\nplate 12\n").unwrap()["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.ismn");
    assert_eq!(c["assessment"], "incompatible");
}

#[test]
fn an_lccn_heading_proposes_the_destination_and_values_alone_never_do() {
    // Four hyphenated two-digit-year numbers, one written twice, under a
    // heading that names LCCN.
    let data = "L.C.C.N.\n79-12345\n 79012345 \n85-000002\nn78-890351\n2001-000002\n63-2345//r86\n";
    let report = inspect("columns-tsv", data).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.lccn");
    assert_eq!(c["valid_lccns"], 6);
    assert_eq!(c["candidates"], json!(["Instance.catalog.lccn"]));
    // Ten digits also read as a failing ISBN; that hypothesis comes first.
    let lccn = hypothesis(c, "Instance.catalog.lccn").unwrap();
    assert_eq!(
        lccn["features"],
        json!([
            {"name": "heading", "count": 1, "weight": 549},
            {"name": "lccn_hyphenated", "count": 4, "weight": 232},
        ])
    );
    assert_eq!(lccn["score"], -425 + 549 + 4 * 232);
    assert_eq!(lccn["passes_threshold"], true);
    assert_eq!(c["assessment"], "likely");
    for private in ["79012345", "890351", "L.C.C.N."] {
        assert!(!report.to_string().contains(private), "{private}");
    }
    // Three hyphenated values fall short; plain digits carry no weight.
    let short = "lccn\n79-12345\n85-000002\n63-2345\n2001000002\n";
    let c = &inspect("columns-tsv", short).unwrap()["columns"][0];
    let lccn = hypothesis(c, "Instance.catalog.lccn").unwrap();
    assert_eq!(lccn["score"], -425 + 549 + 3 * 232);
    assert_eq!(lccn["passes_threshold"], false);
    assert_eq!(c["assessment"], "ambiguous");
    // The same values without the heading propose nothing and carry no
    // LCCN hypothesis.
    let c = &inspect("columns-tsv", &data.replacen("L.C.C.N.", "x", 1)).unwrap()["columns"][0];
    assert_eq!(c["valid_lccns"], 6);
    assert_eq!(c["candidates"], json!([]));
    assert!(hypothesis(c, "Instance.catalog.lccn").is_none());
    assert_eq!(c["assessment"], "unmapped");
    // A heading with no LCCN warns; the destination still takes it.
    let c = &inspect("columns-tsv", "lccn\nsee note\n1998-2005\n").unwrap()["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.lccn");
    assert_eq!(c["assessment"], "incompatible");
}

fn hypothesis<'a>(column: &'a Value, target: &str) -> Option<&'a Value> {
    column
        .get("hypotheses")?
        .as_array()?
        .iter()
        .find(|h| h["target"] == target)
}

#[test]
fn article_numbers_alone_never_propose_ean_and_book_numbers_never_count() {
    // Five valid EAN-13s, one written with spaces, under a neutral label:
    // item and retail barcodes look the same, so only a label proposes EAN.
    let eans =
        "codigo\n4006381333931\n4 006381 333931\n7891234567895\n5012345678900\n0012345678905\n";
    let report = inspect("columns-tsv", eans).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["valid_eans"], 5);
    assert!(hypothesis(c, "Instance.catalog.ean").is_none());
    assert!(
        !c["candidates"]
            .as_array()
            .unwrap()
            .contains(&json!("Instance.catalog.ean"))
    );
    assert_ne!(c["assessment"], "likely");
    for private in ["4006381333931", "7891234567895", "006381"] {
        assert!(!report.to_string().contains(private), "{private}");
    }
    // The same values under an EAN label pass with three distinct values.
    let named = "ean\n4006381333931\n4 006381 333931\n7891234567895\n5012345678900\n";
    let c = &inspect("columns-tsv", named).unwrap()["columns"][0];
    assert_eq!(c["candidates"], json!(["Instance.catalog.ean"]));
    let ean = hypothesis(c, "Instance.catalog.ean").unwrap();
    assert_eq!(ean["score"], -425 + 549 + 3 * 431);
    assert_eq!(c["assessment"], "likely");
    // ISBNs and ISMNs never count as EANs.
    let books = "ean\n9780306406157\n9790060115615\n9780140328721\n";
    let c = &inspect("columns-tsv", books).unwrap()["columns"][0];
    assert_eq!(c["valid_eans"], 0);
    assert_eq!(c["assessment"], "incompatible");
}

#[test]
fn an_ean_heading_names_the_destination_whatever_its_values() {
    // Two EANs, a failing check digit and an ISBN under an EAN heading.
    let data = "EAN-13\n4006381333931\n7891234567895\n4006381333932\n9780306406157\n";
    let report = inspect("columns-tsv", data).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.ean");
    let ean = hypothesis(c, "Instance.catalog.ean").unwrap();
    assert_eq!(
        ean["features"],
        json!([
            {"name": "heading", "count": 1, "weight": 549},
            {"name": "ean13_check_digit", "count": 2, "weight": 431},
            {"name": "invalid_check_digit", "count": 1, "weight": -651},
        ])
    );
    assert_eq!(ean["score"], -425 + 549 + 2 * 431 - 651);
    assert_eq!(c["valid_eans"], 2);
    assert_eq!(
        c["candidates"],
        json!(["Instance.catalog.ean", "Instance.catalog.isbn"])
    );
    assert_eq!(c["assessment"], "ambiguous");
    // A heading with no valid EAN warns; the destination still takes it.
    let c = &inspect("columns-tsv", "ean\n4006381333932\nsee box\n").unwrap()["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.ean");
    assert_eq!(c["assessment"], "incompatible");
}

#[test]
fn only_the_oclc_prefix_proposes_oclc_and_bare_digits_never_do() {
    // Bare digits under a neutral label read as OCLC numbers but carry no
    // weight: inventory and accession numbers look the same.
    let bare = "codigo\n12345\n67890\n111\n";
    let report = inspect("columns-tsv", bare).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["valid_oclcs"], 3);
    assert!(hypothesis(c, "Instance.catalog.oclc").is_none());
    assert!(
        !c["candidates"]
            .as_array()
            .unwrap()
            .contains(&json!("Instance.catalog.oclc"))
    );
    // Two values written after `(OCoLC)` pass without a heading.
    let prefixed = "x\n(OCoLC)ocm00012345\n(OCoLC)67890\n";
    let report = inspect("columns-tsv", prefixed).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["candidates"], json!(["Instance.catalog.oclc"]));
    let oclc = hypothesis(c, "Instance.catalog.oclc").unwrap();
    assert_eq!(
        oclc["features"],
        json!([{"name": "oclc_prefixed", "count": 2, "weight": 897}])
    );
    assert_eq!(oclc["score"], -425 + 2 * 897);
    assert_eq!(c["assessment"], "likely");
    for private in ["ocm00012345", "67890"] {
        assert!(!report.to_string().contains(private), "{private}");
    }
    // One prefixed value alone proposes the destination but falls short.
    let c = &inspect("columns-tsv", "x\n(OCoLC)67890\n").unwrap()["columns"][0];
    let oclc = hypothesis(c, "Instance.catalog.oclc").unwrap();
    assert_eq!(oclc["score"], -425 + 897);
    assert_ne!(c["assessment"], "likely");
}

#[test]
fn an_oclc_heading_names_the_destination_whatever_its_values() {
    let data = "OCLC number\n12345\n(OCoLC)ocn67890\n";
    let c = &inspect("columns-tsv", data).unwrap()["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.oclc");
    let oclc = hypothesis(c, "Instance.catalog.oclc").unwrap();
    assert_eq!(
        oclc["features"],
        json!([
            {"name": "heading", "count": 1, "weight": 549},
            {"name": "oclc_prefixed", "count": 1, "weight": 897},
        ])
    );
    assert_eq!(oclc["score"], -425 + 549 + 897);
    assert_eq!(c["valid_oclcs"], 2);
    assert_eq!(c["assessment"], "likely");
    // A heading with no OCLC number warns; the destination still takes it.
    let c = &inspect("columns-tsv", "oclc\nsee note\n").unwrap()["columns"][0];
    assert_eq!(c["header_target"], "Instance.catalog.oclc");
    assert_eq!(c["assessment"], "incompatible");
}

#[test]
fn invalid_check_digits_count_against_isbn_and_other_numbers_say_nothing() {
    let report = inspect(
        "columns-tsv",
        "x\ty\n9780306406158\t2023-11\n0306406153\t20231\n",
    )
    .unwrap();
    let c = &report["columns"];
    assert_eq!(
        c[0]["hypotheses"][0]["features"],
        json!([{"name": "invalid_check_digit", "count": 2, "weight": -651}])
    );
    assert_eq!(c[0]["hypotheses"][0]["score"], -425 - 2 * 651);
    assert_eq!(c[0]["assessment"], "unmapped");
    assert!(c[1].get("hypotheses").is_none());
}

#[test]
fn distinct_values_saturate_at_the_cap() {
    let mut data = String::from("x\n");
    for n in 0..40u64 {
        let first12 = format!("978{n:09}");
        let sum: u32 = first12
            .bytes()
            .enumerate()
            .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
            .sum();
        writeln!(data, "{first12}{}", (10 - sum % 10) % 10).unwrap();
    }
    let report = inspect("columns-tsv", &data).unwrap();
    let c = &report["columns"][0];
    assert_eq!(c["valid_isbns"], 40);
    assert_eq!(c["hypotheses"][0]["features"][0]["count"], 16);
    assert_eq!(c["hypotheses"][0]["score"], -425 + 16 * 663);
    assert_eq!(c["assessment"], "likely");
}

/// Append the ISSN check digit to seven digits.
fn issn_with_check_digit(seven: &str) -> String {
    let sum: u32 = seven
        .bytes()
        .zip((2..=8).rev())
        .map(|(digit, weight)| u32::from(digit - b'0') * weight)
        .sum();
    match (11 - sum % 11) % 11 {
        10 => format!("{seven}X"),
        check => format!("{seven}{check}"),
    }
}
