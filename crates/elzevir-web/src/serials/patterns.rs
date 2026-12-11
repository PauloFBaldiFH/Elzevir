// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbering pattern form and the patterns' lines of the list
//! (docs/specs/serials/frequencies-and-patterns.md, items 6 to 12, 16 and 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::serial_issues::{LanguageNumbering, LateNumbering};
use elzevir_app::serials::{Pattern, PatternDraft, SerialCommand, SerialRefusal, SerialSettings};
use elzevir_app::subscriptions::SubscriptionLanguage;
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::names::NameTable;
use elzevir_domain::serial::numbering::{
    CalendarNames, CounterDisplay, FactoryPattern, NumberingPattern, PatternRefusal, Placeholder,
    Slot,
};
use elzevir_web_templates::{
    ContentChoice, CounterFields, I18n, PartBody, PatternPart, SerialRowLine,
    StaffSerialPatternForm,
};
use jiff::ToSpan;
use jiff::civil::Date;

use super::pattern_parts::{DATE_PARTS, Intent, PartRefusal, PatternFields, TypedPart, slot_field};
use super::subscriptions::texts_of;
use super::{Kind, change, open, saved};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const PATTERNS: &str = Kind::Patterns.base();

/// Day, month and season names from Fluent, in the interface language (item 9).
pub(crate) struct FluentCalendar<'a>(pub(crate) &'a I18n);

impl CalendarNames for FluentCalendar<'_> {
    fn weekday(&self, index: u8, short: bool) -> String {
        let kind = if short { "weekday-short" } else { "weekday" };
        self.0.get(&format!("serial-{kind}-{}", index % 7))
    }

    fn month(&self, index: u8, short: bool) -> String {
        let kind = if short { "month-short" } else { "month" };
        self.0.get(&format!("serial-{kind}-{}", index % 12))
    }

    fn season(&self, index: u8, short: bool) -> String {
        let kind = if short { "season-short" } else { "season" };
        self.0.get(&format!("serial-{kind}-{}", index % 4))
    }
}

/// Today in the library's time zone: the publication date of the samples.
pub(crate) fn today(state: &AppState) -> Date {
    crate::circulation::now(state).date()
}

