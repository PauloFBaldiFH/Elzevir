// SPDX-License-Identifier: GPL-3.0-or-later
//! Structural relationships in unknown exports, with no profile or names.
use elzevir_app::import::inspection::{self, Reader};
use serde_json::{Value, json};

fn inspect(reader: &str, members: &[&str], child: usize) -> Result<Value, String> {
    let report = inspection::read_set(child, members.len(), Reader::parse(reader)?, |n| {
        members
            .get(n - 1)
            .map(|s| s.as_bytes())
            .ok_or_else(|| "private".to_owned())
    })?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[test]
fn opaque_many_to_one_requires_value_matches_across_independent_row_orders() {
    let child = "a\nX7\nX9\nX7\nX2\n";
    let parent = "secret,q\nprivate,X2\nx,X7\ny,X9\n";
    let report = inspect("keys-csv", &[parent, child], 2).unwrap();
    assert_eq!(report["version"], 3);
    assert_eq!(report["complete"], true);
    assert_eq!(report["nulls"], "never_equal");
    assert!(report.get("paths").is_none());
    assert!(report["pairs"][0]["child"].get("second").is_none());
    assert_eq!(report["pairs"][0]["assessment"], "unmapped");
    let link = &report["pairs"][1];
    assert_eq!(link["child"]["column"], 1);
    assert_eq!(link["parent"]["member"], 1);
    assert_eq!(link["parent"]["column"], 2);
    assert_eq!(link["matched"], 4);
    assert_eq!(link["first_match"], json!([2, 3]));
    assert_eq!(link["cardinality"], "many_to_one");
    assert_eq!(link["assessment"], "candidate");
    for value in ["secret", "private", "X7"] {
        assert!(!report.to_string().contains(value));
    }
}

#[test]
fn competitors_across_and_within_members_veto_every_choice() {
    let child = "q\nA\nA\nB\nC\n";
    let p = "p\nB\nC\nA\n";
    let q = "p;p\nA;B\nC;A\nB;C\n";
    for members in [[child, p, q], [child, q, p]] {
        let report = inspect("keys-semicolon", &members, 1).unwrap();
        let pairs = report["pairs"].as_array().unwrap();
        assert_eq!(pairs.len(), 3);
        for pair in pairs {
            assert_eq!(pair["competing"], true);
            assert_eq!(pair["assessment"], "ambiguous");
        }
    }
}

#[test]
fn coverage_does_not_explain_coincidences_or_repair_incomplete_keys() {
    for (child, parent, assessment) in [
        ("1\n2\n3\n1", "3\n2\n1", "ambiguous"),
        ("-1\n+2\n03\n-1", "03\n+2\n-1", "ambiguous"),
        ("A\nB\nC", "C\nB\nA", "ambiguous"),
        ("A\nA\nA", "A", "ambiguous"),
        ("A\nB\nC\nA\n ", "A\nB\nC", "ambiguous"),
        ("A\nB\nC\nA", "A\nB\nC\nD\nD", "incompatible"),
        ("A\nB\nC\nA", "A\nB\nC\n ", "incompatible"),
        ("A\nB\nC\nA", "A\nB\nC\nA", "incompatible"),
        ("", "A", "unmapped"),
    ] {
        let report = inspect(
            "keys-tsv",
            &[&format!("a\n{child}\n"), &format!("b\n{parent}\n")],
            1,
        )
        .unwrap();
        assert_eq!(report["pairs"][0]["assessment"], assessment, "{report}");
    }
}

#[test]
fn blank_orphan_multiple_and_unique_counts_partition_the_rows_without_coercion() {
    let child = "a\n  \n07\n\"X\nY\"\nA\nA\nx\n A\n7\n";
    let parent = "b\nA\nA\n7\n\"X\nY\"\nX\n";
    let report = inspect("keys-csv", &[child, parent], 1).unwrap();
    let p = &report["pairs"][0];
    assert_eq!(p["child"]["rows"], 8);
    assert_eq!(p["child"]["blank"], 1);
    assert_eq!(p["orphans"], 3);
    assert_eq!(p["matched"], 2);
    assert_eq!(p["multiple"], 2);
    assert_eq!(p["first_match"], json!([4, 5]));
    assert_eq!(p["first_orphan"], 3);
    assert_eq!(p["first_multiple"], 5);
    assert_eq!(p["cardinality"], Value::Null);
}

#[test]
fn a_failed_last_member_discards_the_report_and_a_budget_leaves_it_incomplete() {
    let wide = "s,".repeat(45);
    for broken in ["private\n\"truncated", "private\np,q", ""] {
        let error = inspect("keys-csv", &["x\nA", "y\nA", broken], 1).unwrap_err();
        assert!(!error.contains("private"));
    }
    // 46 × 46 pairs pass the pair budget (ADR 0014, decision 4).
    let report = inspect("keys-csv", &[&wide, &wide], 1).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["dropped"],
        json!([{"member": 2, "columns": 46, "budget": "pairs"}])
    );
    let paths = inspect("composite-csv", &[&wide, &wide], 1).unwrap();
    assert_eq!(paths["complete"], false);
    assert_eq!(paths["dropped"], report["dropped"]);
    assert_eq!(paths["paths"], json!([]));
    assert!(inspect("keys-csv", &["x\nA"], 1).is_err());
    assert!(inspect("keys-csv", &["x\nA", "y\nB"], 0).is_err());
}

