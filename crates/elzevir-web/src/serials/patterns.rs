// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbering pattern form and the patterns' lines of the list
//! (docs/specs/serials/frequencies-and-patterns.md, items 6 to 12, 16 and 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::serials::{Pattern, PatternDraft, SerialCommand, SerialRefusal, SerialSettings};
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::numbering::{
    CalendarNames, Counter, CounterDisplay, FactoryPattern, NumberingPattern, PatternRefusal,
    Placeholder, Slot,
};
use elzevir_web_templates::{
    ContentChoice, CounterFields, FormulaPart, I18n, SerialRowLine, StaffSerialPatternForm,
};
use jiff::civil::Date;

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

/// The name shown: the library's, or the factory one in the reader's language (item 12).
fn pattern_name(t: &I18n, pattern: &Pattern) -> String {
    pattern.name.clone().unwrap_or_else(|| {
        pattern
            .factory
            .map_or_else(String::new, |factory| factory_text(t, factory, ""))
    })
}

/// The formula a factory row keeps until the library writes its own (item 12).
fn factory_formula(t: &I18n, pattern: &Pattern) -> Option<String> {
    if pattern.own_formula {
        return None;
    }
    pattern
        .factory
        .map(|factory| factory_text(t, factory, "-formula"))
}

/// The pattern as the reader sees it: with the factory formula in their language.
fn shown_pattern(t: &I18n, pattern: &Pattern) -> NumberingPattern {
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
        first: false,
        last: false,
    }
}

/// One counter as the form posts it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TypedCounter {
    label: String,
    add: String,
    every: String,
    ceiling: String,
    reset_to: String,
    display: String,
}

impl TypedCounter {
    fn of(counter: Option<&Counter>) -> Self {
        counter.map_or_else(Self::default, |counter| Self {
            label: counter.label.clone().unwrap_or_default(),
            add: counter.add.to_string(),
            every: counter.every.to_string(),
            ceiling: counter.ceiling.to_string(),
            reset_to: counter.reset_to.to_string(),
            display: counter.display.as_str().to_owned(),
        })
    }

    /// The counter: none when its four numbers are empty (item 11), refused when only
    /// some are filled or one is not a whole number.
    fn counter(&self, slot: Slot) -> Result<Option<Counter>, PatternRefusal> {
        let numbers = [&self.add, &self.every, &self.ceiling, &self.reset_to];
        if numbers.iter().all(|typed| typed.trim().is_empty()) {
            return Ok(None);
        }
        let parsed: Vec<Option<i64>> = numbers
            .iter()
            .map(|typed| typed.trim().parse::<i64>().ok())
            .collect();
        let [Some(add), Some(every), Some(ceiling), Some(reset_to)] = parsed.as_slice() else {
            return Err(
                if parsed.iter().any(Option::is_none)
                    && numbers.iter().all(|typed| !typed.trim().is_empty())
                {
                    PatternRefusal::OutOfRange(slot)
                } else {
                    PatternRefusal::MissingCounter(slot)
                },
            );
        };
        let label = self.label.trim();
        Ok(Some(Counter {
            label: (!label.is_empty()).then(|| label.to_owned()),
            add: *add,
            every: *every,
            ceiling: *ceiling,
            reset_to: *reset_to,
            display: CounterDisplay::from_name(&self.display),
        }))
    }

    /// Sets the field `name` (`label`, `add`, `every`, `ceiling`, `reset` or `display`).
    fn set(&mut self, name: &str, value: String) {
        let field = match name {
            "label" => &mut self.label,
            "add" => &mut self.add,
            "every" => &mut self.every,
            "ceiling" => &mut self.ceiling,
            "reset" => &mut self.reset_to,
            "display" => &mut self.display,
            // Any other field is not the form's: it is dropped, as serde drops unknown keys.
            _ => return,
        };
        *field = value;
    }
}

/// The formula of the builder's parts (item 18): each part's text, then its value in
/// braces when one is chosen, then the text after the last part. A value that is not a
/// placeholder's word is dropped, as the form offers none.
fn compose(texts: &[String], values: &[String], tail: &str) -> String {
    let mut formula = String::new();
    for index in 0..texts.len().max(values.len()) {
        if let Some(text) = texts.get(index) {
            formula.push_str(text);
        }
        if let Some(placeholder) = values
            .get(index)
            .and_then(|value| Placeholder::ALL.into_iter().find(|p| p.word() == value))
        {
            formula.push('{');
            formula.push_str(placeholder.word());
            formula.push('}');
        }
    }
    formula.push_str(tail);
    formula
}

