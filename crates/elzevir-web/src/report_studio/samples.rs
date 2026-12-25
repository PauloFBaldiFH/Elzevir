// SPDX-License-Identifier: GPL-3.0-or-later
//! The definitions the browser test of the block editor opens and reads back
//! (docs/specs/operations/reports.md, "Blocks of a report", item 11): written here, where the
//! check can say each of them is a report, and read there from a file.

use elzevir_app::reports;
use elzevir_app::reports::definition::Definition;
use elzevir_app::reports::ready::READY;
use serde_json::{Value, json};

#[path = "../../../elzevir-app/src/reports/compiler/any_report.rs"]
mod any_report;

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../e2e/report-definitions.json"
);
/// Reports drawn from the model.
const DRAWN: u16 = 60;

/// What the editor writes for this report, which is what the library keeps.
fn canonical(body: Value) -> Value {
    let definition: Definition = serde_json::from_value(body).unwrap();
    definition.clone().check().unwrap();
    serde_json::to_value(definition).unwrap()
}

fn columns(fields: &[&str]) -> Value {
    fields
        .iter()
        .map(|field| json!({ "field": field }))
        .collect()
}

/// The entries of the acceptance corpus that phases R1 and R2 deliver, without the columns
/// that wait for loans.
fn corpus() -> Vec<(&'static str, Value)> {
    let range = |field: &str| {
        json!({"all": [
            {"where": {"field": field, "is": {"at_least": {"question": "from"}}}},
            {"where": {"field": field, "is": {"at_most": {"question": "to"}}}}
        ]})
    };
    let ends = json!([{"name": "from", "title": "From"}, {"name": "to", "title": "To"}]);
    let isbn = json!({"some": {"of": "instance.identifiers", "where": {"all": [
        {"where": {"field": "class", "is": {"equal": {"number": 0}}}},
        {"where": {"field": "value", "is": {"starts_with": {"text": "978"}}}}
    ]}}});
    vec![
        (
            "C-01",
            json!({"version": 2, "entity": "item", "show": {"rows": {
                "columns": [
                    {"field": "instance.work.title", "title": "Título"},
                    {"field": "instance.work.primary_agent.heading"},
                    {"field": "policy"},
                    {"field": "call_number|instance.work.classification", "title": "Shelf"},
                    {"field": "instance.place"}, {"field": "instance.publisher"},
                    {"field": "barcode"}, {"field": "home_branch.name"}, {"field": "acquired_on"}
                ],
                "order": [{"by": "acquired_on", "descending": true}]
            }}, "filter": isbn}),
        ),
        (
            "C-02",
            json!({"version": 2, "entity": "work", "questions": ends,
                "show": {"rows": {"columns": columns(&["id", "title", "classification"])}},
                "filter": {"some": {"of": "instances", "where": {"some": {"of": "items", "where":
                    {"not": range("instance.publication_year")}}}}}}),
        ),
        (
            "C-07",
            json!({"version": 2, "entity": "item",
                "show": {"rows": {"columns": columns(&["instance.title", "barcode",
                    "home_branch.name", "holding_branch.name", "location", "last_seen"])}},
                "filter": {"where": {"field": "withdrawn", "is": "yes"}}}),
        ),
        (
            "C-13",
            json!({"version": 2, "entity": "item",
                "show": {"rows": {"columns": columns(&["id", "call_number"]),
                    "order": [{"by": "call_number"}]}},
                "filter": {"where": {"field": "barcode", "is": "missing"}}}),
        ),
        (
            "C-14",
            json!({"version": 2, "entity": "item", "questions": [{"name": "since"}],
            "show": {"rows": {"columns": columns(&["barcode", "last_seen"])}},
            "filter": {"any": [
                {"where": {"field": "last_seen", "is": "missing"}},
                {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}}
            ]}}),
        ),
        (
            "C-17",
            json!({"version": 2, "entity": "item", "show": {"rows": {"columns":
                (reports::model::EntityId::Item.entity().fields.iter())
                    .map(|field| json!({"field": field.name}))
                    .collect::<Value>()}}}),
        ),
        (
            "C-21",
            json!({"version": 2, "entity": "item", "questions": ends,
                "show": {"rows": {"columns": columns(&["call_number", "instance.title",
                    "instance.work.primary_agent.heading", "barcode"]),
                    "order": [{"by": "call_number"}]}},
                "filter": range("call_number")}),
        ),
        (
            "C-23",
            json!({"version": 2, "entity": "instance", "questions": ends,
                "show": {"rows": {"columns": columns(&["work.title", "publication_date"])}},
                "filter": range("publication_year")}),
        ),
        (
            "C-16",
            json!({"version": 2, "entity": "contribution", "show": {"summary": {
                "groups": columns(&["agent.heading"]),
                "measures": [{"of": {"distinct": "work.id"}, "title": "Titles"}]}}}),
        ),
        (
            "C-24",
            json!({"version": 2, "entity": "instance", "show": {"summary": {
                "groups": columns(&["publisher"]),
                "measures": [{"of": {"distinct": "work.id"}}]}},
                "filter": {"where": {"field": "publisher", "is": "present"}}, "limit": 50}),
        ),
    ]
}

