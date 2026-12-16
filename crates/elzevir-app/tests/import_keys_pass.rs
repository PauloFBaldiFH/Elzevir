// SPDX-License-Identifier: GPL-3.0-or-later
//! The one-pass engine answers exactly as the pairwise engine (ADR 0014).
use elzevir_app::import::{
    evidence::keys::{self, Error, pass},
    scratch::{MemoryScratch, Scratch},
};
use proptest::prelude::*;
use std::io;

type Table = Vec<Vec<String>>;

fn rows(table: &Table) -> impl Iterator<Item = Result<Vec<String>, ()>> + '_ {
    table.iter().cloned().map(Ok)
}

fn pairwise(tables: &[Table], child: usize) -> Result<String, String> {
    let inventory = keys::analyze(child, tables.len(), |n| {
        tables.get(n - 1).map(rows).ok_or(())
    })
    .map_err(|e| e.to_string())?;
    serde_json::to_string(&inventory).map_err(|e| e.to_string())
}

fn one_pass(tables: &[Table], child: usize, scratch: &mut impl Scratch) -> Result<String, String> {
    let inventory = pass::analyze(
        child,
        tables.len(),
        |n| tables.get(n - 1).map(rows).ok_or(()),
        scratch,
        u64::MAX,
    )
    .map_err(|e| e.to_string())?;
    serde_json::to_string(&inventory).map_err(|e| e.to_string())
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
    prop::collection::vec((1usize..=3).prop_flat_map(|width| table(width, 9)), 2..=4).prop_flat_map(
        |tables| {
            let members = tables.len();
            (Just(tables), 1..=members)
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn one_pass_matches_the_pairwise_engine((tables, child) in source_set()) {
        let mut scratch = MemoryScratch::default();
        let expected = pairwise(&tables, child);
        prop_assert!(expected.is_ok());
        prop_assert_eq!(one_pass(&tables, child, &mut scratch), expected);
        prop_assert_eq!(scratch.held(), 0);
    }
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
    assert_eq!(Ok(report.clone()), pairwise(&tables, 2));
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    let link = &report["pairs"][1];
    assert_eq!(link["matched"], 4);
    assert_eq!(link["first_match"], serde_json::json!([2, 3]));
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

#[test]
fn the_spill_limit_and_the_pair_budget_refuse() {
    let tables = [csv("a\nA\nB"), csv("b\nB")];
    let mut scratch = MemoryScratch::default();
    let error = pass::analyze(
        1,
        2,
        |n| tables.get(n - 1).map(rows).ok_or(()),
        &mut scratch,
        16,
    );
    assert!(matches!(error, Err(Error::Budget)));

    let wide = vec![(1..=64).map(|c| c.to_string()).collect::<Vec<_>>()];
    let tables = [wide.clone(), wide];
    let error = pass::analyze(
        1,
        2,
        |n| tables.get(n - 1).map(rows).ok_or(()),
        &mut MemoryScratch::default(),
        u64::MAX,
    );
    assert!(matches!(error, Err(Error::Budget)));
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