/// Every pattern, in the library's order.
pub(crate) async fn read(
    settings: &Arc<dyn SerialSettings>,
) -> Result<Vec<Pattern>, Box<Response>> {
    let settings = Arc::clone(settings);
    match tokio::task::spawn_blocking(move || settings.patterns()).await {
        Ok(Ok(rows)) => Ok(rows),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

fn factory_text(t: &I18n, factory: FactoryPattern, part: &str) -> String {
    t.get(&format!("serial-pattern-{}{part}", factory.key()))
}

/// How the late run reads numbers staff never typed, in the library's language and in
/// each language a subscription may name (docs/specs/serials/late-issues.md, item 8).
#[must_use]
pub fn late_numbering(library: &I18n) -> LateNumbering {
    let pack = |t: &I18n| LanguageNumbering {
        names: NameTable::from_names(&FluentCalendar(t)),
        formulas: FactoryPattern::ALL
            .iter()
            .map(|factory| (*factory, factory_text(t, *factory, "-formula")))
            .collect(),
    };
    LateNumbering {
        library: pack(library),
        languages: [
            SubscriptionLanguage::English,
            SubscriptionLanguage::Portuguese,
        ]
        .into_iter()
        .map(|language| (language, pack(texts_of(library, Some(language)))))
        .collect(),
    }
}

/// The name shown: the library's, or the factory one in the reader's language (item 12).
pub(crate) fn pattern_name(t: &I18n, pattern: &Pattern) -> String {
    pattern.name.clone().unwrap_or_else(|| {
        pattern
            .factory
            .map_or_else(String::new, |factory| factory_text(t, factory, ""))
    })
}

/// The formula a factory row keeps until the library writes its own (item 12).
pub(crate) fn factory_formula(t: &I18n, pattern: &Pattern) -> Option<String> {
    if pattern.own_formula {
        return None;
    }
    pattern
        .factory
        .map(|factory| factory_text(t, factory, "-formula"))
}

/// The pattern as the reader sees it: with the factory formula in their language.
pub(crate) fn shown_pattern(t: &I18n, pattern: &Pattern) -> NumberingPattern {
    factory_formula(t, pattern)
        .and_then(|formula| {
            NumberingPattern::new(&formula, pattern.pattern.counters().clone()).ok()
        })
        .unwrap_or_else(|| pattern.pattern.clone())
}

/// `pattern` as a line of the list, with its sample (items 16 and 18).
pub(crate) fn line(t: &I18n, pattern: &Pattern, today: Date) -> SerialRowLine {
    let shown = shown_pattern(t, pattern);
    SerialRowLine {
        id: pattern.id.0,
        url: format!("{PATTERNS}/{}", pattern.id.0),
        name: pattern_name(t, pattern),
        rule: shown.formula().to_owned(),
        sample: shown.sample(today, &FluentCalendar(t)),
        retired: pattern.state == RowState::Retired,
        uses: String::new(),
        first: false,
        last: false,
    }
}

/// Why the form was refused: by the store or the pattern's rules, or by a part that
/// could not be added.
enum Refused {
    Change(SerialRefusal),
    Part(PartRefusal),
}

/// Where a refusal shows on the form, and the number it is about.
const fn refusal_place(refused: &Refused) -> (&'static str, Option<Slot>) {
    match refused {
        Refused::Change(SerialRefusal::BadName | SerialRefusal::NameTaken) => ("name", None),
        Refused::Change(SerialRefusal::BadDescription) => ("description", None),
        Refused::Change(SerialRefusal::Pattern(
            PatternRefusal::MissingCounter(slot)
            | PatternRefusal::BadStep(slot)
            | PatternRefusal::OutOfRange(slot),
        )) => ("counter", Some(*slot)),
        Refused::Change(SerialRefusal::Pattern(_)) | Refused::Part(_) => ("parts", None),
        Refused::Change(
            SerialRefusal::Rule(_)
            | SerialRefusal::Unknown
            | SerialRefusal::Stale
            | SerialRefusal::InUse { .. },
        ) => ("form", None),
    }
}

/// The message of a refusal, with the word in braces it is about.
fn refusal_text(t: &I18n, refused: &Refused) -> String {
    match refused {
        Refused::Change(
            refusal @ SerialRefusal::Pattern(PatternRefusal::UnknownPlaceholder(word)),
        ) => t.get_with(refusal.message_key(), "word", word),
        Refused::Change(refusal) => t.get(refusal.message_key()),
        Refused::Part(refusal) => t.get(refusal.message_key()),
    }
}

const fn display_key(display: CounterDisplay) -> &'static str {
    match display {
        CounterDisplay::Number => "serial-display-number",
        CounterDisplay::DayName => "serial-display-day",
        CounterDisplay::DayAbbreviation => "serial-display-day-short",
        CounterDisplay::MonthName => "serial-display-month",
        CounterDisplay::MonthAbbreviation => "serial-display-month-short",
        CounterDisplay::Season => "serial-display-season",
        CounterDisplay::SeasonAbbreviation => "serial-display-season-short",
    }
}

const fn date_key(date: Placeholder) -> &'static str {
    match date {
        Placeholder::Day => "serial-value-day",
        Placeholder::DayName => "serial-value-day-name",
        Placeholder::Month => "serial-value-month",
        Placeholder::MonthName => "serial-value-month-name",
        Placeholder::Year | Placeholder::Counter(_) => "serial-value-year",
    }
}

/// The fields of the number in `slot`, with its refusal when it is the refused one.
fn counter_fields(
    t: &I18n,
    fields: &PatternFields,
    factory: Option<FactoryPattern>,
    slot: Slot,
    refused: Option<&String>,
) -> CounterFields {
    let typed = fields.typed(slot).clone();
    let field = slot_field(slot);
    let chosen = CounterDisplay::from_name(&typed.display);
    CounterFields {
        slot: field,
        label_hint: factory
            .map(|factory| format!("serial-pattern-{}-label-{field}", factory.key()))
            .filter(|key| t.has(key))
            .map(|key| t.get(&key)),
        label: typed.label,
        add: typed.add,
        every: typed.every,
        ceiling: typed.ceiling,
        reset_to: typed.reset_to,
        displays: CounterDisplay::ALL
            .into_iter()
            .map(|display| ContentChoice {
                value: display.as_str().to_owned(),
                label: t.get(display_key(display)),
                selected: display == chosen,
            })
            .collect(),
        refused: refused.cloned(),
    }
}

