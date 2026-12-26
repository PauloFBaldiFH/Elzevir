// SPDX-License-Identifier: GPL-3.0-or-later
//! `report_parts` and `prepare_report`: a new report of the Report Studio, written by the
//! model in the format of the Studio and checked by its compiler (docs/specs/interface/
//! assistant.md, sections 5.18 and 5.19). Nothing is saved, run or read to the model.

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::totals::FundValues;
use elzevir_domain::catalog::Money;
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Shown;
use super::report::{CHOICES, CHOICES_REFUSED, ReportShape, names, side};
use super::tools::{Outcome, Refused, Stopped, Toolbox};
use crate::authority_duplicates::folded;
use crate::reports::compiler::{Access, CompileError, Filled, Given, compile};
use crate::reports::definition::{Answer, Checked, Definition};
use crate::reports::model::{EntityId, Kind};
use crate::staff::Permission;

/// Kinds of row one call describes.
const MAX_ROWS: usize = 6;
/// Characters of the name of a report, as in the library.
const MAX_NAME: usize = 100;
/// Values picked by name in one definition. Each is checked as a question would be, and a
/// report has no more questions than this.
const MAX_NAMED: usize = 16;
/// How deep the parts of a definition are looked into: more than the format takes.
const MAX_DEPTH: usize = 40;

pub(super) const PARTS: &str = "Says what a new report can be made of: for each kind of row, its fields, where it leads and its lists, and how a report is written. Call it before prepare_report, once, with every kind of row the report may need. The kinds are item (one copy), instance (one edition), work (one title), hub, agent (a name), subject, contribution (a name on a work), work_subject (a subject on a work), work_language, work_relation, identifier, branch (with the names of the branches), loan, patron and hold.";

pub(super) const PREPARE: &str = "Prepares a new report, written as report_parts says, and puts a card on the screen whose button opens it in the editor of the Report Studio. Use it only when no report of find_report fits. It saves and runs nothing, and you never see its lines. To change what you prepared, call it again with the whole report. There is no SQL.";

/// How a report is written, for the model.
const RULES: &[&str] = &[
    "rows says what one line is read from. show has either rows, a list, or summary, which adds rows up.",
    "A field is its name, after the links that lead to it, with dots: item.instance.work.title. Only the names of report_parts exist.",
    "A field of type day also has .year, .month, .week, .month_of_year, .day_of_month and .weekday.",
    "rows: columns, each {\"field\": F} or {\"list\": {\"of\": L, \"where\": test}, \"read\": {\"joined\": F}}; order, each {\"by\": F, \"descending\": true}.",
    "summary: groups, each {\"field\": F}; measures, each {\"of\": M}, with \"share\": true for a percentage; order, each {\"by\": {\"group\": F}} or {\"by\": {\"measure\": M}}, with \"descending\": true; totals: true for a last line; keep, a test whose field is a measure.",
    "A measure M is one of {\"count\": F}, {\"distinct\": F}, {\"sum\": F}, {\"average\": F}, {\"least\": F}, {\"greatest\": F}. To count rows, count their id.",
    "filter is a test: {\"where\": {\"field\": F, \"is\": T}}, {\"all\": [tests]}, {\"any\": [tests]}, {\"not\": test}, or {\"some\": {\"of\": L, \"where\": test}} for at least one row of a list.",
    "T is \"missing\", \"present\", \"yes\", \"no\", or one of equal, not_equal, less, at_most, more, at_least, starts_with, contains with a value, such as {\"at_least\": {\"day\": \"2026-01-31\"}}, or {\"one_of\": [values]}.",
    "A value is {\"text\": \"\"}, {\"number\": 1}, {\"day\": \"YYYY-MM-DD\"}, {\"amount\": 1250} in cents, {\"named\": \"\"} for a field of type choice, by the name in its list, {\"today\": -30} in days from the day it runs, {\"month\": -1} or {\"year\": 0} for the first day of that month or year, or {\"question\": \"name\"}.",
    "What changes each time is a question the person answers: questions has {\"name\": \"since\", \"title\": \"words for the person\"}, and a test uses {\"question\": \"since\"}, or {\"one_of_answers\": \"since\"} when it takes several.",
    "limit keeps the first lines. With the order of a measure it makes a ranking.",
];

