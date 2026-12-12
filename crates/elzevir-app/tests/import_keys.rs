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
    assert_eq!(report["version"], 1);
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
fn a_failed_last_member_or_a_budget_overrun_discards_the_report() {
    let wide = "s,".repeat(45);
    for broken in ["private\n\"truncated", "private\np,q", ""] {
        let error = inspect("keys-csv", &["x\nA", "y\nA", broken], 1).unwrap_err();
        assert!(!error.contains("private"));
    }
    assert!(inspect("keys-csv", &[&wide, &wide], 1).is_err());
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
