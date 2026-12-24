// SPDX-License-Identifier: GPL-3.0-or-later
#![no_main]

use std::collections::BTreeSet;

use elzevir_app::reports::compiler::{Access, Filled, Given, Query, compile};
use elzevir_app::reports::definition::{Answer, open};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};

fuzz_target!(|text: &str| {
    let Some(query) = compiled(text, false) else {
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
        assert_eq!(query.lines(0, 1).sql, changed.lines(2, 3).sql);
        assert_eq!(query.total().sql, changed.total().sql);
    }
});

fn compiled(text: &str, other: bool) -> Option<Query> {
    let report = open(text).ok()?;
    let answers: Vec<_> = report
        .questions()
        .map(|(_, asked)| {
            let count = if asked.several && other { 5 } else { 1 };
            vec![given(asked.answer, other); count]
        })
        .collect();
    let permissions = BTreeSet::from([
        Permission::Cataloguing,
        Permission::OperateDesk,
        Permission::SeePatrons,
        Permission::Holds,
        Permission::CirculationBackOffice,
        Permission::ReceiveIssues,
    ]);
    let access = Access {
        branches: &[],
        permissions: &permissions,
    };
    let day = if other { "2030-03-31" } else { "2026-02-01" };
    let filled = Filled {
        report: &report,
        answers: &answers,
        today: day.parse().expect("a day"),
    };
    Some(compile(filled, access).expect("a checked report compiles with its answers"))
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