/// What neither the corpus nor chance is sure to have.
fn odd() -> Value {
    let test = |field: &str, is: Value| json!({"where": {"field": field, "is": is}});
    json!({"version": 2, "entity": "item",
        "questions": [{"name": "codes", "title": "  Codes <b> & \"more\"  "}],
        "show": {"rows": {"columns": columns(&["barcode"])}},
        "filter": {"all": [
            {"all": [test("price", json!({"at_least": {"amount": -1050}}))]},
            {"any": [{"all": [
                test("acquired_on", json!({"more": {"today": -30}})),
                test("acquired_on", json!({"at_most": {"month": 2}})),
                test("acquired_on", json!({"not_equal": {"year": 0}}))
            ]}]},
            {"not": {"not": test("lost", json!("no"))}},
            // No editor offers the order of two names, and a file can have it.
            test("policy", json!({"less": {"number": 9_007_199_254_740_991_i64}})),
            test("withdrawn", json!({"one_of": [{"number": 0}, {"number": 7}]})),
            test("copy_number|inventory_number|barcode", json!("missing")),
            test("barcode", json!({"one_of_answers": "codes"})),
            test("copy_number", json!({"equal": {"text": " %1 \u{a0}\n <x> "}})),
            test("copy_number", json!({"equal": {"text": ""}})),
            {"some": {"of": "instance.work.subjects"}}
        ]},
        "limit": 4_294_967_295_u32})
}

/// Whether the editor has a block for every part of what the report shows. It refuses the
/// others, and a part it gains is added here.
fn held(definition: &Value) -> bool {
    let only = |part: &Value, names: &[&str]| {
        let part = part.as_object().unwrap();
        part.keys().all(|name| names.contains(&name.as_str()))
    };
    let each = |parts: &Value, held: &dyn Fn(&Value) -> bool| {
        parts.as_array().is_none_or(|parts| parts.iter().all(held))
    };
    let column = |one: &Value| {
        let list = one.get("list").is_some();
        let names: &[&str] = if list {
            &["list", "read", "title"]
        } else {
            &["field", "title"]
        };
        only(one, names)
    };
    if let Some(rows) = definition["show"].get("rows") {
        return only(rows, &["columns", "order", "totals"]) && each(&rows["columns"], &column);
    }
    let summary = &definition["show"]["summary"];
    only(
        summary,
        &[
            "groups", "across", "measures", "order", "keep", "totals", "chart",
        ],
    ) && each(&summary["groups"], &column)
        && each(&summary["measures"], &|one| {
            only(one, &["of", "title", "share"])
        })
        && (summary.get("chart")).is_none_or(|chart| only(chart, &["draw", "measure", "series"]))
}

/// The reports the product brings written, with every entry of the corpus that is built.
fn ready() -> impl Iterator<Item = (String, Value)> {
    READY.iter().map(|ready| {
        let written = ready.written(|key| format!("Title of {key}")).unwrap();
        let body = canonical(serde_json::from_str(&written).unwrap());
        (format!("ready {}", ready.name), body)
    })
}

/// Reports drawn with choices that are the same each time, without those the editor refuses.
fn drawn() -> impl Iterator<Item = (String, Value)> {
    let mut seed = 2026_u32;
    let bodies = std::iter::repeat_with(move || {
        let choices: Vec<u16> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u16
        })
        .take(60)
        .collect();
        let any_report::Drawn { body, answers } = any_report::draw(&choices, false);
        assert_eq!(body["questions"].as_array().unwrap().len(), answers.len());
        canonical(body)
    });
    (0..DRAWN)
        .zip(bodies.filter(held))
        .map(|(at, body)| (format!("drawn {at}"), body))
}

#[test]
fn the_browser_test_opens_every_kind_of_report() {
    let templates = super::templates::tests::converted();
    assert_eq!(templates.len(), 41);
    let all = (corpus().into_iter())
        .map(|(name, body)| (name.to_owned(), body))
        .chain([("odd".to_owned(), odd())])
        .chain(templates)
        .chain(ready())
        .chain(drawn());
    let lines: Vec<_> = all
        .map(|(name, body)| json!({"name": name, "definition": canonical(body)}).to_string())
        .collect();
    let text = format!("[\n{}\n]\n", lines.join(",\n"));
    if std::env::var_os("ELZEVIR_WRITE_SAMPLES").is_some() {
        std::fs::write(FILE, &text).unwrap();
    }
    let kept = std::fs::read_to_string(FILE).unwrap_or_default();
    assert!(
        kept.replace("\r\n", "\n") == text,
        "e2e/report-definitions.json is not what the model gives now: \
         run this test with ELZEVIR_WRITE_SAMPLES=1"
    );
}
