// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved reports of the acceptance corpus about loans and patrons, written as an author
//! would write them (docs/specs/operations/report-acceptance-corpus.md).

use elzevir_app::loans::MovementKind;
use serde_json::{Value, json};

const TITLE: &str = "item.instance.title";
const AUTHOR: &str = "item.instance.work.primary_agent.heading";
const WORK: &str = "item.instance.work.id";

fn columns(fields: &[&str]) -> Vec<Value> {
    (fields.iter())
        .map(|field| json!({ "field": field }))
        .collect()
}

fn is(field: &str, is: impl Into<Value>) -> Value {
    json!({"where": {"field": field, "is": is.into()}})
}

/// Loans that pass a filter, the latest first by a field.
fn loans(shown: &[&str], latest: &str, filter: &Value) -> Value {
    json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {
            "columns": columns(shown),
            "order": [{"by": latest, "descending": true}]
        }},
        "filter": filter
    })
}

/// How many loans that pass a filter are of each group, the most first.
fn ranking(groups: &[&str], filter: &Value, limit: Option<u32>) -> Value {
    let mut body = json!({
        "version": 2, "entity": "loan",
        "show": {"summary": {
            "groups": columns(groups),
            "measures": [{"of": {"count": "id"}}],
            "order": [{"by": {"measure": {"count": "id"}}, "descending": true}]
        }},
        "filter": filter
    });
    if let Some(limit) = limit {
        body["limit"] = limit.into();
    }
    body
}

/// Open loans, the newest first, with one additional field of the patron.
pub(super) fn c_03(additional_field: i64) -> Value {
    let shown = [
        "patron.name",
        "patron.card_number",
        "patron.phone",
        "issued_on",
        "due_on",
        TITLE,
        "item.barcode",
        "item.instance.content",
        "item.withdrawn_status",
    ];
    let mut body = loans(&shown, "issued_at", &is("open", "yes"));
    let named = is("field", json!({"equal": {"number": additional_field}}));
    if let Some(columns) = body["show"]["rows"]["columns"].as_array_mut() {
        columns.insert(
            3,
            json!({
                "list": {"of": "patron.additional_fields", "where": named},
                "read": {"joined": "value"}
            }),
        );
    }
    body
}

/// Patrons by the day they were enrolled.
pub(super) fn c_04() -> Value {
    let shown = [
        "enrolled_on",
        "name",
        "category",
        "email",
        "phone",
        "card_number",
    ];
    json!({
        "version": 2, "entity": "patron",
        "show": {"rows": {"columns": columns(&shown), "order": [{"by": "enrolled_on"}]}},
        "filter": is("anonymized", "no")
    })
}

/// Every title that was lent and came back, by how many times.
pub(super) fn c_08() -> Value {
    let returned = json!({"all": [is("open", "no"), is(WORK, "present")]});
    ranking(&[WORK, TITLE], &returned, None)
}

/// Returned loans, the latest return first.
pub(super) fn c_09() -> Value {
    let shown = [
        "returned_at",
        TITLE,
        AUTHOR,
        "item.barcode",
        "patron.card_number",
        "patron.name",
    ];
    loans(&shown, "returned_at", &is("open", "no"))
}

/// The 200 latest renewals.
pub(super) fn c_10() -> Value {
    let shown = [
        "happened_at",
        TITLE,
        "item.barcode",
        "patron.card_number",
        "patron.name",
    ];
    let mut body = loans(
        &shown,
        "happened_at",
        &is(
            "kind",
            json!({"equal": {"number": MovementKind::Renewal.code()}}),
        ),
    );
    body["entity"] = "movement".into();
    body["limit"] = 200.into();
    body
}

/// Every loan, whether it came back or not.
pub(super) fn c_11() -> Value {
    let shown = [
        "patron.name",
        TITLE,
        AUTHOR,
        "item.barcode",
        "issued_on",
        "due_on",
        "returned_on",
        "branch.name",
        "item.home_branch.name",
        "days_overdue",
        "open",
    ];
    let mut body = loans(&shown, "issued_at", &Value::Null);
    if let Some(body) = body.as_object_mut() {
        body.remove("filter");
    }
    body
}

/// The 10 patrons with the most returned loans.
pub(super) fn c_12() -> Value {
    let known = json!({"all": [is("open", "no"), is("patron.id", "present")]});
    ranking(&["patron.id", "patron.name"], &known, Some(10))
}

/// Checkouts of each day of a period, from Monday to Friday.
pub(super) fn c_19() -> Value {
    let days: Vec<_> = (1..=5).map(|day| json!({"number": day})).collect();
    json!({
        "version": 2, "entity": "loan",
        "questions": [{"name": "from"}, {"name": "to"}],
        "show": {"summary": {
            "groups": columns(&["issued_on", "issued_on.weekday"]),
            "measures": [{"of": {"count": "id"}}]
        }},
        "filter": {"all": [
            is("issued_on", json!({"at_least": {"question": "from"}})),
            is("issued_on", json!({"at_most": {"question": "to"}})),
            is("issued_on.weekday", json!({"one_of": days}))
        ]}
    })
}

/// The 20 titles with the most open loans.
pub(super) fn c_20() -> Value {
    ranking(&[WORK, TITLE], &is("open", "yes"), Some(20))
}

/// The 50 titles with the most open loans, with their author.
pub(super) fn c_26() -> Value {
    ranking(&[WORK, TITLE, AUTHOR], &is("open", "yes"), Some(50))
}

const WITH_WHOM: [&str; 5] = [
    "patron.name",
    "patron.card_number",
    TITLE,
    "item.barcode",
    "issued_at",
];

/// Loans due today.
pub(super) fn c_25() -> Value {
    let today = json!({"all": [is("open", "yes"), is("due_on", json!({"equal": {"today": 0}}))]});
    loans(&WITH_WHOM, "issued_at", &today)
}

/// Checkouts made today, back already or not.
pub(super) fn c_27() -> Value {
    let today = is("issued_on", json!({"equal": {"today": 0}}));
    loans(&WITH_WHOM, "issued_at", &today)
}

/// Checkouts made today of the material chosen when it runs.
pub(super) fn c_28() -> Value {
    let today = json!({"all": [
        is("issued_on", json!({"equal": {"today": 0}})),
        is("item.instance.content", json!({"equal": {"question": "material"}}))
    ]});
    let mut body = loans(&WITH_WHOM, "issued_at", &today);
    body["questions"] = json!([{"name": "material"}]);
    body
}
