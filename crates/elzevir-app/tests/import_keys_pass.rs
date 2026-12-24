// SPDX-License-Identifier: GPL-3.0-or-later
//! The one-pass engine answers exactly as the pairwise engine where both
//! answer, and leaves members out instead of refusing at a budget (ADR 0014).
use elzevir_app::import::{
    evidence::keys::{self, Error, pass},
    scratch::{MemoryScratch, Scratch},
};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::io;

type Table = Vec<Vec<String>>;

fn rows(table: &Table) -> impl Iterator<Item = Result<Vec<String>, ()>> + '_ {
    table.iter().cloned().map(Ok)
}

fn pairwise(tables: &[Table], child: usize) -> Result<Value, String> {
    let inventory = keys::analyze(child, tables.len(), |n| {
        tables.get(n - 1).map(rows).ok_or(())
    })
    .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn spill(
    tables: &[Table],
    child: usize,
    scratch: &mut impl Scratch,
    limit: u64,
) -> Result<Value, String> {
    let inventory = pass::analyze(
        child,
        tables.len(),
        |n| tables.get(n - 1).map(rows).ok_or(()),
        scratch,
        limit,
    )
    .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn one_pass(tables: &[Table], child: usize, scratch: &mut impl Scratch) -> Result<Value, String> {
    spill(tables, child, scratch, u64::MAX)
}

/// The pairs as every engine must report them alike: version 3 adds a
/// frequency weight, which decides between `candidate` and `ambiguous`
/// where earlier versions looked at integers alone, and the coverage
/// tie-break of `keys-2`, which earlier versions leave competing.
fn pairs(report: Result<Value, String>) -> Result<Value, String> {
    report.map(|r| {
        let mut pairs = r.get("pairs").cloned().unwrap_or(Value::Null);
        for pair in pairs.as_array_mut().into_iter().flatten() {
            if let Some(pair) = pair.as_object_mut() {
                pair.remove("weight");
                if pair.remove("share").is_some() {
                    pair.insert("competing".into(), json!(true));
                }
                if pair.get("assessment") == Some(&json!("candidate")) {
                    pair.insert("assessment".into(), json!("ambiguous"));
                }
            }
        }
        pairs
    })
}

/// The pairs whose child satisfies `keep`.
fn kept(report: Result<Value, String>, keep: impl Fn(&Value) -> bool) -> Result<Value, String> {
    pairs(report).map(|pairs| {
        let all = pairs.as_array().cloned().unwrap_or_default();
        Value::Array(
            all.into_iter()
                .filter(|p| p.get("child").is_some_and(&keep))
                .collect(),
        )
    })
}

/// Single-column pairs, which version 1 reports.
fn single(report: Result<Value, String>) -> Result<Value, String> {
    kept(report, |c| c.get("second").is_none())
}

/// Pairs of at most two columns from `child`, which version 2's first step reports.
fn up_to_two(report: Result<Value, String>, child: usize) -> Result<Value, String> {
    kept(report, |c| {
        c.get("third").is_none() && c.get("member") == Some(&json!(child))
    })
}

fn version_two(tables: &[Table], child: usize) -> Result<Value, String> {
    let inventory = keys::discover(child, tables.len(), |n| {
        tables.get(n - 1).map(rows).ok_or(())
    })
    .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn table(width: usize, max_rows: usize) -> impl Strategy<Value = Table> {
    // Few spellings, blanks and numbers, so values repeat within and across tables.
    let cell = prop::sample::select(vec!["", " ", "A", "B", "C", "a", "1", "2", "01", "X7"]);
    prop::collection::vec(prop::collection::vec(cell, width), 0..=max_rows).prop_map(move |body| {
        let header = (1..=width).map(|c| format!("h{c}")).collect();
        std::iter::once(header)
            .chain(
                body.into_iter()
                    .map(|row| row.into_iter().map(str::to_owned).collect()),
            )
            .collect()
    })
}

fn source_set() -> impl Strategy<Value = (Vec<Table>, usize)> {
    sized_set(9)
}

fn sized_set(max_rows: usize) -> impl Strategy<Value = (Vec<Table>, usize)> {
    prop::collection::vec(
        (1usize..=3).prop_flat_map(move |width| table(width, max_rows)),
        2..=4,
    )
    .prop_flat_map(|tables| {
        let members = tables.len();
        (Just(tables), 1..=members)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn one_pass_matches_the_pairwise_engine((tables, child) in source_set()) {
        let mut scratch = MemoryScratch::default();
        let expected = pairwise(&tables, child);
        prop_assert!(expected.is_ok());
        let report = one_pass(&tables, child, &mut scratch);
        prop_assert_eq!(report.as_ref().map(|r| r["complete"].clone()), Ok(json!(true)));
        prop_assert_eq!(single(report), pairs(expected));
        prop_assert_eq!(scratch.held(), 0);
    }

    #[test]
    fn two_column_tuples_match_version_two((tables, child) in source_set()) {
        let expected = version_two(&tables, child);
        prop_assume!(expected.is_ok());
        let mut scratch = MemoryScratch::default();
        let report = one_pass(&tables, child, &mut scratch);
        prop_assert_eq!(up_to_two(report, child), up_to_two(expected, child));
        prop_assert_eq!(scratch.held(), 0);
    }

    #[test]
    fn split_buckets_answer_alike((tables, child) in sized_set(60), budget in 800usize..3000) {
        // One value is in at most 12 columns: 12 × (2 + 64) bytes fit in 800,
        // while 60 rows repeat a value often enough to pass the budget.
        let mut scratch = MemoryScratch::default();
        let report = split(&tables, child, &mut scratch, budget);
        let whole = one_pass(&tables, child, &mut MemoryScratch::default());
        // Weights and assessments too: the split must not change a thing.
        let raw = |r: Result<Value, String>| r.map(|r| r.get("pairs").cloned());
        prop_assert_eq!(raw(report), raw(whole));
        prop_assert_eq!(scratch.held(), 0);
    }
}

fn split(
    tables: &[Table],
    child: usize,
    scratch: &mut impl Scratch,
    budget: usize,
) -> Result<Value, String> {
    let inventory = pass::analyze_with(
        child,
        tables.len(),
        |n| tables.get(n - 1).map(rows).ok_or(()),
        scratch,
        u64::MAX,
        pass::Limits {
            bucket_bytes: budget,
            ..pass::Limits::default()
        },
    )
    .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

/// Distinct values that all fall in the first bucket.
fn one_bucket(count: usize) -> Vec<String> {
    use sha2::{Digest, Sha256};
    (0..)
        .map(|n| format!("v{n}"))
        .filter(|v| Sha256::digest(v.as_bytes()).first() == Some(&0))
        .take(count)
        .collect()
}

#[test]
fn a_bucket_over_its_budget_is_split_until_it_fits() {
    let values = one_bucket(200);
    let column = |name: &str, values: &[String]| {
        std::iter::once(vec![name.to_owned()])
            .chain(values.iter().map(|v| vec![v.clone()]))
            .collect::<Table>()
    };
    let mut repeated = values.clone();
    repeated.extend(values.iter().take(50).cloned());
    let tables = [column("child", &repeated), column("parent", &values)];
    // 400 entries of about 68 bytes need at least 16 classes of 2,000 bytes.
    let mut scratch = MemoryScratch::default();
    let report = split(&tables, 1, &mut scratch, 2_000).unwrap();
    assert_eq!(pairs(Ok(report.clone())), pairs(pairwise(&tables, 1)));
    assert_eq!(report["pairs"][0]["matched"], 250);
    assert_eq!(report["pairs"][0]["assessment"], "candidate");
    assert_eq!(scratch.held(), 0);
}

#[test]
fn a_repeated_value_needs_one_entry_and_one_too_large_refuses() {
    let many = |name: &str| {
        std::iter::once(vec![name.to_owned()])
            .chain(std::iter::repeat_n(vec!["S".to_owned()], 1_000))
            .collect::<Table>()
    };
    let tables = [many("a"), many("b")];
    // 2,000 cells spill 34,000 bytes; the value has two entries of 65 bytes.
    let report = split(&tables, 1, &mut MemoryScratch::default(), 200).unwrap();
    assert_eq!(pairs(Ok(report)), pairs(pairwise(&tables, 1)));
    let mut scratch = MemoryScratch::default();
    let error = split(&tables, 1, &mut scratch, 100);
    assert_eq!(error.unwrap_err(), "key comparison budget exceeded");
}

fn csv(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

#[test]
fn a_known_reference_reads_the_same_in_one_pass() {
    let parent = csv("secret,q\nprivate,X2\nx,X7\ny,X9");
    let child = csv("a\nX7\nX9\nX7\nX2");
    let tables = [parent, child];
    let mut scratch = MemoryScratch::default();
    let report = one_pass(&tables, 2, &mut scratch).unwrap();
    assert_eq!(pairs(Ok(report.clone())), pairs(pairwise(&tables, 2)));
    assert_eq!(report["version"], 3);
    assert_eq!(report["complete"], true);
    assert_eq!(report["dropped"], json!([]));
    assert_eq!(report["nulls"], "never_equal");
    let link = &report["pairs"][1];
    assert_eq!(link["matched"], 4);
    assert_eq!(link["first_match"], json!([2, 3]));
    assert_eq!(link["assessment"], "candidate");
}

#[test]
fn refusals_match_for_selection_and_ragged_tables() {
    let good = csv("a\nA");
    let ragged = csv("a,b\nA");
    for (tables, child) in [
        (vec![good.clone()], 1),
        (vec![good.clone(), good.clone()], 3),
        (vec![good.clone(), ragged], 1),
    ] {
        let mut scratch = MemoryScratch::default();
        assert_eq!(
            one_pass(&tables, child, &mut scratch).unwrap_err(),
            pairwise(&tables, child).unwrap_err(),
        );
    }
}

/// Child first, a parent that proves the reference, then a peer of 34
/// spilled bytes. Each spilled cell takes 16 bytes plus its value.
fn three_tables() -> [Table; 3] {
    [
        csv("a\nX7\nX9\nX7\nX2"),
        csv("secret,q\nprivate,X2\nx,X7\ny,X9"),
        csv("z\nA\nB"),
    ]
}

#[test]
fn the_spill_limit_leaves_a_member_out_and_keeps_the_rest_exact() {
    let tables = three_tables();
    let whole = one_pass(&tables, 1, &mut MemoryScratch::default()).unwrap();
    assert_eq!(whole["pairs"][1]["assessment"], "candidate");
    // 72 bytes for the child and 111 for the parent fit; the peer does not.
    let mut scratch = MemoryScratch::default();
    let report = spill(&tables, 1, &mut scratch, 200).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["dropped"],
        json!([{"member": 3, "columns": 1, "budget": "spill"}])
    );
    let link = &report["pairs"][1];
    for field in [
        "matched",
        "orphans",
        "multiple",
        "first_match",
        "child",
        "parent",
    ] {
        assert_eq!(link[field], whole["pairs"][1][field]);
    }
    // The left-out peer could have competed, so nothing is a candidate.
    assert_eq!(link["assessment"], "ambiguous");
    assert_eq!(report["pairs"].as_array().unwrap().len(), 2);
    assert_eq!(scratch.held(), 0);
}

#[test]
fn without_the_child_nothing_is_compared() {
    let report = spill(&three_tables(), 1, &mut MemoryScratch::default(), 50).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(report["pairs"], json!([]));
    assert_eq!(
        report["dropped"],
        json!([
            {"member": 1, "columns": 1, "budget": "spill"},
            {"member": 2, "columns": 2, "budget": "spill"},
            {"member": 3, "columns": 1, "budget": "spill"},
        ])
    );
}

#[test]
fn the_pair_budget_leaves_out_only_the_member_that_does_not_fit() {
    let header = |width: usize| vec![(1..=width).map(|c| c.to_string()).collect::<Vec<_>>()];
    // 64 × 31 pairs fit, 32 more columns would not, one more column does.
    let tables = [header(64), header(31), header(32), header(1)];
    let report = one_pass(&tables, 1, &mut MemoryScratch::default()).unwrap();
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["dropped"],
        json!([{"member": 3, "columns": 32, "budget": "pairs"}])
    );
    assert_eq!(report["pairs"].as_array().unwrap().len(), 64 * 32);
}

#[test]
fn a_left_out_member_is_still_validated() {
    let mut tables = three_tables().to_vec();
    tables.push(csv("w,v\nA"));
    for limit in [200, 50] {
        let error = pass::analyze(
            1,
            tables.len(),
            |n| tables.get(n - 1).map(rows).ok_or(()),
            &mut MemoryScratch::default(),
            limit,
        );
        assert!(matches!(error, Err(Error::Table(4, 2))));
    }
    let mut tables = three_tables();
    tables
        .last_mut()
        .unwrap()
        .push(vec![String::new(), String::new()]);
    let error = spill(&tables, 1, &mut MemoryScratch::default(), 200);
    assert_eq!(error.unwrap_err(), "invalid table at member 3, row 4");
}

/// Fails every write, as a full disk would.
struct Broken;

impl Scratch for Broken {
    fn append(&mut self, _: usize, _: &[u8]) -> io::Result<()> {
        Err(io::Error::other("full"))
    }

    fn take(&mut self, _: usize) -> io::Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn read(&mut self, _: usize, _: u64, _: usize) -> io::Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn remove(&mut self, _: usize) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_failing_scratch_port_refuses_the_inspection() {
    let tables = [csv("a\nA"), csv("b\nA")];
    let error = pass::analyze(
        1,
        2,
        |n| tables.get(n - 1).map(rows).ok_or(()),
        &mut Broken,
        u64::MAX,
    );
    assert!(matches!(error, Err(Error::Scratch)));
}