/// The parts as the form shows them; a number printed a second time names the first.
fn shown_parts(
    t: &I18n,
    fields: &PatternFields,
    counter: &dyn Fn(Slot) -> CounterFields,
) -> Vec<PatternPart> {
    let count = fields.parts.len();
    let mut seen: Vec<(Slot, String)> = Vec::new();
    fields
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let (kind, slot, body) = match part {
                TypedPart::Text(text) => ("text", "", PartBody::Text(text.clone())),
                TypedPart::Counter(slot) => {
                    let earlier = seen.iter().find(|(seen, _)| seen == slot);
                    let body = if let Some((_, name)) = earlier {
                        PartBody::Repeat(name.clone())
                    } else {
                        let shown = counter(*slot);
                        let name = Some(shown.label.trim())
                            .filter(|label| !label.is_empty())
                            .or(shown.label_hint.as_deref())
                            .map_or_else(|| t.get("serial-part-counter"), str::to_owned);
                        seen.push((*slot, name));
                        PartBody::Counter(shown)
                    };
                    ("counter", slot_field(*slot), body)
                }
                TypedPart::Date(date) => (
                    "date",
                    "",
                    PartBody::Date(
                        DATE_PARTS
                            .into_iter()
                            .map(|choice| ContentChoice {
                                value: choice.word().to_owned(),
                                label: t.get(date_key(choice)),
                                selected: choice == *date,
                            })
                            .collect(),
                    ),
                ),
            };
            PatternPart {
                index,
                number: (index + 1).to_string(),
                kind,
                slot,
                body,
                first: index == 0,
                last: index + 1 == count,
                fresh: fields.fresh == Some(index),
            }
        })
        .collect()
}

/// How many issues the form previews.
const PREVIEWED_ISSUES: i64 = 4;

/// The first issues of `pattern` as the reader sees them, one a month from today (item
/// 18): a factory formula in their language.
fn first_issues(
    state: &AppState,
    pattern: &NumberingPattern,
    factory: Option<FactoryPattern>,
    own: bool,
) -> Vec<String> {
    let t = &state.inner.i18n;
    let shown = factory
        .filter(|_| !own)
        .and_then(|factory| {
            NumberingPattern::new(
                &factory_text(t, factory, "-formula"),
                pattern.counters().clone(),
            )
            .ok()
        })
        .unwrap_or_else(|| pattern.clone());
    let today = today(state);
    let dates: Vec<Date> = (0..PREVIEWED_ISSUES)
        .map_while(|month| today.checked_add(month.months()).ok())
        .collect();
    shown.first_issues(&dates, &FluentCalendar(t))
}

/// The form, new when `stored` is none (item 18).
fn form_page(
    state: &AppState,
    session: &ActiveSession,
    stored: Option<&Pattern>,
    fields: &PatternFields,
    refused: Option<&Refused>,
) -> Response {
    let t = &state.inner.i18n;
    let factory = stored.and_then(|pattern| pattern.factory);
    let (place, refused_slot) = refused.map_or(("", None), refusal_place);
    let message = refused.map(|refused| refusal_text(t, refused));
    let counter = |slot: Slot| {
        let refusal = message.as_ref().filter(|_| refused_slot == Some(slot));
        counter_fields(t, fields, factory, slot, refusal)
    };
    let parts = shown_parts(t, fields, &counter);
    let kept = Slot::ALL
        .into_iter()
        .filter(|slot| !fields.prints(*slot) && !fields.typed(*slot).is_empty())
        .map(&counter)
        .collect();
    let pattern_refused = matches!(refused, Some(Refused::Change(SerialRefusal::Pattern(_))));
    let shown_factory = factory.map(|factory| factory_text(t, factory, "-formula"));
    let issues = fields
        .pattern(factory, shown_factory.as_deref())
        .ok()
        .filter(|_| !pattern_refused)
        .map(|(pattern, own)| first_issues(state, &pattern, factory, own))
        .unwrap_or_default();
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSerialPatternForm {
        t,
        csrf: &session.csrf,
        heading_key: if stored.is_some() {
            "serial-pattern-edit"
        } else {
            "serial-pattern-new"
        },
        action: stored.map_or_else(
            || PATTERNS.to_owned(),
            |pattern| format!("{PATTERNS}/{}", pattern.id.0),
        ),
        delete: stored.map(|pattern| format!("{PATTERNS}/{}/apagar", pattern.id.0)),
        row_version: fields.row_version,
        name: fields.name.clone(),
        name_hint: factory.map(|factory| factory_text(t, factory, "")),
        description: fields.description.clone(),
        parts,
        kept,
        issues,
        refused: if refused_slot.is_some() {
            None
        } else {
            message
        },
        refused_at: place,
    });
    (status, body).into_response()
}

