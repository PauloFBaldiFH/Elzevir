// SPDX-License-Identifier: GPL-3.0-or-later
//! The coverage tie-break between competing parents (definition `keys-2`,
//! ADR 0037, rule 1): a many-to-one child that uses nearly every code of a
//! small table, and few codes of the other tables that number from 1, no
//! longer competes for that table.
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

/// A header and one row per value of `values`, each in a single column.
fn column(header: &str, values: impl IntoIterator<Item = u64>) -> Table {
    let mut text = header.to_owned();
    for value in values {
        text.push('\n');
        text.push_str(&value.to_string());
    }
    csv(&text)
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

/// The pair from child column 1 to the first column of `member`.
fn link(report: &Value, member: u64) -> Value {
    report["pairs"]
        .as_array()
        .and_then(|pairs| {
            pairs
                .iter()
                .find(|p| {
                    p.pointer("/child/column") == Some(&json!(1))
                        && p.pointer("/child/second").is_none()
                        && p.pointer("/parent/member") == Some(&json!(member))
                        && p.pointer("/parent/column") == Some(&json!(1))
                })
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// Copies name their branch: each of `codes` branch codes, `repeat` times.
fn copies(codes: u64, repeat: u64) -> Table {
    column("branch", (0..codes * repeat).map(|n| n % codes + 1))
}

#[test]
fn a_child_using_every_code_of_a_small_table_wins_over_long_numberings() {
    let tables = [copies(4, 5), column("code", 1..=4), column("fine", 1..=260)];
    let three = version_three(&tables).unwrap();
    assert_eq!(three["weights"], "keys-2");
    let branches = link(&three, 2);
    assert_eq!(branches["competing"], false);
    assert_eq!(
        branches["share"],
        json!({"used": 4, "distinct": 4, "runner_up_used": 4, "runner_up_distinct": 260})
    );
    // Freed from the competition, the other rules decide: here the codes
    // weigh enough and repeat, so the reference is a candidate.
    assert_eq!(branches["assessment"], "candidate");
    let fines = link(&three, 3);
    assert_eq!(fines["competing"], true);
    assert!(fines.get("share").is_none());
    assert_eq!(fines["assessment"], "ambiguous");
    // Versions 1 and 2 keep their rules: both parents compete.
    let one = version_one(&tables).unwrap();
    assert_eq!(link(&one, 2)["competing"], true);
    assert!(link(&one, 2).get("share").is_none());
}

#[test]
fn no_tie_break_below_the_share_or_without_the_margin() {
    // 3 of 4 codes is 75%, below 90%.
    let partial = [copies(3, 5), column("code", 1..=4), column("fine", 1..=260)];
    let three = version_three(&partial).unwrap();
    assert_eq!(link(&three, 2)["competing"], true);
    assert!(link(&three, 2).get("share").is_none());
    // The other parent uses 4 of 7 codes, more than half of 100%.
    let close = [copies(4, 5), column("code", 1..=4), column("unit", 1..=7)];
    let three = version_three(&close).unwrap();
    assert_eq!(link(&three, 2)["competing"], true);
    assert_eq!(link(&three, 3)["competing"], true);
    // A column with repeated codes is no parent, whatever it covers.
    let repeated = [
        copies(4, 5),
        column("code", 1..=4),
        copies(4, 3),
        column("fine", 1..=260),
    ];
    let three = version_three(&repeated).unwrap();
    assert_eq!(link(&three, 3)["assessment"], "incompatible");
    assert_eq!(link(&three, 2)["competing"], false);
    assert_eq!(link(&three, 2)["share"]["runner_up_distinct"], 260);
    // Exactly half: 4 of 8 codes is 50% against 100%, so the margin holds.
    let half = [copies(4, 5), column("code", 1..=4), column("unit", 1..=8)];
    let three = version_three(&half).unwrap();
    assert_eq!(link(&three, 2)["competing"], false);
}

#[test]
fn one_to_one_children_and_a_single_parent_are_untouched() {
    // Every child value used once: no tie-break, whatever the shares.
    let once = [
        column("branch", 1..=4),
        column("code", 1..=4),
        column("fine", 1..=260),
    ];
    let three = version_three(&once).unwrap();
    assert_eq!(link(&three, 2)["competing"], true);
    assert!(link(&three, 2).get("share").is_none());
    // One parent only: nothing competes, nothing is reported.
    let alone = [copies(4, 5), column("code", 1..=4)];
    let three = version_three(&alone).unwrap();
    assert_eq!(link(&three, 2)["competing"], false);
    assert!(link(&three, 2).get("share").is_none());
}
