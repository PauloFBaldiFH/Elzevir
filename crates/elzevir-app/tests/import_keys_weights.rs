// SPDX-License-Identifier: GPL-3.0-or-later
//! Overlap weighted by value frequency replaces the integer veto in version 3
//! (definition `keys-1`, ADR 0014 decision 6; `keys-2` adds the coverage
//! tie-break of ADR 0037 and keeps these weights).
use elzevir_app::import::{
    evidence::keys::{self, pass},
    scratch::MemoryScratch,
};
use serde_json::{Value, json};

type Table = Vec<Vec<String>>;

fn csv(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn open(
    tables: &[Table],
) -> impl FnMut(usize) -> Result<std::vec::IntoIter<Result<Vec<String>, ()>>, ()> + '_ {
    |n| {
        tables
            .get(n - 1)
            .map(|t| t.iter().cloned().map(Ok).collect::<Vec<_>>().into_iter())
            .ok_or(())
    }
}

fn version_three(tables: &[Table]) -> Result<Value, String> {
    let mut scratch = MemoryScratch::default();
    let inventory = pass::analyze(1, tables.len(), open(tables), &mut scratch, u64::MAX)
        .map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn version_one(tables: &[Table]) -> Result<Value, String> {
    let inventory = keys::analyze(1, tables.len(), open(tables)).map_err(|e| e.to_string())?;
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

/// The pair from child column 1 to the given parent member and column.
fn link(report: &Value, member: u64, column: u64) -> Value {
    report
        .get("pairs")
        .and_then(Value::as_array)
        .and_then(|pairs| {
            pairs
                .iter()
                .find(|p| {
                    p.pointer("/child/column") == Some(&json!(1))
                        && p.pointer("/child/second").is_none()
                        && p.pointer("/parent/member") == Some(&json!(member))
                        && p.pointer("/parent/column") == Some(&json!(column))
                })
                .cloned()
        })
        .unwrap_or(Value::Null)
}

#[test]
fn rare_numeric_identifiers_become_a_candidate() {
    // Items name their record by number; other columns hold small counts.
    let items = csv("record,copies\n1001,1\n1002,2\n1001,1\n1003,1\n1002,3\n1004,2");
    let records = csv("id,title,pages\n1001,Alpha,1\n1002,Beta,2\n1003,Gamma,3\n1004,Delta,1");
    let tables = [items, records];
    let three = version_three(&tables).unwrap();
    assert_eq!(three["weights"], "keys-2");
    let pair = link(&three, 2, 1);
    assert_eq!(pair["child"]["numeric_only"], true);
    // Each record number is held by these two columns alone: 14 other
    // cells give log2(16) = 400 centibits a value.
    assert_eq!(pair["weight"], 4 * 400);
    assert_eq!(pair["assessment"], "candidate");
    assert_eq!(
        link(&version_one(&tables).unwrap(), 2, 1)["assessment"],
        "ambiguous"
    );
}

#[test]
fn letters_repeated_across_the_set_stay_ambiguous() {
    // No other column holds all three letters, so nothing competes, but
    // each letter fills a third of the other cells.
    let child = csv("a\nA\nB\nC\nA");
    let parent = csv("p\nA\nB\nC");
    let others = csv("h1,h2,h3\nA,B,A\nB,C,C\nA,B,A\nB,C,C");
    let tables = [child, parent, others];
    let three = version_three(&tables).unwrap();
    let pair = link(&three, 2, 1);
    assert_eq!(pair["competing"], false);
    // 12 other cells, 4 holding each letter: log2(14 / 5) = 148 a letter.
    assert_eq!(pair["weight"], 3 * 148);
    assert_eq!(pair["assessment"], "ambiguous");
    assert_eq!(
        link(&version_one(&tables).unwrap(), 2, 1)["assessment"],
        "candidate"
    );
}

#[test]
fn a_tuple_weighs_the_sum_of_its_components() {
    let child = csv("a,b\nx,p\nx,q\ny,p\nx,p");
    let parent = csv("k1,k2,label\nx,p,one\nx,q,two\ny,p,three\ny,q,four");
    let three = version_three(&[child, parent]).unwrap();
    let pairs = three["pairs"].as_array().unwrap();
    let weight = |child: &[u64], parent: &[u64]| {
        pairs
            .iter()
            .find(|p| {
                let positions = |side: &str| -> Vec<u64> {
                    ["column", "second"]
                        .iter()
                        .filter_map(|name| p.get(side)?.get(name)?.as_u64())
                        .collect()
                };
                positions("child") == child && positions("parent") == parent
            })
            .and_then(|p| p.get("weight")?.as_u64())
            .unwrap()
    };
    assert_eq!(
        weight(&[1, 2], &[1, 2]),
        weight(&[1], &[1]) + weight(&[2], &[2])
    );
}

#[test]
fn versions_one_and_two_report_no_weight() {
    let tables = [csv("a\nA\nB\nC\nA"), csv("p\nA\nB\nC")];
    let one = version_one(&tables).unwrap();
    assert!(one.get("weights").is_none());
    assert!(link(&one, 2, 1).get("weight").is_none());
}