#[test]
fn a_competitor_beyond_the_staff_page_still_vetoes_the_first_pair() {
    let parent = ["q", "A", "B", "C"]
        .map(|v| {
            let middle = if v == "C" { "D" } else { v };
            format!("{v},{},{v}", vec![middle; 49].join(","))
        })
        .join("\n");
    let report = inspect("keys-csv", &["q\nA\nB\nC\nA", &parent], 1).unwrap();
    assert_eq!(report["pairs"][0]["assessment"], "ambiguous");
    assert_eq!(report["pairs"][50]["competing"], true);
}

#[test]
fn a_decoded_stream_interrupted_after_complete_matches_exposes_no_partial_result() {
    let error = elzevir_app::import::evidence::keys::analyze(1, 2, |n| {
        let mut rows = ["x", "A", "B", "C"]
            .map(|v| Ok(vec![v.to_owned()]))
            .to_vec();
        if n == 2 {
            rows.push(Err("private"));
        }
        Ok::<_, ()>(rows)
    })
    .err()
    .unwrap()
    .to_string();
    assert!(error.contains("member 2, row 5"));
    assert!(!error.contains("private"));
}

#[test]
fn composite_keys_follow_the_actual_middle_row_across_opaque_tables() {
    let child = "x,y\nB,02\nA,01\nB,01\nB,02\n";
    let middle = "p,q,r\n01,A,T2\n01,B,T3\n02,A,T3\n02,B,T1\n";
    let end = "z\nT2\nT1\nT3\n";
    let report = inspect("composite-csv", &[middle, child, end], 2).unwrap();
    assert_eq!(report["version"], 3);
    assert_eq!(report["complete"], true);
    let paths = report["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 1, "{report}");
    let path = &paths[0];
    assert_eq!(path["rows"], json!([2, 5, 3]));
    let first = &report["pairs"][usize::try_from(path["first"].as_u64().unwrap()).unwrap() - 1];
    let next = &report["pairs"][usize::try_from(path["next"].as_u64().unwrap()).unwrap() - 1];
    assert_eq!(first["child"]["column"], 1);
    assert_eq!(first["child"]["second"], 2);
    assert_eq!(first["parent"]["column"], 2);
    assert_eq!(first["parent"]["second"], 1);
    assert_eq!(first["matched"], 4);
    assert_eq!(first["assessment"], "candidate");
    assert_eq!(next["first_match"], json!([2, 2]));
    assert_eq!(next["parent"]["member"], 3);
    assert!(!report.to_string().contains("T2"));
    let duplicate = inspect("composite-csv", &[middle, child, end, end], 2).unwrap();
    assert_eq!(duplicate["paths"], json!([]));
}

fn aligned(report: &Value) -> Option<&Value> {
    report.get("pairs")?.as_array()?.iter().find(|p| {
        p.pointer("/child/member").and_then(Value::as_u64) == Some(1)
            && p.pointer("/child/second").and_then(Value::as_u64) == Some(2)
            && p.pointer("/parent/second").and_then(Value::as_u64) == Some(2)
    })
}

#[test]
fn matching_components_in_separate_rows_never_establish_a_tuple() {
    let parent = "p;q\nA;01\nA;02\nB;01\n";
    let child = "x;y\nA;01\nB;02\nA;\n;\nA;1\nA;01\n";
    let report = inspect("composite-semicolon", &[child, parent], 1).unwrap();
    let p = aligned(&report).unwrap();
    assert_eq!(p["child"]["blank"], 2);
    assert_eq!(p["child"]["partial"], 1);
    assert_eq!(p["orphans"], 2);
    assert_eq!(p["first_orphan"], 3);
    assert_eq!(p["matched"], 2);
    assert_eq!(p["assessment"], "incompatible");
    let child = "a;b\nB;02\n";
    let report = inspect("composite-semicolon", &[child, parent], 1).unwrap();
    assert_eq!(aligned(&report).unwrap()["assessment"], "unmapped");
}

#[test]
fn tuple_boundaries_duplicate_parents_and_partial_keys_survive_review() {
    let child = "a\tb\nab\tc\na\tbc\nab\tc\na\tc\n";
    let parent = "x\ty\na\tbc\nab\tc\na\tc\n";
    let report = inspect("composite-tsv", &[child, parent], 1).unwrap();
    let p = aligned(&report).unwrap();
    assert_eq!(p["matched"], 4);
    assert_eq!(p["first_match"], json!([2, 3]));
    assert_eq!(p["assessment"], "candidate");
    for (extra, multiple) in [("ab\tc\n", 2), ("a\t\n", 0)] {
        let report = inspect("composite-tsv", &[child, &format!("{parent}{extra}")], 1).unwrap();
        let p = aligned(&report).unwrap();
        assert_eq!(p["multiple"], multiple);
        assert_eq!(p["assessment"], "incompatible");
    }
}

#[test]
fn alignments_and_peer_tables_compete_before_paths_are_admitted() {
    let child = "a,b\nA,B\nB,A\nA,A\nA,B\n";
    let parent = "x,y\nA,A\nA,B\nB,A\n";
    let report = inspect("composite-csv", &[child, parent], 1).unwrap();
    for p in report["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["child"]["second"] == 2)
    {
        assert_eq!(p["assessment"], "ambiguous");
        assert_eq!(p["competing"], true);
    }
    let child = "a,b\nA,X\nA,Y\nB,X\nA,X\n";
    let parent = "x,y\nA,X\nA,Y\nB,X\n";
    let other = "x,y\nX,B\nY,A\nX,A\n";
    for files in [[child, parent, other], [child, other, parent]] {
        let report = inspect("composite-csv", &files, 1).unwrap();
        assert_eq!(aligned(&report).unwrap()["competing"], true);
        assert_eq!(report["paths"], json!([]));
    }
}

#[test]
fn complete_unique_parent_columns_need_no_superset_and_late_errors_abort() {
    let child = "x,y\nA,B\nB,C\nC,C\nA,B\n";
    let parent = "x,y\nA,B\nB,C\nC,C\n";
    let report = inspect("composite-csv", &[child, parent], 1).unwrap();
    assert!(aligned(&report).is_none());
    let numbers = inspect(
        "composite-csv",
        &["x,y\n1,2\n1,3\n2,3\n2,3", "x,y\n1,2\n1,3\n2,3"],
        1,
    )
    .unwrap();
    // Version 3 weighs the shared values instead of vetoing integers: these
    // tuples are held by the two compared columns alone (definition keys-1).
    assert_eq!(aligned(&numbers).unwrap()["child"]["numeric_only"], true);
    assert_eq!(aligned(&numbers).unwrap()["assessment"], "candidate");
    let wide = "x,".repeat(46);
    let left_out = inspect("composite-csv", &[&wide, &wide], 1).unwrap();
    assert_eq!(left_out["complete"], false);
    let error = inspect("composite-csv", &[child, parent, "x\n\"secret"], 1).unwrap_err();
    assert!(!error.contains("secret"));
}
