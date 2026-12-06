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
    ContentChoice, CounterFields, I18n, SerialRowLine, StaffSerialPatternForm,
};
use jiff::civil::Date;
use serde::Deserialize;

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
}

/// The fields the pattern form posts, as typed.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct PatternFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    intent: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    formula: String,
    #[serde(default)]
    x_label: String,
    #[serde(default)]
    x_add: String,
    #[serde(default)]
    x_every: String,
    #[serde(default)]
    x_ceiling: String,
    #[serde(default)]
    x_reset: String,
    #[serde(default)]
    x_display: String,
    #[serde(default)]
    y_label: String,
    #[serde(default)]
    y_add: String,
    #[serde(default)]
    y_every: String,
    #[serde(default)]
    y_ceiling: String,
    #[serde(default)]
    y_reset: String,
    #[serde(default)]
    y_display: String,
    #[serde(default)]
    z_label: String,
    #[serde(default)]
    z_add: String,
    #[serde(default)]
    z_every: String,
    #[serde(default)]
    z_ceiling: String,
    #[serde(default)]
    z_reset: String,
    #[serde(default)]
    z_display: String,
}

impl PatternFields {
    /// The fields of a stored pattern; a factory row with no text of the library's shows
    /// the name and formula empty (item 12).
    fn of(pattern: &Pattern) -> Self {
        let mut fields = Self {
            row_version: pattern.row_version,
            name: pattern.name.clone().unwrap_or_default(),
            description: pattern.description.clone().unwrap_or_default(),
            formula: if pattern.own_formula || pattern.factory.is_none() {
                pattern.pattern.formula().to_owned()
            } else {
                String::new()
            },
            ..Self::default()
        };
        for slot in Slot::ALL {
            fields.set_counter(slot, TypedCounter::of(pattern.pattern.counter(slot)));
        }
        fields
    }

    /// A new pattern: `{X}` counting up from 1, as Koha's "Number".
    fn blank() -> Self {
        let mut fields = Self {
            formula: "{X}".to_owned(),
            ..Self::default()
        };
        fields.set_counter(
            Slot::X,
            TypedCounter {
                add: "1".to_owned(),
                every: "1".to_owned(),
                ceiling: "99999".to_owned(),
                reset_to: "1".to_owned(),
                ..TypedCounter::default()
            },
        );
        fields
    }

    fn typed(&self, slot: Slot) -> TypedCounter {
        let (label, add, every, ceiling, reset_to, display) = match slot {
            Slot::X => (
                &self.x_label,
                &self.x_add,
                &self.x_every,
                &self.x_ceiling,
                &self.x_reset,
                &self.x_display,
            ),
            Slot::Y => (
                &self.y_label,
                &self.y_add,
                &self.y_every,
                &self.y_ceiling,
                &self.y_reset,
                &self.y_display,
            ),
            Slot::Z => (
                &self.z_label,
                &self.z_add,
                &self.z_every,
                &self.z_ceiling,
                &self.z_reset,
                &self.z_display,
            ),
        };
        TypedCounter {
            label: label.clone(),
            add: add.clone(),
            every: every.clone(),
            ceiling: ceiling.clone(),
            reset_to: reset_to.clone(),
            display: display.clone(),
        }
    }

    fn set_counter(&mut self, slot: Slot, typed: TypedCounter) {
        let fields = match slot {
            Slot::X => [
                &mut self.x_label,
                &mut self.x_add,
                &mut self.x_every,
                &mut self.x_ceiling,
                &mut self.x_reset,
                &mut self.x_display,
            ],
            Slot::Y => [
                &mut self.y_label,
                &mut self.y_add,
                &mut self.y_every,
                &mut self.y_ceiling,
                &mut self.y_reset,
                &mut self.y_display,
            ],
            Slot::Z => [
                &mut self.z_label,
                &mut self.z_add,
                &mut self.z_every,
                &mut self.z_ceiling,
                &mut self.z_reset,
                &mut self.z_display,
            ],
        };
        let values = [
            typed.label,
            typed.add,
            typed.every,
            typed.ceiling,
            typed.reset_to,
            typed.display,
        ];
        for (field, value) in fields.into_iter().zip(values) {
            *field = value;
        }
    }

    /// The pattern the fields describe, and whether its formula is the library's: an
    /// empty formula on a factory row keeps the factory one (item 12).
    fn pattern(
        &self,
        factory: Option<FactoryPattern>,
    ) -> Result<(NumberingPattern, bool), PatternRefusal> {
        let mut counters = [None, None, None];
        for (slot, counter) in Slot::ALL.into_iter().zip(counters.iter_mut()) {
            *counter = self.typed(slot).counter(slot)?;
        }
        let typed = self.formula.trim();
        match factory {
            Some(factory) if typed.is_empty() => {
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
    let counters = Slot::ALL
        .into_iter()
        .map(|slot| {
            let typed = fields.typed(slot);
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
        formula_hint: factory.map(|factory| factory_text(t, factory, "-formula")),
        placeholders: Placeholder::ALL.map(Placeholder::word).to_vec(),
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
                .pattern(None)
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
            let fields = PatternFields::of(&pattern);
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
    Form(fields): Form<PatternFields>,
) -> Response {
    save(state, headers, None, fields).await
}

/// `POST /equipe/periodicos/padroes/{id}`: rewrites a pattern, or shows its sample.
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<PatternFields>,
) -> Response {
    save(state, headers, Some(id), fields).await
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
    let (pattern, own_formula) = match fields.pattern(factory) {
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
    fn an_empty_formula_keeps_the_factory_one_only_on_a_factory_row() {
        let mut fields = PatternFields::blank();
        fields.formula = String::new();
        let (pattern, own) = fields.pattern(Some(FactoryPattern::Number)).unwrap();
        assert_eq!((pattern.formula(), own), ("No. {X}", false));
        assert_eq!(fields.pattern(None), Err(PatternRefusal::BadFormula));
        fields.formula = "n. {X}".to_owned();
        let (pattern, own) = fields.pattern(Some(FactoryPattern::Number)).unwrap();
        assert_eq!((pattern.formula(), own), ("n. {X}", true));
    }
}
