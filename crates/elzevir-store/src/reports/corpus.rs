// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved reports of the acceptance corpus the Studio answers, written as an author
//! would write them (docs/specs/operations/report-acceptance-corpus.md).

use serde_json::{Value, json};

const CALL_NUMBER: &str = "call_number|instance.work.classification";
const AUTHOR: &str = "instance.work.primary_agent.heading";

fn columns(fields: &[&str]) -> Vec<Value> {
    (fields.iter())
        .map(|field| json!({ "field": field }))
        .collect()
}

/// Rows of `entity` between two answers to questions, smallest first.
fn between(entity: &str, field: &str, shown: &[&str]) -> Value {
    json!({
        "version": 2, "entity": entity,
        "questions": [{"name": "from"}, {"name": "to"}],
        "show": {"rows": {"columns": columns(shown), "order": [{"by": field}]}},
        "filter": {"all": [
            {"where": {"field": field, "is": {"at_least": {"question": "from"}}}},
            {"where": {"field": field, "is": {"at_most": {"question": "to"}}}}
        ]}
    })
}

/// Every Item, newest accession first.
pub(super) fn c_01() -> Value {
    let shown = [
        "instance.title",
        AUTHOR,
        "instance.isbn",
        "instance.content",
        "instance.carrier",
        CALL_NUMBER,
        "instance.place",
        "instance.publisher",
        "barcode",
        "home_branch.name",
        "acquired_on",
        "on_loan",
    ];
    json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": columns(&shown),
            "order": [{"by": "acquired_on", "descending": true}]
        }}
    })
}

/// Works in a range of record numbers.
pub(super) fn c_02() -> Value {
    between("work", "id", &["id", "title", "classification"])
}

/// Withdrawn Items.
pub(super) fn c_07() -> Value {
    let shown = [
        "instance.title",
        AUTHOR,
        "barcode",
        "call_number",
        "instance.content",
        "home_branch.name",
        "holding_branch.name",
        "location",
        "on_loan",
        "public_note",
        "staff_note",
        "acquired_on",
    ];
    json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": columns(&shown)}},
        "filter": {"where": {"field": "withdrawn", "is": "yes"}}
    })
}

/// Items with no barcode, by call number.
pub(super) fn c_13() -> Value {
    json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": columns(&["id", "instance.title", "call_number"]),
            "order": [{"by": "call_number"}]
        }},
        "filter": {"where": {"field": "barcode", "is": "missing"}}
    })
}

/// Items not seen since a day, or never seen.
pub(super) fn c_14() -> Value {
    json!({
        "version": 2, "entity": "item",
        "questions": [{"name": "since"}],
        "show": {"rows": {
            "columns": columns(&["barcode", "instance.title", "last_seen"]),
            "order": [{"by": "last_seen"}]
        }},
        "filter": {"any": [
            {"where": {"field": "last_seen", "is": "missing"}},
            {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}}
        ]}
    })
}

/// Every Item in full: what the Item, its Instance, and its Work say, whether it is on loan,
/// and how many times it was lent and renewed.
pub(super) fn c_17() -> Value {
    let item = [
        "id",
        "barcode",
        "inventory_number",
        CALL_NUMBER,
        "copy_number",
        "policy",
        "home_branch.name",
        "holding_branch.name",
        "location",
        "collection",
        "acquired_on",
        "last_seen",
        "price",
        "replacement_price",
        "lost_status",
        "lost_on",
        "damaged_status",
        "damaged_on",
        "withdrawn_status",
        "withdrawn_on",
        "not_for_loan_status",
        "restricted",
        "public_note",
        "staff_note",
        "on_loan",
        "loan_count",
    ];
    let record = [
        "instance.id",
        "instance.title",
        "instance.edition",
        "instance.place",
        "instance.publisher",
        "instance.publication_date",
        "instance.publication_year",
        "instance.extent",
        "instance.series",
        "instance.isbn",
        "instance.issn",
        "instance.content",
        "instance.carrier",
        "instance.work.id",
        "instance.work.title",
        AUTHOR,
        "instance.work.classification",
        "instance.work.classification_scheme",
        "instance.work.summary",
    ];
    let mut shown = columns(&[&item[..], &record].concat());
    shown.push(json!({
        "list": {"of": "loans"}, "read": {"measure": {"sum": "renewals"}}
    }));
    json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": shown}}
    })
}

/// Items in a range of call numbers, as the shelf orders them.
pub(super) fn c_21() -> Value {
    let shown = ["call_number", "instance.title", AUTHOR, "barcode"];
    between("item", "call_number", &shown)
}

/// What was published between two years.
pub(super) fn c_23() -> Value {
    let shown = [
        "publication_year",
        "title",
        "work.primary_agent.heading",
        "publisher",
    ];
    between("instance", "publication_year", &shown)
}

/// The loans overdue today, the longest first, with whom to ask and how.
pub(super) fn c_05() -> Value {
    let shown = [
        "days_overdue",
        "patron.name",
        "patron.card_number",
        "patron.phone|patron.mobile_number",
        "patron.email",
        "item.instance.title",
        "item.barcode",
        "item.call_number|item.instance.work.classification",
        "issued_on",
        "due_on",
    ];
    json!({
        "version": 2, "entity": "loan",
        "show": {"rows": {
            "columns": columns(&shown),
            "order": [{"by": "days_overdue", "descending": true}, {"by": "patron.name"}]
        }},
        "filter": {"where": {"field": "overdue", "is": "yes"}}
    })
}
