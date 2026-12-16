// SPDX-License-Identifier: GPL-3.0-or-later
//! Composite keys of three and four columns in one-pass key discovery, and
//! the tuple budget (ADR 0014, decision 6).
use elzevir_app::import::{
    evidence::keys::pass::{self, Limits},
    scratch::MemoryScratch,
};
use serde_json::{Value, json};

type Table = Vec<Vec<String>>;

fn table(header: &[&str], body: &[Vec<&str>]) -> Table {
    std::iter::once(header.iter().map(|h| (*h).to_owned()).collect())
        .chain(
            body.iter()
                .map(|row| row.iter().map(|v| (*v).to_owned()).collect()),
        )
        .collect()
}

fn inspect(tables: &[Table], limits: Limits) -> Result<Value, String> {
    let mut scratch = MemoryScratch::default();
    let inventory = pass::analyze_with(
        1,
        tables.len(),
        |n| {
            tables
                .get(n - 1)
                .map(|t| t.iter().cloned().map(Ok::<_, ()>))
                .ok_or(())
        },
        &mut scratch,
        u64::MAX,
        limits,
    )
    .map_err(|e| e.to_string())?;
    assert_eq!(scratch.held(), 0);
    serde_json::to_value(&inventory).map_err(|e| e.to_string())
}

