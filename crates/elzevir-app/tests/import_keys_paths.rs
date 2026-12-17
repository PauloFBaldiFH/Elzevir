// SPDX-License-Identifier: GPL-3.0-or-later
//! Paths in one pass (ADR 0014, structural inventory version 3): the same
//! comparisons as one analysis per member, witnesses that match a direct
//! reading of the rows, and version 2's answer wherever both engines agree
//! on the candidates.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "helpers read fixed fixtures and generated reports"
)]
use elzevir_app::import::{
    evidence::keys::{self, pass},
    scratch::{MemoryScratch, Scratch},
};
use proptest::prelude::*;
use serde_json::{Value, json};

type Table = Vec<Vec<String>>;

fn rows(table: &Table) -> impl Iterator<Item = Result<Vec<String>, ()>> + '_ {
    table.iter().cloned().map(Ok)
}

fn open(
    tables: &[Table],
) -> impl FnMut(usize) -> Result<std::vec::IntoIter<Result<Vec<String>, ()>>, ()> + '_ {
    |n| {
        let table = tables.get(n - 1).ok_or(())?;
        Ok(rows(table).collect::<Vec<_>>().into_iter())
    }
}

fn discover(
    tables: &[Table],
    child: usize,
    scratch: &mut impl Scratch,
    limit: u64,
    bucket_bytes: usize,
) -> Result<Value, String> {
    let limits = pass::Limits {
        bucket_bytes,
        ..pass::Limits::default()
    };
    let inventory = pass::discover_with(child, tables.len(), open(tables), scratch, limit, limits)
        .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn whole(tables: &[Table], child: usize) -> Result<Value, String> {
    let mut scratch = MemoryScratch::default();
    let report = discover(tables, child, &mut scratch, u64::MAX, pass::BUCKET_BYTES);
    assert_eq!(scratch.held(), 0);
    report
}

fn analyze(tables: &[Table], member: usize) -> Value {
    let inventory = pass::analyze(
        member,
        tables.len(),
        open(tables),
        &mut MemoryScratch::default(),
        u64::MAX,
    )
    .unwrap();
    serde_json::to_value(&inventory).unwrap()
}

fn version_two(tables: &[Table], child: usize) -> Result<Value, String> {
    let inventory = keys::discover(child, tables.len(), open(tables)).map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn list(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn candidate(pair: &Value) -> bool {
    pair["assessment"] == "candidate"
}

/// Positions of a column or tuple, one-based, in comparison order.
fn positions(column: &Value) -> Vec<usize> {
    ["column", "second", "third", "fourth"]
        .iter()
        .filter_map(|f| column.get(*f).and_then(Value::as_u64))
        .filter_map(|p| usize::try_from(p).ok())
        .collect()
}

/// The key of `columns` in a data row, or `None` when a component is blank.
fn key(row: &[String], columns: &[usize]) -> Option<Vec<String>> {
    columns
        .iter()
        .map(|p| row.get(p - 1).filter(|v| !v.trim().is_empty()).cloned())
        .collect()
}

fn member(column: &Value) -> usize {
    column["member"]
        .as_u64()
        .and_then(|m| usize::try_from(m).ok())
        .unwrap()
}

/// Data rows with their logical numbers (the header is row one).
fn numbered(table: &Table) -> impl Iterator<Item = (u64, &Vec<String>)> {
    (2..).zip(table.iter().skip(1))
}

/// First row of `table` whose `columns` hold `wanted`.
fn first_with(table: &Table, columns: &[usize], wanted: &[String]) -> Option<(u64, Vec<String>)> {
    numbered(table)
        .find(|(_, row)| key(row, columns).as_deref() == Some(wanted))
        .map(|(n, row)| (n, row.clone()))
}

/// Witness read straight from the rows: the earliest child row whose first
/// middle row has a complete key for the next comparison.
fn witness(tables: &[Table], first: &Value, next: &Value) -> Option<[u64; 3]> {
    let child = tables.get(member(&first["child"]) - 1)?;
    let middle = tables.get(member(&first["parent"]) - 1)?;
    let target = tables.get(member(&next["parent"]) - 1)?;
    numbered(child).find_map(|(start, row)| {
        let wanted = key(row, &positions(&first["child"]))?;
        let (via, row) = first_with(middle, &positions(&first["parent"]), &wanted)?;
        let onward = key(&row, &positions(&next["child"]))?;
        let (end, _) = first_with(target, &positions(&next["parent"]), &onward)?;
        Some([start, via, end])
    })
}

/// Paths derived from a report's pairs and the rows, independent of the engine.
fn reference(tables: &[Table], child: usize, report: &Value) -> Value {
    let pairs = list(&report["pairs"]);
    let mut paths = Vec::new();
    for (i, first) in pairs.iter().enumerate() {
        if member(&first["child"]) != child || !candidate(first) {
            continue;
        }
        for (j, next) in pairs.iter().enumerate() {
            let chained = member(&next["child"]) == member(&first["parent"])
                && member(&next["parent"]) != child;
            if !chained || !candidate(next) {
                continue;
            }
            if let Some(rows) = witness(tables, first, next) {
                paths.push(json!({"first": i + 1, "next": j + 1, "rows": rows}));
            }
        }
    }
    Value::Array(paths)
}

/// A path named by its two comparisons, not by positions in `pairs`.
fn routes(report: &Value) -> Vec<Value> {
    let pairs = list(&report["pairs"]);
    let at = |p: &Value, field: &str| {
        p[field]
            .as_u64()
            .and_then(|n| pairs.get(usize::try_from(n).ok()? - 1))
            .map(|pair| json!([pair["child"], pair["parent"]]))
    };
    list(&report["paths"])
        .iter()
        .map(|p| json!([at(p, "first"), at(p, "next"), p["rows"]]))
        .collect()
}

fn candidates(report: &Value) -> Vec<Value> {
    list(&report["pairs"])
        .into_iter()
        .filter(candidate)
        .map(|p| json!([p["child"], p["parent"]]))
        .collect()
}

fn table(width: usize, max_rows: usize) -> impl Strategy<Value = Table> {
    // Few spellings and blanks, so values repeat within and across tables.
    let cell = prop::sample::select(vec!["", " ", "A", "B", "C", "X7", "Q", "Z"]);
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
    prop::collection::vec((1usize..=2).prop_flat_map(|w| table(w, 8)), 2..=4).prop_flat_map(
        |tables| {
            let members = tables.len();
            (Just(tables), 1..=members)
        },
    )
}

/// A child that refers to a middle table that refers to a target, with
/// rare identifiers, repeated references and the occasional blank, so that
/// paths are common, plus a random peer.
fn chained_set() -> impl Strategy<Value = (Vec<Table>, usize)> {
    let ids = |prefix: &'static str, n: usize| (1..=n).map(move |i| format!("{prefix}-{i}"));
    (
        3usize..=6,
        3usize..=6,
        1usize..=12,
        table(1, 6),
        any::<bool>(),
    )
        .prop_flat_map(move |(targets, middles, children, peer, blank)| {
            let target_ids: Vec<String> = ids("rec", targets).collect();
            let middle_ids: Vec<String> = ids("itm", middles).collect();
            let refs = |pool: Vec<String>, n| prop::collection::vec(prop::sample::select(pool), n);
            (
                refs(target_ids.clone(), middles),
                refs(middle_ids.clone(), children),
                Just((target_ids, middle_ids, peer, blank)),
            )
                .prop_map(|(onward, back, (target_ids, middle_ids, peer, blank))| {
                    let header = |a: &str, b: &str| vec![a.to_owned(), b.to_owned()];
                    let mut target = vec![header("record", "title")];
                    target.extend(target_ids.iter().map(|id| vec![id.clone(), "T".to_owned()]));
                    let mut middle = vec![header("item", "record")];
                    middle.extend(
                        middle_ids
                            .iter()
                            .zip(onward)
                            .map(|(id, r)| vec![id.clone(), r]),
                    );
                    if blank && let Some(cell) = middle.last_mut().and_then(|row| row.get_mut(1)) {
                        cell.clear();
                    }
                    let mut child = vec![header("loan", "item")];
                    child.extend((1..).zip(back).map(|(n, i)| vec![format!("L{n}"), i]));
                    (vec![child, middle, target, peer], 1)
                })
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn pairs_are_one_analysis_per_member((tables, child) in source_set()) {
        let report = whole(&tables, child).unwrap();
        let root = analyze(&tables, child);
        let mut expected = list(&root["pairs"]);
        let mut parents: Vec<usize> = expected
            .iter()
            .filter(|p| candidate(p))
            .map(|p| member(&p["parent"]))
            .collect();
        parents.sort_unstable();
        parents.dedup();
        for parent in parents {
            expected.extend(list(&analyze(&tables, parent)["pairs"]));
        }
        prop_assert_eq!(&report["pairs"], &Value::Array(expected));
        prop_assert_eq!(&report["version"], &json!(3));
        prop_assert_eq!(&report["complete"], &json!(true));
    }

    #[test]
    fn witnesses_match_the_rows((tables, child) in source_set()) {
        let report = whole(&tables, child).unwrap();
        prop_assert_eq!(&report["paths"], &reference(&tables, child, &report));
    }

    #[test]
    fn chained_witnesses_match_the_rows((tables, child) in chained_set()) {
        let report = whole(&tables, child).unwrap();
        prop_assert_eq!(&report["paths"], &reference(&tables, child, &report));
    }

    #[test]
    fn chained_paths_match_version_two((tables, child) in chained_set()) {
        let earlier = version_two(&tables, child);
        prop_assume!(earlier.is_ok());
        let earlier = earlier.unwrap();
        let report = whole(&tables, child).unwrap();
        prop_assume!(candidates(&report) == candidates(&earlier));
        prop_assert_eq!(routes(&report), routes(&earlier));
    }

    #[test]
    fn split_buckets_find_the_same_paths((tables, child) in source_set(), budget in 400usize..900) {
        let mut scratch = MemoryScratch::default();
        let report = discover(&tables, child, &mut scratch, u64::MAX, budget);
        prop_assert_eq!(report, whole(&tables, child));
        prop_assert_eq!(scratch.held(), 0);
    }

    #[test]
    fn paths_match_version_two_where_the_candidates_agree((tables, child) in source_set()) {
        let earlier = version_two(&tables, child);
        prop_assume!(earlier.is_ok());
        let earlier = earlier.unwrap();
        let report = whole(&tables, child).unwrap();
        // Weights can change a candidate, and version 3 adds wider tuples.
        prop_assume!(candidates(&report) == candidates(&earlier));
        prop_assert_eq!(routes(&report), routes(&earlier));
    }
}

fn csv(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

/// Loans point at items and items at records. Values are rare enough for
/// the frequency weights, and repeated enough for many-to-one, to make
/// both references candidates.
fn chain(item_rows: &str) -> Vec<Table> {
    vec![
        csv("loan,item\nL1,itm-k\nL2,itm-m\nL3,itm-k\nL4,itm-p"),
        csv(item_rows),
        csv("record,title\nrec-x,Alpha\nrec-y,Beta\nrec-z,Gamma"),
    ]
}

fn pair(report: &Value, index: usize) -> &Value {
    &report["pairs"][index - 1]
}

#[test]
fn a_path_follows_the_first_match_through_the_middle_row() {
    let tables = chain("item,record\nitm-m,rec-y\nitm-k,rec-x\nitm-p,rec-z\nitm-q,rec-x");
    let report = whole(&tables, 1).unwrap();
    let paths = list(&report["paths"]);
    assert_eq!(paths.len(), 1);
    let path = &paths[0];
    let first = usize::try_from(path["first"].as_u64().unwrap()).unwrap();
    let next = usize::try_from(path["next"].as_u64().unwrap()).unwrap();
    assert_eq!(pair(&report, first)["parent"]["member"], 2);
    assert_eq!(pair(&report, next)["parent"]["member"], 3);
    // Loan L1 (row 2) holds itm-k, item row 3, which holds rec-x, row 2.
    assert_eq!(path["rows"], json!([2, 3, 2]));
    assert_eq!(report["paths"], reference(&tables, 1, &report));
}

#[test]
fn a_blank_middle_key_leaves_the_second_reference_ambiguous_and_no_path() {
    let tables = chain("item,record\nitm-m,rec-y\nitm-k, \nitm-p,rec-z\nitm-q,rec-y");
    let report = whole(&tables, 1).unwrap();
    let onward: Vec<_> = list(&report["pairs"])
        .into_iter()
        .filter(|p| member(&p["child"]) == 2 && member(&p["parent"]) == 3 && p["matched"] != 0)
        .collect();
    assert_eq!(onward.len(), 1);
    assert_eq!(onward[0]["child"]["blank"], 1);
    assert_eq!(onward[0]["assessment"], "ambiguous");
    assert_eq!(report["paths"], json!([]));
}

#[test]
fn a_reference_back_to_the_child_is_no_path() {
    let tables = vec![
        csv("loan,item\nL1,itm-k\nL2,itm-m\nL3,itm-k\nL4,itm-p"),
        csv("item,last\nitm-m,L2\nitm-k,L1\nitm-p,L1\nitm-q,L3"),
    ];
    let report = whole(&tables, 1).unwrap();
    let back = list(&report["pairs"])
        .iter()
        .filter(|p| candidate(p) && member(&p["child"]) == 2 && member(&p["parent"]) == 1)
        .count();
    assert_eq!(back, 1);
    assert_eq!(report["paths"], json!([]));
}

#[test]
fn an_incomplete_result_withholds_every_candidate_and_path() {
    let tables = chain("item,record\nitm-m,rec-y\nitm-k,rec-x\nitm-p,rec-z\nitm-q,rec-x");
    assert_eq!(list(&whole(&tables, 1).unwrap()["paths"]).len(), 1);
    // The record table does not fit in 330 spilled bytes.
    let mut scratch = MemoryScratch::default();
    let report = discover(&tables, 1, &mut scratch, 330, pass::BUCKET_BYTES).unwrap();
    assert_eq!(scratch.held(), 0);
    assert_eq!(report["complete"], false);
    assert_eq!(
        report["dropped"],
        json!([{"member": 3, "columns": 2, "budget": "spill"}])
    );
    assert!(list(&report["pairs"]).iter().all(|p| !candidate(p)));
    assert_eq!(report["paths"], json!([]));
}

#[test]
fn refusals_match_version_two_for_selection() {
    let good = csv("a\nA");
    for (tables, child) in [(vec![good.clone(), good.clone()], 3), (vec![good], 1)] {
        assert!(whole(&tables, child).is_err());
        assert!(version_two(&tables, child).is_err());
    }
}
