// SPDX-License-Identifier: GPL-3.0-or-later
//! What the block editor is made of: the report model, what can be done with each type of
//! field, the lists of values, and the texts of the blocks, all as data
//! (docs/specs/operations/reports.md, "Blocks of a report", item 2).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::modules::ModuleSwitches;
use elzevir_app::reports::definition::{Answer, Choice};
use elzevir_app::reports::model::{DayPart, EntityId, Field, Kind};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::Permission;
use elzevir_web_templates::I18n;
use serde_json::{Map, Value, json};

use super::library_words::LIBRARY;
use super::{access, lines};
use crate::AppState;

/// The texts of the blocks: the end of the name of each message, and what goes inside it, in
/// the order the editor numbers it.
const WORDS: &[(&str, &[&str])] = &[
    ("rows", &["entity"]),
    ("summary", &["entity"]),
    ("ask", &[]),
    ("columns", &[]),
    ("order", &[]),
    ("where", &[]),
    ("groups", &[]),
    ("across", &[]),
    ("value", &["field"]),
    ("measures", &[]),
    ("keep", &[]),
    ("chart", &[]),
    ("drawing", &["drawing", "measure", "series"]),
    ("series-single", &[]),
    ("series-of", &["field"]),
    ("chart-bars", &[]),
    ("chart-lines", &[]),
    ("chart-shares", &[]),
    ("totals", &[]),
    ("total", &["column"]),
    ("last-line", &["totals"]),
    ("limit", &["limit"]),
    ("gap-in", &["gap", "block"]),
    ("gap-report", &[]),
    ("gap-second", &[]),
    ("gap-loose", &[]),
    ("gap-entity", &[]),
    ("gap-column", &[]),
    ("gap-measure", &[]),
    ("gap-field", &[]),
    ("gap-shown", &[]),
    ("gap-listed", &[]),
    ("gap-again", &[]),
    ("gap-total", &[]),
    ("gap-joined", &[]),
    ("gap-chart", &[]),
    ("gap-chart-group", &[]),
    ("gap-chart-share", &[]),
    ("gap-chart-series", &[]),
    ("gap-instead", &[]),
    ("gap-list", &[]),
    ("gap-test", &[]),
    ("gap-value", &[]),
    ("gap-question", &[]),
    ("gap-unused", &[]),
    ("gap-condition", &[]),
    ("gap-limit", &[]),
    ("column", &["field", "title"]),
    ("listed", &["many", "read", "field", "title"]),
    ("joined", &[]),
    ("sort", &["field", "direction"]),
    ("ascending", &[]),
    ("descending", &[]),
    ("measure", &["measure", "field", "title"]),
    ("measure-count", &[]),
    ("measure-count-share", &[]),
    ("measure-distinct", &[]),
    ("measure-sum", &[]),
    ("measure-sum-share", &[]),
    ("measure-average", &[]),
    ("measure-least", &[]),
    ("measure-greatest", &[]),
    ("kept", &["measure", "field"]),
    ("counted", &["many", "measure", "field"]),
    ("question", &["title"]),
    ("test-equal", &[]),
    ("test-not-equal", &[]),
    ("test-less", &[]),
    ("test-at-most", &[]),
    ("test-more", &[]),
    ("test-at-least", &[]),
    ("test-less-text", &[]),
    ("test-at-most-text", &[]),
    ("test-more-text", &[]),
    ("test-at-least-text", &[]),
    ("test-less-day", &[]),
    ("test-at-most-day", &[]),
    ("test-more-day", &[]),
    ("test-at-least-day", &[]),
    ("test-starts-with", &[]),
    ("test-contains", &[]),
    ("test-one-of", &[]),
    ("test-one-of-answers", &[]),
    ("test-missing", &[]),
    ("test-present", &[]),
    ("test-yes", &[]),
    ("test-no", &[]),
    ("entry", &["value"]),
    ("all", &[]),
    ("any", &[]),
    ("not", &[]),
    ("some", &["many"]),
    ("or", &[]),
    ("or-add", &[]),
    ("or-remove", &[]),
    ("answer", &["question"]),
    ("today", &["count", "direction"]),
    ("month", &["count", "direction"]),
    ("year", &["count", "direction"]),
    ("earlier", &[]),
    ("later", &[]),
    ("choose", &[]),
    ("search", &[]),
    ("found", &["count"]),
    ("part-report", &[]),
    ("part-shown", &[]),
    ("part-conditions", &[]),
    ("part-values", &[]),
];

/// One type of each group whose tests, measurements, and way of typing a value are the same.
const KINDS: [Kind; 8] = [
    Kind::Text,
    Kind::CallNumber,
    Kind::Number,
    Kind::Date,
    Kind::Moment,
    Kind::Money,
    Kind::Price,
    Kind::YesNo,
];
/// The group of a value picked by its name.
const NAMED: Kind = Kind::Identifier;