fn pairs(report: &Value) -> Vec<Value> {
    report
        .get("pairs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The pair whose child and parent positions are these.
fn find(report: &Value, child: &[usize], parent: &[usize]) -> Option<Value> {
    let names = ["column", "second", "third", "fourth"];
    let at = |side: &Value, wanted: &[usize]| {
        names.iter().enumerate().all(|(n, name)| {
            side.get(name).and_then(Value::as_u64) == wanted.get(n).map(|p| *p as u64)
        })
    };
    pairs(report).into_iter().find(|p| {
        p.get("child").is_some_and(|c| at(c, child))
            && p.get("parent").is_some_and(|c| at(c, parent))
    })
}

fn tuples(report: &Value) -> usize {
    pairs(report)
        .iter()
        .filter(|p| p.get("child").and_then(|c| c.get("second")).is_some())
        .count()
}

/// Every combination of `x`/`y` in each of `width` columns, with a unique label.
fn combinations(width: u32) -> Vec<Vec<String>> {
    (0..2_u32.pow(width))
        .map(|n| {
            let mut row: Vec<String> = (0..width)
                .map(|bit| {
                    let letter = if n >> bit & 1 == 0 { 'x' } else { 'y' };
                    format!("{letter}{bit}")
                })
                .collect();
            row.push(format!("label {n}"));
            row
        })
        .collect()
}

/// A parent keyed by all `width` columns together, and a child that names
/// five of its keys twice each.
fn keyed(width: u32) -> [Table; 2] {
    let parent: Table = std::iter::once(
        (1..=width)
            .map(|c| format!("k{c}"))
            .chain(["label".to_owned()])
            .collect(),
    )
    .chain(combinations(width))
    .collect();
    let keys: Vec<Vec<String>> = combinations(width)
        .into_iter()
        .take(5)
        .map(|mut row| {
            row.pop();
            row
        })
        .collect();
    let child: Table = std::iter::once((1..=width).map(|c| format!("c{c}")).collect())
        .chain(keys.iter().chain(&keys).cloned())
        .collect();
    [child, parent]
}

#[test]
fn a_key_of_three_columns_is_a_candidate_when_no_two_identify_a_row() {
    let report = inspect(&keyed(3), Limits::default()).unwrap();
    assert_eq!(report["complete"], json!(true));
    let key = find(&report, &[1, 2, 3], &[1, 2, 3]).unwrap();
    assert_eq!(key["child"]["partial"], json!(0));
    assert_eq!(key["matched"], json!(10));
    assert_eq!(key["orphans"], json!(0));
    assert_eq!(key["cardinality"], json!("many_to_one"));
    assert_eq!(key["assessment"], json!("candidate"));
    // Each pair of columns names two parent rows.
    let two = find(&report, &[1, 2], &[1, 2]).unwrap();
    assert_eq!(two["multiple"], json!(10));
    assert_eq!(two["assessment"], json!("incompatible"));
    assert!(find(&report, &[1, 2, 3], &[1, 3, 2]).is_none());
}

#[test]
fn a_key_of_four_columns_is_found_and_none_longer() {
    let report = inspect(&keyed(4), Limits::default()).unwrap();
    let key = find(&report, &[1, 2, 3, 4], &[1, 2, 3, 4]).unwrap();
    assert_eq!(key["assessment"], json!("candidate"));
    let three = find(&report, &[1, 2, 3], &[1, 2, 3]).unwrap();
    assert_eq!(three["assessment"], json!("incompatible"));
    // Five components would need a fifth position.
    let widest = pairs(&report)
        .iter()
        .filter(|p| p["child"].get("fourth").is_some())
        .count();
    assert_eq!(widest, 1);
}

#[test]
fn a_tuple_grows_only_while_every_shorter_tuple_inside_holds() {
    // The last two parent columns already identify a row, while the first
    // column with either of them does not.
    let parent = table(
        &["k1", "k2", "k3"],
        &[
            vec!["x", "p", "m"],
            vec!["x", "p", "n"],
            vec!["x", "q", "m"],
            vec!["x", "q", "n"],
        ],
    );
    let child = table(
        &["a", "b", "c"],
        &[
            vec!["x", "p", "m"],
            vec!["x", "p", "m"],
            vec!["x", "q", "n"],
            vec!["x", "p", "n"],
        ],
    );
    let report = inspect(&[child, parent], Limits::default()).unwrap();
    assert_eq!(
        find(&report, &[2, 3], &[2, 3]).unwrap()["assessment"],
        json!("candidate")
    );
    assert_eq!(
        find(&report, &[1, 2], &[1, 2]).unwrap()["orphans"],
        json!(0)
    );
    assert!(find(&report, &[1, 2, 3], &[1, 2, 3]).is_none());
    assert!(
        pairs(&report)
            .iter()
            .all(|p| p["child"].get("third").is_none())
    );
}

#[test]
fn blank_components_make_the_tuple_blank_and_partial_counts_some_blank() {
    let [mut child, parent] = keyed(3);
    if let Some(row) = child.get_mut(1) {
        *row = vec![String::new(), " ".into(), String::new()];
    }
    if let Some(row) = child.get_mut(2) {
        *row = vec!["x0".into(), String::new(), "x2".into()];
    }
    let report = inspect(&[child, parent], Limits::default()).unwrap();
    let key = find(&report, &[1, 2, 3], &[1, 2, 3]).unwrap();
    assert_eq!(key["child"]["blank"], json!(2));
    assert_eq!(key["child"]["partial"], json!(1));
    assert_eq!(key["matched"], json!(8));
    // A blank child row is not a candidate key reference.
    assert_eq!(key["assessment"], json!("ambiguous"));
}

#[test]
fn the_pair_budget_leaves_out_the_tuples_and_keeps_the_single_columns() {
    // Nine columns of the same few values: 81 single pairs, 2,592 tuples.
    let values = ["A", "B", "C", "A"];
    let row = |n: usize| -> Vec<&str> { values.iter().copied().cycle().skip(n).take(9).collect() };
    let header: Vec<String> = (1..=9).map(|c| format!("h{c}")).collect();
    let header: Vec<&str> = header.iter().map(String::as_str).collect();
    let body: Vec<Vec<&str>> = (0..4).map(row).collect();
    let report = inspect(
        &[table(&header, &body), table(&header, &body)],
        Limits::default(),
    )
    .unwrap();
    assert_eq!(report["complete"], json!(false));
    assert_eq!(
        report["dropped"],
        json!([{ "member": 2, "columns": 9, "budget": "tuples" }])
    );
    assert_eq!(pairs(&report).len(), 81);
    assert_eq!(tuples(&report), 0);
}

#[test]
fn the_memory_budget_keeps_the_peers_that_fit_and_drops_the_rest() {
    let [child, parent] = keyed(3);
    // The child's three columns take 120 bytes and the parent's 96.
    let tables = [child, parent.clone(), parent];
    let report = inspect(
        &tables,
        Limits {
            tuple_bytes: 216,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(report["complete"], json!(false));
    assert_eq!(
        report["dropped"],
        json!([{ "member": 3, "columns": 3, "budget": "tuples" }])
    );
    let key = find(&report, &[1, 2, 3], &[1, 2, 3]).unwrap();
    assert_eq!(key["parent"]["member"], json!(2));
    // An incomplete result has no candidate.
    assert_eq!(key["assessment"], json!("ambiguous"));
    assert!(
        pairs(&report)
            .iter()
            .filter(|p| p["parent"]["member"] == json!(3))
            .all(|p| p["child"].get("second").is_none())
    );
}

#[test]
fn the_visit_budget_drops_a_peer_whole_and_every_later_one() {
    let [child, parent] = keyed(3);
    let tables = [child, parent.clone(), parent];
    // One comparison visits 10 child and 8 parent rows.
    let report = inspect(
        &tables,
        Limits {
            tuple_visits: 18,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(
        report["dropped"],
        json!([
            { "member": 2, "columns": 3, "budget": "tuples" },
            { "member": 3, "columns": 3, "budget": "tuples" },
        ])
    );
    assert_eq!(tuples(&report), 0);
    assert_eq!(pairs(&report).len(), 2 * 3 * 4);
}