/// The stored pattern `id`, or the answer that ends the request.
async fn stored(settings: &Arc<dyn SerialSettings>, id: i64) -> Result<Pattern, Box<Response>> {
    read(settings)
        .await?
        .into_iter()
        .find(|pattern| pattern.id.0 == id)
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
}

/// `GET /equipe/periodicos/padroes/nova`: an empty form.
pub(crate) async fn new_form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => {
            let number = factory_text(&state.inner.i18n, FactoryPattern::Number, "-formula");
            let text = number.split_once("{X}").map_or("", |(text, _)| text);
            let fields = PatternFields::blank(text.to_owned());
            form_page(&state, &session, None, &fields, None)
        }
        Err(response) => *response,
    }
}

/// `GET /equipe/periodicos/padroes/{id}`: a stored pattern to edit.
pub(crate) async fn edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match stored(&settings, id).await {
        Ok(pattern) => {
            let fields = PatternFields::of(&pattern, factory_formula(&state.inner.i18n, &pattern));
            form_page(&state, &session, Some(&pattern), &fields, None)
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/periodicos/padroes`: creates a pattern, or shows its sample.
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    save(state, headers, None, PatternFields::from_pairs(pairs)).await
}

/// `POST /equipe/periodicos/padroes/{id}`: rewrites a pattern, or shows its sample.
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    save(state, headers, Some(id), PatternFields::from_pairs(pairs)).await
}

async fn save(
    state: AppState,
    headers: HeaderMap,
    id: Option<i64>,
    mut fields: PatternFields,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let existing = match id {
        Some(id) => match stored(&settings, id).await {
            Ok(pattern) => Some(pattern),
            Err(response) => return *response,
        },
        None => None,
    };
    let existing = existing.as_ref();
    let intent = fields.intent.unwrap_or(Intent::Save);
    if intent.edits_parts() {
        let refused = fields.apply(intent).err().map(Refused::Part);
        return form_page(&state, &session, existing, &fields, refused.as_ref());
    }
    let factory = existing.and_then(|pattern| pattern.factory);
    let shown_factory = factory.map(|factory| factory_text(&state.inner.i18n, factory, "-formula"));
    let (pattern, own_formula) = match fields.pattern(factory, shown_factory.as_deref()) {
        Ok(built) => built,
        Err(refusal) => {
            let refused = Refused::Change(SerialRefusal::Pattern(refusal));
            return form_page(&state, &session, existing, &fields, Some(&refused));
        }
    };
    if intent == Intent::Preview {
        return form_page(&state, &session, existing, &fields, None);
    }
    let name = fields.name.trim();
    let description = fields.description.trim();
    let command = SerialCommand::SavePattern {
        id: existing.map(|pattern| (pattern.id, fields.row_version)),
        draft: Box::new(PatternDraft {
            name: (!name.is_empty()).then(|| name.to_owned()),
            description: (!description.is_empty()).then(|| description.to_owned()),
            pattern,
            own_formula,
        }),
    };
    match change(&settings, &session, command).await {
        Ok(()) => saved(Kind::Patterns),
        Err(Ok(refusal)) => {
            let refused = Refused::Change(refusal);
            form_page(&state, &session, existing, &fields, Some(&refused))
        }
        Err(Err(response)) => *response,
    }
}