/// The builder's parts of `formula`: each placeholder with the text before it, and the
/// text after the last one. Braces that are no placeholder stay in the text, so
/// composing the parts again gives `formula` back.
fn decompose(formula: &str) -> (Vec<(String, Placeholder)>, String) {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = formula;
    'scan: while let Some(open) = rest.find('{') {
        let (before, from_brace) = rest.split_at(open);
        text.push_str(before);
        for placeholder in Placeholder::ALL {
            let mark = format!("{{{}}}", placeholder.word());
            if let Some(after) = from_brace.strip_prefix(mark.as_str()) {
                parts.push((std::mem::take(&mut text), placeholder));
                rest = after;
                continue 'scan;
            }
        }
        text.push('{');
        rest = from_brace.get(1..).unwrap_or("");
    }
    text.push_str(rest);
    (parts, text)
}

/// The fields the pattern form posts, as typed; the formula is composed from the
/// builder's parts.
#[derive(Debug, Clone, Default)]
pub(crate) struct PatternFields {
    csrf: String,
    row_version: i64,
    intent: String,
    name: String,
    description: String,
    formula: String,
    counters: [TypedCounter; 3],
}

impl PatternFields {
    /// The fields of a posted form. The builder's repeated `part_text` and `part_value`
    /// fields and `tail` make the formula; without them a posted `formula` is read.
    fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        let mut fields = Self::default();
        let mut texts = Vec::new();
        let mut values = Vec::new();
        let mut tail = None;
        for (key, value) in pairs {
            match key.as_str() {
                "csrf" => fields.csrf = value,
                // An unreadable version cannot be the stored one: the store refuses it as
                // stale.
                "row_version" => fields.row_version = value.trim().parse().unwrap_or(-1),
                "intent" => fields.intent = value,
                "name" => fields.name = value,
                "description" => fields.description = value,
                "formula" => fields.formula = value,
                "part_text" => texts.push(value),
                "part_value" => values.push(value),
                "tail" => tail = Some(value),
                other => {
                    let slot = match other.get(..2) {
                        Some("x_") => Slot::X,
                        Some("y_") => Slot::Y,
                        Some("z_") => Slot::Z,
                        // Not a field of the form: dropped.
                        _ => continue,
                    };
                    let name = other.get(2..).unwrap_or_default();
                    fields.typed_mut(slot).set(name, value);
                }
            }
        }
        if !texts.is_empty() || !values.is_empty() || tail.is_some() {
            fields.formula = compose(&texts, &values, tail.as_deref().unwrap_or_default());
        }
        fields
    }

    /// The fields of a stored pattern. A factory row without a formula of the library's
    /// shows the factory one in the reader's language, `shown_factory` (item 12).
    fn of(pattern: &Pattern, shown_factory: Option<String>) -> Self {
        let mut fields = Self {
            row_version: pattern.row_version,
            name: pattern.name.clone().unwrap_or_default(),
            description: pattern.description.clone().unwrap_or_default(),
            formula: shown_factory.unwrap_or_else(|| pattern.pattern.formula().to_owned()),
            ..Self::default()
        };
        for slot in Slot::ALL {
            *fields.typed_mut(slot) = TypedCounter::of(pattern.pattern.counter(slot));
        }
        fields
    }

    /// A new pattern: `{X}` counting up from 1, as Koha's "Number".
    fn blank() -> Self {
        let mut fields = Self {
            formula: "{X}".to_owned(),
            ..Self::default()
        };
        *fields.typed_mut(Slot::X) = TypedCounter {
            add: "1".to_owned(),
            every: "1".to_owned(),
            ceiling: "99999".to_owned(),
            reset_to: "1".to_owned(),
            ..TypedCounter::default()
        };
        fields
    }

    const fn typed(&self, slot: Slot) -> &TypedCounter {
        let [x, y, z] = &self.counters;
        match slot {
            Slot::X => x,
            Slot::Y => y,
            Slot::Z => z,
        }
    }

    fn typed_mut(&mut self, slot: Slot) -> &mut TypedCounter {
        let [x, y, z] = &mut self.counters;
        match slot {
            Slot::X => x,
            Slot::Y => y,
            Slot::Z => z,
        }
    }

    /// The pattern the fields describe, and whether its formula is the library's. On a
    /// factory row, an empty formula or the factory one, in Koha's words or in the
    /// reader's language (`shown_factory`), keeps the factory formula (item 12).
    fn pattern(
        &self,
        factory: Option<FactoryPattern>,
        shown_factory: Option<&str>,
    ) -> Result<(NumberingPattern, bool), PatternRefusal> {
        let mut counters = [None, None, None];
        for (slot, counter) in Slot::ALL.into_iter().zip(counters.iter_mut()) {
            *counter = self.typed(slot).counter(slot)?;
        }
        let typed = self.formula.trim();
        match factory {
            Some(factory)
                if typed.is_empty()
                    || typed == factory.formula()
                    || shown_factory.is_some_and(|shown| shown.trim() == typed) =>
            {
                NumberingPattern::new(factory.formula(), counters).map(|pattern| (pattern, false))
            }
            _ => NumberingPattern::new(typed, counters).map(|pattern| (pattern, true)),
        }
    }
}