/// Reports written this way: what was asked, and what was prepared.
pub const REPORT_EXAMPLES: [(&str, &str); 3] = [
    (
        "How many loans in each month of this year?",
        r#"{"rows": "loan", "show": {"summary": {"groups": [{"field": "issued_on.month"}], "measures": [{"of": {"count": "id"}}], "totals": true}}, "filter": {"where": {"field": "issued_on", "is": {"at_least": {"year": 0}}}}}"#,
    ),
    (
        "Items never lent, bought since a day I choose",
        r#"{"rows": "item", "questions": [{"name": "since", "title": "Bought since"}], "show": {"rows": {"columns": [{"field": "barcode"}, {"field": "call_number"}, {"field": "instance.work.title"}, {"field": "acquired_on"}], "order": [{"by": "call_number"}]}}, "filter": {"all": [{"where": {"field": "loan_count", "is": {"equal": {"number": 0}}}}, {"where": {"field": "acquired_on", "is": {"at_least": {"question": "since"}}}}]}}"#,
    ),
    (
        "The ten subjects with the most works",
        r#"{"rows": "work_subject", "show": {"summary": {"groups": [{"field": "subject.heading"}], "measures": [{"of": {"count": "work.id"}}], "order": [{"by": {"measure": {"count": "work.id"}}, "descending": true}]}}, "limit": 10}"#,
    ),
];

/// What one kind of row is made of, in the names of the report model and in the words of the
/// interface.
#[derive(Clone, Debug)]
pub struct ReportRows {
    /// What one of them is.
    pub rows: String,
    /// What this account may read of it.
    pub fields: Vec<ReportField>,
    /// The rows it leads to, one each.
    pub leads_to: Vec<ReportLink>,
    /// The rows it can have many of.
    pub lists: Vec<ReportLink>,
}

/// A field a report may read.
#[derive(Clone, Debug)]
pub struct ReportField {
    /// Its name in a definition.
    pub name: &'static str,
    /// Its name on the screen.
    pub label: String,
    /// Its type.
    pub kind: Kind,
    /// Whether a row can have no value.
    pub optional: bool,
    /// What its values are picked from, when there is a list.
    pub offered: Option<Vec<(i64, String)>>,
}

/// A way from one kind of row to another.
#[derive(Clone, Debug)]
pub struct ReportLink {
    /// Its name in a definition.
    pub name: &'static str,
    /// Its name on the screen.
    pub label: String,
    /// Where it leads.
    pub to: EntityId,
}

/// A new report, for the person to check in the editor. It is not saved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportPrepared {
    /// The name the model gave it.
    pub name: String,
    /// The definition, as the editor takes it.
    pub definition: String,
    /// What its rows are.
    pub rows: String,
    /// Whether each line adds up several of them.
    pub adds_up: bool,
    /// What it shows, in the names of the fields.
    pub fields: Vec<String>,
    /// What it asks each time, in the words of the model.
    pub questions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Described {
    rows: Vec<EntityId>,
}

/// What the model wrote. The Studio's own reader decides whether it is a report.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Written {
    title: String,
    rows: EntityId,
    #[serde(default)]
    questions: Option<Value>,
    show: Value,
    #[serde(default)]
    filter: Option<Value>,
    #[serde(default)]
    limit: Option<Value>,
}

fn every_kind() -> Vec<&'static str> {
    EntityId::ALL.map(|one| one.entity().name).to_vec()
}

pub(super) fn parts_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["rows"],
        "properties": {
            "rows": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_ROWS,
                "items": { "type": "string", "enum": every_kind() },
            },
        },
    })
}

pub(super) fn prepare_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "rows", "show"],
        "properties": {
            "title": {
                "type": "string",
                "maxLength": MAX_NAME,
                "description": "A short name for the report, in the language of the person.",
            },
            "rows": { "type": "string", "enum": every_kind() },
            "questions": { "type": "array", "items": { "type": "object" } },
            "show": { "type": "object", "description": "Either rows or summary." },
            "filter": { "type": "object", "description": "Which rows count. Leave it out for all." },
            "limit": { "type": "integer", "minimum": 1 },
        },
    })
}

pub(super) fn parts(tools: &Toolbox<'_>, asked: &Described) -> Outcome {
    if asked.rows.is_empty() || asked.rows.len() > MAX_ROWS {
        return Err(Refused::because("ask for 1 to 6 kinds of row").into());
    }
    let side = side(tools)?;
    let mut made = Vec::with_capacity(asked.rows.len());
    for id in &asked.rows {
        let entity = id.entity();
        if !side.shelf.has(*id) {
            made.push(json!({ "rows": entity.name, "module_is_off": true }));
            continue;
        }
        let open = entity.needs.is_empty()
            || (entity.needs.iter()).any(|one| side.permissions.contains(one));
        // Any of them opens it, so the first is the one to ask for.
        if let Some(needed) = entity.needs.first().filter(|_| !open) {
            made.push(json!({ "rows": entity.name, "needs_the_permission": needed.as_str() }));
            continue;
        }
        let rows = side.shelf.rows(*id).map_err(|_| Stopped::Unavailable)?;
        made.push(described(entity.name, &rows));
    }
    let examples: Vec<_> = (REPORT_EXAMPLES.iter())
        .map(|(asked, report)| json!({ "asked": asked, "report": report }))
        .collect();
    let told = json!({
        "today": side.today.to_string(),
        "made_of": made,
        "how_a_report_is_written": RULES,
        "examples": examples,
    });
    Ok((told, None))
}

