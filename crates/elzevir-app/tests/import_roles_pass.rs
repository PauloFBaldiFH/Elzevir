// SPDX-License-Identifier: GPL-3.0-or-later
//! Junction evidence in one pass (version 2 of the junction rules) answers
//! as version 1 wherever both engines name the same candidates.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "helpers read fixed fixtures and generated reports"
)]
use elzevir_app::import::{
    evidence::keys::roles,
    scratch::{MemoryScratch, Scratch},
};
use proptest::prelude::*;
use serde_json::{Value, json};

type Table = Vec<Vec<String>>;

fn open(
    tables: &[Table],
) -> impl FnMut(usize) -> Result<std::vec::IntoIter<Result<Vec<String>, ()>>, ()> + '_ {
    |n| {
        let table = tables.get(n - 1).ok_or(())?;
        Ok(table
            .iter()
            .cloned()
            .map(Ok)
            .collect::<Vec<_>>()
            .into_iter())
    }
}

fn one_pass(tables: &[Table], child: usize, scratch: &mut impl Scratch) -> Result<Value, String> {
    let report = roles::inspect_with(child, tables.len(), open(tables), scratch, u64::MAX)
        .map_err(|e| e.to_string())?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

fn version_one(tables: &[Table], child: usize) -> Result<Value, String> {
    let report = roles::inspect(child, tables.len(), open(tables)).map_err(|e| e.to_string())?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

fn candidates(report: &Value) -> Vec<Value> {
    report["pairs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["assessment"] == "candidate")
        .map(|p| json!([p["child"], p["parent"]]))
        .collect()
}

/// A junction named by its two comparisons, not by positions in `pairs`.
fn junctions(report: &Value) -> Vec<Value> {
    let pairs = report["pairs"].as_array().cloned().unwrap_or_default();
    let at = |n: &Value| {
        let pair = &pairs[usize::try_from(n.as_u64().unwrap()).unwrap() - 1];
        json!([pair["child"], pair["parent"]])
    };
    report["junctions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|j| {
            let mut j = j.clone();
            let [a, b] = [at(&j["comparisons"][0]), at(&j["comparisons"][1])];
            j["comparisons"] = json!([a, b]);
            j
        })
        .collect()
}

/// A junction table between two tables of rare identifiers, with repeated
/// associations, plus a random peer.
fn junction_set() -> impl Strategy<Value = (Vec<Table>, usize)> {
    let ids = |prefix: &'static str, n: usize| -> Vec<String> {
        (1..=n).map(|i| format!("{prefix}-{i}")).collect()
    };
    let peer = prop::collection::vec(prop::sample::select(vec!["", "A", "w-1", "rec-1"]), 0..6);
    (3usize..=6, 3usize..=6, 2usize..=14, peer).prop_flat_map(move |(left, right, rows, peer)| {
        let (lefts, rights) = (ids("w", left), ids("a", right));
        (
            prop::collection::vec(
                (
                    prop::sample::select(lefts.clone()),
                    prop::sample::select(rights.clone()),
                ),
                rows,
            ),
            Just((lefts, rights, peer)),
        )
            .prop_map(|(links, (lefts, rights, peer))| {
                let one = |name: &str, values: Vec<String>| -> Table {
                    std::iter::once(vec![name.to_owned()])
                        .chain(values.into_iter().map(|v| vec![v]))
                        .collect()
                };
                let mut junction = vec![vec!["w".to_owned(), "a".to_owned()]];
                junction.extend(links.into_iter().map(|(l, r)| vec![l, r]));
                let peer = one("p", peer.into_iter().map(str::to_owned).collect());
                (
                    vec![one("work", lefts), junction, one("agent", rights), peer],
                    2,
                )
            })
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn junctions_match_version_one_where_the_candidates_agree((tables, child) in junction_set()) {
        let earlier = version_one(&tables, child);
        prop_assume!(earlier.is_ok());
        let earlier = earlier.unwrap();
        let mut scratch = MemoryScratch::default();
        let report = one_pass(&tables, child, &mut scratch).unwrap();
        prop_assert_eq!(scratch.held(), 0);
        prop_assert_eq!(&report["version"], &json!(2));
        prop_assert_eq!(&report["complete"], &json!(true));
        prop_assert_eq!(&report["members"], &earlier["members"]);
        prop_assume!(candidates(&report) == candidates(&earlier));
        prop_assert_eq!(junctions(&report), junctions(&earlier));
    }
}

fn csv(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn fixture() -> Vec<Table> {
    vec![
        csv("work\nw-1\nw-2\nw-3"),
        csv("w,a\nw-1,a-1\nw-2,a-1\nw-1,a-2\nw-3,a-3\nw-1,a-1\nw-2,a-3"),
        csv("agent\na-1\na-2\na-3"),
    ]
}

#[test]
fn associations_are_counted_exactly_through_scratch_buckets() {
    let tables = fixture();
    let mut scratch = MemoryScratch::default();
    let report = one_pass(&tables, 2, &mut scratch).unwrap();
    assert_eq!(scratch.held(), 0);
    let junction = &report["junctions"][0];
    assert_eq!(junction["distinct"], 5);
    assert_eq!(junction["repeated"], 1);
    assert_eq!(junction["first_repeat"], 6);
    assert_eq!(junction["assessment"], "ambiguous");
    assert_eq!(junction["issues"], json!(["repeated"]));
    assert_eq!(
        junctions(&report),
        junctions(&version_one(&tables, 2).unwrap())
    );
}

#[test]
fn an_incomplete_analysis_has_no_junction() {
    let tables = fixture();
    let mut scratch = MemoryScratch::default();
    let report = roles::inspect_with(2, 3, open(&tables), &mut scratch, 200).unwrap();
    let report = serde_json::to_value(report).unwrap();
    assert_eq!(scratch.held(), 0);
    assert_eq!(report["complete"], false);
    assert_eq!(report["junctions"], json!([]));
}
