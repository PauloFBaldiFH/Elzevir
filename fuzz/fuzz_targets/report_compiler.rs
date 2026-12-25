// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]
//! Start it with reports the editor makes, one a file, which is where every block is:
//! `jq -c '.[].definition' e2e/report-definitions.json | split -l 1 -a 4 - fuzz/corpus/report_compiler/`

use std::collections::BTreeSet;

use elzevir_app::reports::compiler::{
    Access, Bound, CompileError, Filled, Given, Query, compile, compile_across, compile_traced,
};
use elzevir_app::reports::definition::{Answer, open};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};

fuzz_target!(|text: &str| {
    let Some(made) = compiled(text, false) else {
        return;
    };
    // The same report with every value, heading, and answer changed is the same statement.
    let Ok(mut body) = serde_json::from_str::<Value>(text) else {
        return;
    };
    if body.get("entity").is_none() {
        return;
    }
    change(&mut body);
    // Changing the values can only make the text too long.
    if let Some(changed) = compiled(&body.to_string(), true) {
        assert_eq!(made.len(), changed.len());
        for (query, changed) in made.iter().zip(&changed) {
            assert_eq!(query.lines(0, 1).sql, changed.lines(2, 3).sql);
            assert_eq!(query.total().sql, changed.total().sql);
            let heads = |query: &Query| query.across().map(|across| across.heads.sql.clone());
            assert_eq!(heads(query), heads(changed));
        }
    }
});

/// The report as it is read, as it is kept, and, when the values of a field are columns, with
/// some of those.
fn compiled(text: &str, other: bool) -> Option<Vec<Query>> {
    let report = open(text).ok()?;
    let answers: Vec<_> = report
        .questions()
        .map(|(_, asked)| {
            let count = if asked.several && other { 5 } else { 1 };
            vec![given(asked.answer, other); count]
        })
        .collect();
    let day = if other { "2030-03-31" } else { "2026-02-01" };
    let filled = Filled {
        report: &report,
        answers: &answers,
        today: day.parse().expect("a day"),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let (all, none) = (BTreeSet::from(Permission::ALL), BTreeSet::new());
    let access = |permissions| Access {
        branches: &[],
        permissions,
        funds: &[],
    };
    // Every report an account permitted nothing can read says nothing of a patron.
    match compile(filled, access(&none)) {
        Ok(query) => assert!(query.personal().is_empty()),
        Err(CompileError::Closed { .. } | CompileError::Forbidden { .. }) => {}
        Err(error) => panic!("neither read nor closed: {error}"),
    }
    let checked = "a checked report compiles with its answers";
    let read = compile(filled, access(&all)).expect(checked);
    let heads: Vec<_> = match (read.across(), other) {
        (None, _) => Vec::new(),
        (Some(_), false) => vec![None, Some(Bound::Integer(1)), Some(Bound::Integer(2))],
        (Some(_), true) => vec![
            None,
            Some(Bound::Text("'; --".to_owned())),
            Some(Bound::Integer(i64::MIN)),
        ],
    };
    let across = compile_across(filled, access(&all), &heads).expect(checked);
    let kept = compile_traced(filled, access(&all), &heads).expect(checked);
    // What is kept has the same columns, and says whose personal fields it read.
    assert_eq!(across.width(), kept.width());
    assert_eq!(read.personal(), kept.personal());
    let patrons = kept.patrons();
    assert!(kept.personal().is_empty() || patrons.columns > 0 || patrons.anyone);
    Some(vec![read, across, kept])
}

fn given(answer: Answer, other: bool) -> Given {
    let number = if other { i64::MIN } else { 1 };
    match answer {
        Answer::Text => Given::Text(if other { "'; --" } else { "text" }.to_owned()),
        Answer::Number => Given::Number(number),
        Answer::Day => Given::Day("2024-02-29".parse().unwrap()),
        Answer::Amount => Given::Amount(Money(number)),
    }
}

fn change(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                match (name.as_str(), &value) {
                    ("text" | "title", Value::String(_)) => *value = json!("'?9"),
                    ("day", Value::String(_)) => *value = json!("1999-12-31"),
                    ("number" | "amount", Value::Number(_)) => *value = json!(7),
                    _ => change(value),
                }
            }
        }
        Value::Array(values) => values.iter_mut().for_each(change),
        _ => {}
    }
}