const fn typed(kind: Kind) -> &'static str {
    match kind {
        Kind::Identifier => "identifier",
        Kind::Number => "whole number",
        Kind::Text | Kind::CallNumber => "text",
        Kind::Date => "day",
        Kind::Moment => "day and time",
        Kind::Money | Kind::Price => "amount",
        Kind::YesNo => "yes or no",
        Kind::Coded(_) | Kind::Fixed(_) => "choice",
    }
}

fn described(name: &str, rows: &ReportRows) -> Value {
    let mut fields = Map::new();
    let mut choices = Map::new();
    for field in &rows.fields {
        // Yes and no have tests of their own.
        let offered = (field.offered.as_ref()).filter(|_| field.kind != Kind::YesNo);
        let kind = offered.map_or(typed(field.kind), |_| "choice");
        fields.insert(field.name.to_owned(), json!([field.label, kind]));
        if let Some(offered) = offered {
            let told = if offered.len() <= CHOICES {
                json!(names(offered, CHOICES))
            } else {
                json!({ "choices_in_the_list": offered.len() })
            };
            choices.insert(field.name.to_owned(), told);
        }
    }
    let missing: Vec<_> = (rows.fields.iter())
        .filter(|field| field.optional)
        .map(|field| field.name)
        .collect();
    let links = |links: &[ReportLink]| -> Map<String, Value> {
        (links.iter())
            .map(|link| {
                let to = link.to.entity().name;
                (link.name.to_owned(), json!([link.label, to]))
            })
            .collect()
    };
    json!({
        "rows": name,
        "one_is": rows.rows,
        "fields": fields,
        "can_be_missing": missing,
        "choices": choices,
        "leads_to": links(&rows.leads_to),
        "lists": links(&rows.lists),
    })
}

pub(super) fn prepare(tools: &Toolbox<'_>, asked: Written) -> Outcome {
    let side = side(tools)?;
    let name = asked.title.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(Refused::because("the title must have 1 to 100 characters").into());
    }
    let mut written = json!({ "version": 2, "entity": asked.rows, "show": asked.show });
    if let Some(parts) = written.as_object_mut() {
        let rest = [
            ("questions", asked.questions),
            ("filter", asked.filter),
            ("limit", asked.limit),
        ];
        for (part, value) in rest {
            if let Some(value) = value.filter(|value| !value.is_null()) {
                parts.insert(part.to_owned(), value);
            }
        }
    }
    // A value picked by its name is checked as the question it could be, so the list it
    // comes from is the one the page of the report would offer.
    let mut picked = Vec::new();
    ask_names(&mut written, &mut picked, 0)?;
    if picked.len() > MAX_NAMED {
        let why =
            "too many values by name: use a question that takes several, and the person picks them";
        return Err(Refused::because(why).into());
    }
    if !picked.is_empty() {
        let asks: Vec<_> = (0..picked.len())
            .map(|at| json!({ "name": place(at) }))
            .collect();
        let questions = written
            .as_object_mut()
            .map(|parts| parts.entry("questions").or_insert_with(|| json!([])));
        match questions {
            Some(Value::Array(own)) => own.extend(asks),
            _ => return Err(mistake("questions is not a list").into()),
        }
    }
    let report = read(&written)?;
    let mut shape = (side.shelf.shape(&report)).map_err(|_| Stopped::Unavailable)?;
    let own = shape.questions.len().saturating_sub(picked.len());
    if !picked.is_empty() {
        let lists = shape.questions.iter().skip(own);
        let found: Vec<_> = (picked.iter().zip(lists))
            .map(|(name, ask)| numbered(name, ask.offered.as_deref()))
            .collect();
        let wrong: Vec<_> = (found.iter())
            .filter_map(|one| one.as_ref().err())
            .collect();
        if !wrong.is_empty() {
            return Err(Refused(json!({ "error": "values by name", "wrong": wrong })).into());
        }
        let numbers: Vec<i64> = found.into_iter().filter_map(Result::ok).collect();
        put_numbers(&mut written, &numbers);
        if let Some(Value::Array(questions)) = written.get_mut("questions") {
            questions.truncate(own);
        }
        shape.questions.truncate(own);
    }
    let report = read(&written)?;
    allowed(&report, side.permissions, side.today)?;
    Ok(prepared(name, written.to_string(), shape))
}