const fn group(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "text",
        // A text too, but one is not read in place of the other.
        Kind::CallNumber => "call_number",
        Kind::Number => "number",
        Kind::Date => "day",
        // Compared with a day, and not read in place of one.
        Kind::Moment => "moment",
        Kind::Money => "amount",
        // Compared with an amount too, and not read in place of one: its sums keep fractions.
        Kind::Price => "price",
        Kind::YesNo => "yes_no",
        Kind::Identifier | Kind::Coded(_) | Kind::Fixed(_) => "named",
    }
}

const fn answer(kind: Kind) -> &'static str {
    match kind.answer() {
        Answer::Text => "text",
        Answer::Number => "number",
        Answer::Day => "day",
        Answer::Amount => "amount",
    }
}

pub(super) async fn vocabulary(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (_, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let operator = account.id;
    let own = state.clone();
    let Ok(Ok(data)) = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let may = (&account.permissions, &own.module_switches());
        write(&own.inner.i18n, reader.as_ref(), may)
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match access(&state, &headers).await {
        Ok((_, current)) if current.id == operator => {
            ([(header::CACHE_CONTROL, "no-store")], axum::Json(data)).into_response()
        }
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

fn write(
    t: &I18n,
    reader: &dyn ReportReader,
    (permissions, modules): (&BTreeSet<Permission>, &ModuleSwitches),
) -> Result<Value, ReportError> {
    let mut offered = Vec::new();
    let open: Vec<_> = (EntityId::ALL.into_iter())
        .filter(|id| opens(*id, permissions, modules))
        .collect();
    let order: Vec<_> = open.iter().map(|id| id.entity().name).collect();
    let entities: Map<_, _> = (open.into_iter())
        .map(|id| {
            let entity = entity(t, id, (permissions, modules), &mut offered);
            (id.entity().name.to_owned(), entity)
        })
        .collect();
    let parts: Vec<_> = (DayPart::ALL.into_iter())
        .map(|part| {
            json!({
                "name": part.name(),
                "label": numbered(t, lines::part(part), &["field"]),
                "kind": group(part.kind()),
                "joins": part.kind().joins(),
                "list": Choice::of(EntityId::Item, part.kind()).map(|list| place(&mut offered, list)),
            })
        })
        .collect();
    let kinds: Map<_, _> = (KINDS.into_iter().chain([NAMED]))
        .map(|kind| {
            let offers = json!({
                "answer": answer(kind),
                "tests": kind.tests(),
                "measures": kind.measures(),
            });
            (group(kind).to_owned(), offers)
        })
        .collect();
    Ok(json!({
        "language": t.lang(),
        "decimal": t.decimal_separator(),
        "words": words(t),
        "library": library(t),
        "kinds": kinds,
        "parts": parts,
        "order": order,
        "entities": entities,
        "lists": lists(t, reader, &offered)?,
    }))
}

/// Each text of the blocks.
fn words(t: &I18n) -> Map<String, Value> {
    (WORDS.iter())
        .map(|(word, places)| {
            let text = numbered(t, &format!("studio-block-{word}"), places);
            ((*word).to_owned(), text.into())
        })
        .collect()
}

/// Each text of the library.
fn library(t: &I18n) -> Map<String, Value> {
    (LIBRARY.iter())
        .map(|(name, places)| ((*name).to_owned(), numbered(t, &key(name), places).into()))
        .collect()
}

/// The message with a text of the library.
fn key(name: &str) -> String {
    format!("studio-blockly-{}", name.to_lowercase().replace('_', "-"))
}

/// A message with a number where something goes, as Blockly reads it.
fn numbered(t: &I18n, key: &str, places: &[&str]) -> String {
    let numbers: Vec<_> = (1..=places.len()).map(|at| format!("%{at}")).collect();
    let places: Vec<_> = (places.iter().copied())
        .zip(numbers.iter().map(String::as_str))
        .collect();
    t.get_texts(key, &places)
}

/// Whether the account can read rows of this entity, and the library has the module it belongs
/// to. One that is closed to it is not offered, nor what leads there.
pub(super) fn opens(
    id: EntityId,
    permissions: &BTreeSet<Permission>,
    modules: &ModuleSwitches,
) -> bool {
    let needs = id.entity().needs;
    id.module().is_none_or(|module| modules.is_on(module))
        && (needs.is_empty() || needs.iter().any(|needed| permissions.contains(needed)))
}

/// Whether the account can read this field, and the library has the module it belongs to.
pub(super) fn visible(
    field: &Field,
    permissions: &BTreeSet<Permission>,
    modules: &ModuleSwitches,
) -> bool {
    field.module.is_none_or(|module| modules.is_on(module)) && field.exposure.open_to(permissions)
}

/// The place of a list among the ones offered, where it goes once.
fn place(offered: &mut Vec<Choice>, choice: Choice) -> usize {
    let known = offered.iter().position(|other| *other == choice);
    known.unwrap_or_else(|| {
        offered.push(choice);
        offered.len() - 1
    })
}

/// `offered` gathers the lists the fields pick their values from.
fn entity(
    t: &I18n,
    id: EntityId,
    (permissions, modules): (&BTreeSet<Permission>, &ModuleSwitches),
    offered: &mut Vec<Choice>,
) -> Value {
    let entity = id.entity();
    let fields: Vec<_> = (entity.fields.iter())
        .filter(|field| visible(field, permissions, modules))
        .map(|field| {
            json!({
                "name": field.name,
                "label": t.get(field.label),
                "kind": group(field.kind),
                "optional": field.optional,
                "joins": field.kind.joins(),
                "parts": field.kind == Kind::Date,
                "list": Choice::of(id, field.kind).map(|list| place(offered, list)),
            })
        })
        .collect();
    let relations: Vec<_> = (entity.relations.iter())
        .filter(|relation| opens(relation.target, permissions, modules))
        .map(|relation| {
            json!({
                "name": relation.name,
                "label": t.get(relation.label),
                "target": relation.target,
                "optional": relation.optional,
            })
        })
        .collect();
    let many: Vec<_> = (entity.many.iter())
        .filter(|many| opens(many.target, permissions, modules))
        .map(|many| json!({"name": many.name, "label": t.get(many.label), "target": many.target}))
        .collect();
    json!({
        "label": t.get(entity.label),
        "fields": fields,
        "relations": relations,
        "many": many,
    })
}

/// The numbers and names of each list.
pub(super) fn lists(
    t: &I18n,
    reader: &dyn ReportReader,
    offered: &[Choice],
) -> Result<Vec<Vec<(i64, String)>>, ReportError> {
    let named = (offered.iter())
        .filter_map(|choice| match choice {
            Choice::Named(list) => Some(*list),
            Choice::Fixed(_) | Choice::YesNo => None,
        })
        .collect();
    let mut named = reader.list_choices(named)?.into_iter();
    Ok(offered
        .iter()
        .map(|choice| match choice {
            Choice::Named(_) => named.next().unwrap_or_default(),
            Choice::Fixed(list) => lines::fixed(t, *list),
            Choice::YesNo => lines::yes_or_no(t),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_written_in_both_languages_with_all_its_places() {
        let blocks = |word: &str| format!("studio-block-{word}");
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            let texts = (WORDS.iter().map(|(word, places)| (blocks(word), places)))
                .chain(LIBRARY.iter().map(|(name, places)| (key(name), places)));
            for (key, places) in texts {
                assert!(t.has(&key), "{key}");
                let text = numbered(&t, &key, places);
                for at in 1..=places.len() {
                    assert!(text.contains(&format!("%{at}")), "{key}: {text}");
                }
            }
        }
    }

    #[test]
    fn each_mistake_the_editor_names_has_its_text() {
        let editor = include_str!("../../assets/elzevir-report-editor.js");
        let named: BTreeSet<_> = (editor.split("gap(").skip(1))
            .filter_map(|call| call.split(')').next()?.split('"').nth(1))
            .collect();
        assert!(named.len() > 10, "{named:?}");
        for gap in named {
            let word = format!("gap-{gap}");
            assert!(WORDS.iter().any(|(name, _)| *name == word), "{word}");
        }
    }

    #[test]
    fn each_test_and_measure_offered_has_its_text() {
        let texts: BTreeSet<_> = WORDS.iter().map(|(word, _)| *word).collect();
        for id in EntityId::ALL {
            for field in id.entity().fields {
                // One of each group speaks for the others.
                let kind = (KINDS.into_iter().chain([NAMED]))
                    .find(|kind| group(*kind) == group(field.kind))
                    .unwrap();
                assert_eq!(kind.tests(), field.kind.tests(), "{}", field.name);
                assert_eq!(kind.measures(), field.kind.measures(), "{}", field.name);
                assert_eq!(kind.answer(), field.kind.answer(), "{}", field.name);
                for test in field.kind.tests().iter().chain(&["missing", "present"]) {
                    let word = format!("test-{}", test.replace('_', "-"));
                    assert!(texts.contains(word.as_str()), "{word}");
                }
                for measure in field.kind.measures() {
                    assert!(texts.contains(format!("measure-{measure}").as_str()));
                }
            }
        }
    }
}