/// Where a refusal shows on the form.
const fn refusal_place(refusal: &SerialRefusal) -> (&'static str, Option<Slot>) {
    match refusal {
        SerialRefusal::BadName | SerialRefusal::NameTaken => ("name", None),
        SerialRefusal::BadDescription => ("description", None),
        SerialRefusal::Pattern(
            PatternRefusal::MissingCounter(slot)
            | PatternRefusal::BadStep(slot)
            | PatternRefusal::OutOfRange(slot),
        ) => ("counter", Some(*slot)),
        SerialRefusal::Pattern(_) => ("formula", None),
        SerialRefusal::Rule(_) | SerialRefusal::Unknown | SerialRefusal::Stale => ("form", None),
    }
}

/// The message of a refusal, with the word in braces it is about.
fn refusal_text(t: &I18n, refusal: &SerialRefusal) -> String {
    match refusal {
        SerialRefusal::Pattern(PatternRefusal::UnknownPlaceholder(word)) => {
            t.get_with(refusal.message_key(), "word", word)
        }
        _ => t.get(refusal.message_key()),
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

const fn slot_names(slot: Slot) -> (&'static str, &'static str) {
    match slot {
        Slot::X => ("x", "X"),
        Slot::Y => ("y", "Y"),
        Slot::Z => ("z", "Z"),
    }
}

/// The name of a placeholder in the builder's lists: a counter with its label, when
/// it has one, or a part of the publication date.
fn placeholder_label(t: &I18n, placeholder: Placeholder, counters: &[CounterFields]) -> String {
    let key = match placeholder {
        Placeholder::Counter(slot) => {
            let letter = slot_names(slot).1;
            let counter = t.get_with("serial-counter", "letter", letter);
            let label = counters
                .iter()
                .find(|fields| fields.letter == letter)
                .and_then(|fields| {
                    Some(fields.label.trim())
                        .filter(|label| !label.is_empty())
                        .or(fields.label_hint.as_deref())
                });
            return label.map_or(counter.clone(), |label| {
                t.get_texts(
                    "serial-value-counter-named",
                    &[("counter", counter.as_str()), ("label", label)],
                )
            });
        }
        Placeholder::Day => "serial-value-day",
        Placeholder::DayName => "serial-value-day-name",
        Placeholder::Month => "serial-value-month",
        Placeholder::MonthName => "serial-value-month-name",
        Placeholder::Year => "serial-value-year",
    };
    t.get(key)
}

/// Rows the builder offers beyond the formula's own parts, so a part can be added.
const SPARE_PARTS: usize = 2;

/// The builder's rows for `formula` (item 18), with spare empty rows, and the text after
/// the last part.
fn builder_parts(
    t: &I18n,
    formula: &str,
    counters: &[CounterFields],
) -> (Vec<FormulaPart>, String) {
    let (parts, tail) = decompose(formula);
    let rows = parts.len() + SPARE_PARTS;
    let labels: Vec<(Placeholder, String)> = Placeholder::ALL
        .into_iter()
        .map(|placeholder| (placeholder, placeholder_label(t, placeholder, counters)))
        .collect();
    let parts = (0..rows)
        .map(|index| {
            let (text, chosen) = parts
                .get(index)
                .map_or((String::new(), None), |(text, placeholder)| {
                    (text.clone(), Some(*placeholder))
                });
            let nothing = ContentChoice {
                value: String::new(),
                label: t.get("serial-value-none"),
                selected: chosen.is_none(),
            };
            let choices = std::iter::once(nothing)
                .chain(labels.iter().map(|(placeholder, label)| ContentChoice {
                    value: placeholder.word().to_owned(),
                    label: label.clone(),
                    selected: chosen == Some(*placeholder),
                }))
                .collect();
            FormulaPart {
                number: (index + 1).to_string(),
                text,
                choices,
            }
        })
        .collect();
    (parts, tail)
}

/// What the form shows besides the fields.
struct Shown {
    sample: Option<String>,
    refused: Option<SerialRefusal>,
}

/// The form, new when `stored` is none (item 18).
fn form_page(
    state: &AppState,
    session: &ActiveSession,
    stored: Option<&Pattern>,
    fields: &PatternFields,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let factory = stored.and_then(|pattern| pattern.factory);
    let (place, refused_slot) = shown.refused.as_ref().map_or(("", None), refusal_place);
    let message = shown
        .refused
        .as_ref()
        .map(|refusal| refusal_text(t, refusal));
    let counters: Vec<CounterFields> = Slot::ALL
        .into_iter()
        .map(|slot| {
            let typed = fields.typed(slot).clone();
            let (field, letter) = slot_names(slot);
            let chosen = CounterDisplay::from_name(&typed.display);
            CounterFields {
                slot: field,
                letter,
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
                refused: (refused_slot == Some(slot))
                    .then(|| message.clone())
                    .flatten(),
            }
        })
        .collect();
    let (parts, tail) = builder_parts(t, &fields.formula, &counters);
    let status = if shown.refused.is_some() {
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
        formula: fields.formula.clone(),
        parts,
        tail,
        counters,
        sample: shown.sample,
        refused: if refused_slot.is_some() {
            None
        } else {
            message
        },
        refused_at: place,
    });
    (status, body).into_response()
}

/// The sample of `pattern` as the reader sees it: a factory formula in their language.
fn sample_of(
    state: &AppState,
    pattern: &NumberingPattern,
    factory: Option<FactoryPattern>,
    own: bool,
) -> String {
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
    shown.sample(today(state), &FluentCalendar(t))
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
            let fields = PatternFields::blank();
            let sample = fields
                .pattern(None, None)
                .ok()
                .map(|(pattern, own)| sample_of(&state, &pattern, None, own));
            form_page(
                &state,
                &session,
                None,
                &fields,
                Shown {
                    sample,
                    refused: None,
                },
            )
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
            let sample = Some(sample_of(
                &state,
                &pattern.pattern,
                pattern.factory,
                pattern.own_formula,
            ));
            form_page(
                &state,
                &session,
                Some(&pattern),
                &fields,
                Shown {
                    sample,
                    refused: None,
                },
            )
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
    fields: PatternFields,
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
    let factory = existing.as_ref().and_then(|pattern| pattern.factory);
    let shown_factory = factory.map(|factory| factory_text(&state.inner.i18n, factory, "-formula"));
    let (pattern, own_formula) = match fields.pattern(factory, shown_factory.as_deref()) {
        Ok(built) => built,
        Err(refusal) => {
            let shown = Shown {
                sample: None,
                refused: Some(SerialRefusal::Pattern(refusal)),
            };
            return form_page(&state, &session, existing.as_ref(), &fields, shown);
        }
    };
    let sample = Some(sample_of(&state, &pattern, factory, own_formula));
    if fields.intent == "preview" {
        return form_page(
            &state,
            &session,
            existing.as_ref(),
            &fields,
            Shown {
                sample,
                refused: None,
            },
        );
    }
    let name = fields.name.trim();
    let description = fields.description.trim();
    let command = SerialCommand::SavePattern {
        id: existing
            .as_ref()
            .map(|pattern| (pattern.id, fields.row_version)),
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
            let shown = Shown {
                sample,
                refused: Some(refusal),
            };
            form_page(&state, &session, existing.as_ref(), &fields, shown)
        }
        Err(Err(response)) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter(add: &str, every: &str, ceiling: &str, reset_to: &str) -> TypedCounter {
        TypedCounter {
            add: add.to_owned(),
            every: every.to_owned(),
            ceiling: ceiling.to_owned(),
            reset_to: reset_to.to_owned(),
            display: "season".to_owned(),
            label: " Estação ".to_owned(),
        }
    }

    #[test]
    fn an_empty_counter_is_none_and_a_full_one_is_read() {
        assert_eq!(counter("", " ", "", "").counter(Slot::Y), Ok(None));
        let read = counter("1", "1", "3", "0")
            .counter(Slot::X)
            .unwrap()
            .unwrap();
        assert_eq!(read.display, CounterDisplay::Season);
        assert_eq!(read.label.as_deref(), Some("Estação"));
        assert_eq!(
            (read.add, read.every, read.ceiling, read.reset_to),
            (1, 1, 3, 0)
        );
    }

    #[test]
    fn a_half_filled_or_unreadable_counter_is_refused_on_its_slot() {
        assert_eq!(
            counter("1", "", "3", "0").counter(Slot::Z),
            Err(PatternRefusal::MissingCounter(Slot::Z))
        );
        assert_eq!(
            counter("1", "x", "3", "0").counter(Slot::Y),
            Err(PatternRefusal::OutOfRange(Slot::Y))
        );
    }

    #[test]
    fn the_factory_formula_in_either_language_keeps_the_factory_row() {
        let mut fields = PatternFields::blank();
        fields.formula = String::new();
        let factory = Some(FactoryPattern::Number);
        let (pattern, own) = fields.pattern(factory, Some("Nº {X}")).unwrap();
        assert_eq!((pattern.formula(), own), ("No. {X}", false));
        assert_eq!(fields.pattern(None, None), Err(PatternRefusal::BadFormula));
        for same in ["Nº {X}", "No. {X}"] {
            fields.formula = same.to_owned();
            let (_, own) = fields.pattern(factory, Some("Nº {X}")).unwrap();
            assert!(!own, "{same}");
        }
        fields.formula = "n. {X}".to_owned();
        let (pattern, own) = fields.pattern(factory, Some("Nº {X}")).unwrap();
        assert_eq!((pattern.formula(), own), ("n. {X}", true));
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_builder_parts_compose_the_formula() {
        let fields = PatternFields::from_pairs(pairs(&[
            ("part_text", "Vol. "),
            ("part_value", "X"),
            ("part_text", ", n. "),
            ("part_value", "Y"),
            ("part_text", " ("),
            ("part_value", "MonthName"),
            ("part_text", ""),
            ("part_value", ""),
            ("part_text", "/"),
            ("part_value", "Nonsense"),
            ("tail", ")"),
            ("y_add", "1"),
            ("y_reset", "1"),
        ]));
        assert_eq!(fields.formula, "Vol. {X}, n. {Y} ({MonthName}/)");
        assert_eq!(fields.typed(Slot::Y).add, "1");
        assert_eq!(fields.typed(Slot::Y).reset_to, "1");
    }

    #[test]
    fn a_posted_formula_is_read_when_the_builder_is_not_posted() {
        let fields =
            PatternFields::from_pairs(pairs(&[("formula", "{X} {Y}"), ("row_version", "x")]));
        assert_eq!(fields.formula, "{X} {Y}");
        assert_eq!(fields.row_version, -1);
    }

    #[test]
    fn decomposing_and_composing_give_the_formula_back() {
        for formula in [
            "Vol. {X}, No. {Y}, Issue {Z}",
            "{X} {Y}",
            "{Day} de {MonthName} de {Year}",
            "no placeholder",
            "{Foo} {X",
            "{DayName}{Day}{",
            "",
        ] {
            let (parts, tail) = decompose(formula);
            let texts: Vec<String> = parts.iter().map(|(text, _)| text.clone()).collect();
            let values: Vec<String> = parts
                .iter()
                .map(|(_, placeholder)| placeholder.word().to_owned())
                .collect();
            assert_eq!(compose(&texts, &values, &tail), formula);
        }
        let (parts, tail) = decompose("Vol. {X}, No. {Y}");
        assert_eq!(
            parts,
            vec![
                ("Vol. ".to_owned(), Placeholder::Counter(Slot::X)),
                (", No. ".to_owned(), Placeholder::Counter(Slot::Y)),
            ]
        );
        assert_eq!(tail, "");
    }
}