fn prepared(name: String, definition: String, shape: ReportShape) -> (Value, Option<Shown>) {
    let rows = if shape.adds_up { "adds_up" } else { "lists" };
    let questions: Vec<_> = (shape.questions.into_iter()).map(|one| one.title).collect();
    let told = json!({
        rows: shape.rows,
        "title": name,
        "shows": shape.fields,
        "asks_the_person": questions,
        "next_step": "the person presses the button of the card, checks the blocks in the editor, and saves or runs the report",
        "was_saved": false,
        "was_run": false,
    });
    let shown = ReportPrepared {
        name,
        definition,
        rows: shape.rows,
        adds_up: shape.adds_up,
        fields: shape.fields,
        questions,
    };
    (told, Some(Shown::NewReport(Box::new(shown))))
}

fn mistake(why: &str) -> Refused {
    Refused(json!({ "error": "report", "detail": why }))
}

/// The report, by the only reader the Studio has.
fn read(written: &Value) -> Result<Checked, Refused> {
    Definition::read(&written.to_string()).map_err(|error| mistake(&error.to_string()))
}

/// Whether the compiler lets this account read it. Nothing is run.
fn allowed(
    report: &Checked,
    permissions: &BTreeSet<Permission>,
    today: Date,
) -> Result<(), Refused> {
    let answers: Vec<_> = (report.questions())
        .map(|(_, asked)| {
            vec![match asked.answer {
                Answer::Text => Given::Text(String::new()),
                Answer::Number => Given::Number(0),
                Answer::Day => Given::Day(today),
                Answer::Amount => Given::Amount(Money(0)),
            }]
        })
        .collect();
    let filled = Filled {
        report,
        answers: &answers,
        today,
        // Nothing is read, so how a fund adds up makes no difference.
        funds: FundValues::default(),
    };
    let access = Access {
        branches: &[],
        funds: &[],
        permissions,
    };
    match compile(filled, access) {
        Ok(_) => Ok(()),
        Err(
            CompileError::Forbidden { permission, .. } | CompileError::Closed { permission, .. },
        ) => Err(Refused(json!({
            "error": "this account may not read part of this report",
            "needs_the_permission": permission.as_str(),
        }))),
        Err(error) => Err(mistake(&error.to_string())),
    }
}

/// The question that stands for a value picked by its name, while it is checked.
fn place(at: usize) -> String {
    format!("picked_by_name_{at}")
}

/// Puts a question in the place of each `{"named": …}`, and gathers the names.
fn ask_names(part: &mut Value, picked: &mut Vec<String>, depth: usize) -> Result<(), Refused> {
    if depth > MAX_DEPTH {
        return Err(mistake("too many parts inside others"));
    }
    match part {
        Value::Object(fields) => {
            if let (1, Some(named)) = (fields.len(), fields.get("named")) {
                let Some(name) = named.as_str() else {
                    return Err(mistake("named takes the name of a value of the list"));
                };
                let name = name.to_owned();
                *part = json!({ "question": place(picked.len()) });
                picked.push(name);
                return Ok(());
            }
            (fields.values_mut()).try_for_each(|one| ask_names(one, picked, depth + 1))
        }
        Value::Array(all) => all
            .iter_mut()
            .try_for_each(|one| ask_names(one, picked, depth + 1)),
        _ => Ok(()),
    }
}

/// Puts the number of each value in the place of the question that stood for it.
fn put_numbers(part: &mut Value, numbers: &[i64]) {
    match part {
        Value::Object(fields) => {
            let stood = (fields.get("question").and_then(Value::as_str)).and_then(|name| {
                let at = name
                    .strip_prefix("picked_by_name_")?
                    .parse::<usize>()
                    .ok()?;
                numbers.get(at)
            });
            if let Some(number) = stood {
                *part = json!({ "number": number });
                return;
            }
            fields
                .values_mut()
                .for_each(|one| put_numbers(one, numbers));
        }
        Value::Array(all) => all.iter_mut().for_each(|one| put_numbers(one, numbers)),
        _ => {}
    }
}

fn numbered(name: &str, offered: Option<&[(i64, String)]>) -> Result<i64, Value> {
    let Some(offered) = offered else {
        return Err(json!({
            "named": name,
            "problem": "this field has no list of names: use the type of value it has",
        }));
    };
    let wanted = folded(name);
    (offered.iter())
        .find(|(_, one)| folded(one) == wanted)
        .map(|(number, _)| *number)
        .ok_or_else(|| {
            json!({
                "named": name,
                "problem": "not in the list",
                "choices": names(offered, CHOICES_REFUSED),
                "choices_in_the_list": offered.len(),
            })
        })
}
