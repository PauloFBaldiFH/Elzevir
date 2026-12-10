// SPDX-License-Identifier: GPL-3.0-or-later
//! The frequency form and the frequencies' lines of the list
//! (docs/specs/serials/frequencies-and-patterns.md, items 1 to 5, 16 and 17).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::serials::{
    Frequency, FrequencyDraft, SerialCommand, SerialRefusal, SerialSettings,
};
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::frequency::{Count, FrequencyRule, RuleRefusal, Several, TimeUnit};
use elzevir_web_templates::{ContentChoice, I18n, SerialRowLine, StaffSerialFrequencyForm};
use serde::Deserialize;

use super::{Kind, change, open, saved};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const FREQUENCIES: &str = Kind::Frequencies.base();

const UNITS: [TimeUnit; 4] = [
    TimeUnit::Day,
    TimeUnit::Week,
    TimeUnit::Month,
    TimeUnit::Year,
];

/// The name shown for `frequency`: the library's, or the factory one in the reader's
/// language (item 5).
pub(crate) fn frequency_name(t: &I18n, frequency: &Frequency) -> String {
    frequency.name.clone().unwrap_or_else(|| {
        frequency.factory.map_or_else(String::new, |factory| {
            t.get(&format!("serial-frequency-{}", factory.key()))
        })
    })
}

/// `rule` in words, such as "1 issue every 3 months" (item 16).
pub(crate) fn rule_text(t: &I18n, rule: FrequencyRule) -> String {
    match rule {
        FrequencyRule::Irregular => t.get("serial-rule-irregular"),
        FrequencyRule::IssuesPerUnit { unit, issues } => t.get_numbers(
            &format!("serial-rule-per-{}", unit.as_str()),
            &[("count", u64::from(issues.get()))],
        ),
        FrequencyRule::OneEvery { unit, units } => t.get_numbers(
            &format!("serial-rule-every-{}", unit.as_str()),
            &[("count", u64::from(units.get()))],
        ),
    }
}

/// Every frequency, in the library's order.
pub(crate) async fn read(
    settings: &Arc<dyn SerialSettings>,
) -> Result<Vec<Frequency>, Box<Response>> {
    let settings = Arc::clone(settings);
    match tokio::task::spawn_blocking(move || settings.frequencies()).await {
        Ok(Ok(rows)) => Ok(rows),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `frequency` as a line of the list (item 16).
pub(crate) fn line(t: &I18n, frequency: &Frequency) -> SerialRowLine {
    SerialRowLine {
        id: frequency.id.0,
        url: format!("{FREQUENCIES}/{}", frequency.id.0),
        name: frequency_name(t, frequency),
        rule: rule_text(t, frequency.rule),
        sample: String::new(),
        retired: frequency.state == RowState::Retired,
        uses: String::new(),
        first: false,
        last: false,
    }
}

/// The fields the frequency form posts, as typed.
#[derive(Deserialize, Default)]
pub(crate) struct FrequencyFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    rule: String,
    #[serde(default)]
    per_unit: String,
    #[serde(default)]
    every: String,
    #[serde(default)]
    unit: String,
}

impl FrequencyFields {
    /// The fields of a stored frequency; a factory row with no name of the library's shows
    /// the name field empty (item 5).
    fn of(frequency: &Frequency) -> Self {
        let (rule, per_unit, every, unit) = match frequency.rule {
            FrequencyRule::Irregular => ("irregular", String::new(), String::new(), None),
            FrequencyRule::IssuesPerUnit { unit, issues } => (
                "per-unit",
                issues.get().to_string(),
                String::new(),
                Some(unit),
            ),
            FrequencyRule::OneEvery { unit, units } => {
                ("every", String::new(), units.get().to_string(), Some(unit))
            }
        };
        Self {
            csrf: String::new(),
            row_version: frequency.row_version,
            name: frequency.name.clone().unwrap_or_default(),
            rule: rule.to_owned(),
            per_unit,
            every,
            unit: unit.unwrap_or(TimeUnit::Month).as_str().to_owned(),
        }
    }

    /// A new frequency: one issue per month.
    fn blank() -> Self {
        Self {
            rule: "every".to_owned(),
            every: "1".to_owned(),
            unit: TimeUnit::Month.as_str().to_owned(),
            ..Self::default()
        }
    }

    /// The rule the fields describe (items 1 and 2).
    fn rule(&self) -> Result<FrequencyRule, RuleRefusal> {
        let count = |typed: &str| {
            typed
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(Count::new)
                .ok_or(RuleRefusal::BadCount)
        };
        let unit = || TimeUnit::from_name(&self.unit).ok_or(RuleRefusal::UnknownUnit);
        match self.rule.as_str() {
            "irregular" => Ok(FrequencyRule::Irregular),
            "per-unit" => Ok(FrequencyRule::IssuesPerUnit {
                unit: unit()?,
                issues: Several::new(count(&self.per_unit)?).ok_or(RuleRefusal::BadCount)?,
            }),
            "every" => Ok(FrequencyRule::OneEvery {
                unit: unit()?,
                units: count(&self.every)?,
            }),
            _ => Err(RuleRefusal::BadCount),
        }
    }
}

/// Fluent key of a unit's name in the form's list.
const fn unit_key(unit: TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Day => "serial-unit-day",
        TimeUnit::Week => "serial-unit-week",
        TimeUnit::Month => "serial-unit-month",
        TimeUnit::Year => "serial-unit-year",
    }
}

/// The form, new when `stored` is none (item 17).
fn form_page(
    state: &AppState,
    session: &ActiveSession,
    stored: Option<&Frequency>,
    fields: FrequencyFields,
    refused: Option<String>,
) -> Response {
    let t = &state.inner.i18n;
    let rule = match fields.rule.as_str() {
        "irregular" => "irregular",
        "per-unit" => "per-unit",
        _ => "every",
    };
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSerialFrequencyForm {
        t,
        csrf: &session.csrf,
        heading_key: if stored.is_some() {
            "serial-frequency-edit"
        } else {
            "serial-frequency-new"
        },
        action: stored.map_or_else(
            || FREQUENCIES.to_owned(),
            |frequency| format!("{FREQUENCIES}/{}", frequency.id.0),
        ),
        delete: stored.map(|frequency| format!("{FREQUENCIES}/{}/apagar", frequency.id.0)),
        row_version: fields.row_version,
        name_hint: stored
            .and_then(|frequency| frequency.factory)
            .map(|factory| t.get(&format!("serial-frequency-{}", factory.key()))),
        name: fields.name,
        rule,
        per_unit: fields.per_unit,
        every: fields.every,
        units: UNITS
            .into_iter()
            .map(|unit| ContentChoice {
                value: unit.as_str().to_owned(),
                label: t.get(unit_key(unit)),
                selected: unit.as_str() == fields.unit,
            })
            .collect(),
        refused,
    });
    (status, body).into_response()
}

/// The stored frequency `id`, or the answer that ends the request.
async fn stored(settings: &Arc<dyn SerialSettings>, id: i64) -> Result<Frequency, Box<Response>> {
    read(settings)
        .await?
        .into_iter()
        .find(|frequency| frequency.id.0 == id)
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
}

/// `GET /equipe/periodicos/frequencias/nova`: an empty form.
pub(crate) async fn new_form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => form_page(&state, &session, None, FrequencyFields::blank(), None),
        Err(response) => *response,
    }
}

/// `GET /equipe/periodicos/frequencias/{id}`: a stored frequency to edit.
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
        Ok(frequency) => {
            let fields = FrequencyFields::of(&frequency);
            form_page(&state, &session, Some(&frequency), fields, None)
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/periodicos/frequencias`: creates a frequency.
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<FrequencyFields>,
) -> Response {
    save(state, headers, None, fields).await
}

/// `POST /equipe/periodicos/frequencias/{id}`: rewrites a frequency.
pub(crate) async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<FrequencyFields>,
) -> Response {
    save(state, headers, Some(id), fields).await
}

async fn save(
    state: AppState,
    headers: HeaderMap,
    id: Option<i64>,
    fields: FrequencyFields,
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
            Ok(frequency) => Some(frequency),
            Err(response) => return *response,
        },
        None => None,
    };
    let t = &state.inner.i18n;
    let name = fields.name.trim();
    let draft = fields.rule().map(|rule| FrequencyDraft {
        name: (!name.is_empty()).then(|| name.to_owned()),
        rule,
    });
    let outcome = match draft {
        Ok(draft) => {
            let command = SerialCommand::SaveFrequency {
                id: existing
                    .as_ref()
                    .map(|frequency| (frequency.id, fields.row_version)),
                draft,
            };
            change(&settings, &session, command).await
        }
        Err(refusal) => Err(Ok(SerialRefusal::Rule(refusal))),
    };
    match outcome {
        Ok(()) => saved(Kind::Frequencies),
        Err(Ok(refusal)) => {
            let message = t.get(refusal.message_key());
            form_page(&state, &session, existing.as_ref(), fields, Some(message))
        }
        Err(Err(response)) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::serials::FrequencyId;

    fn fields(rule: &str, per_unit: &str, every: &str, unit: &str) -> FrequencyFields {
        FrequencyFields {
            rule: rule.to_owned(),
            per_unit: per_unit.to_owned(),
            every: every.to_owned(),
            unit: unit.to_owned(),
            ..FrequencyFields::default()
        }
    }

    #[test]
    fn the_form_gives_one_of_the_three_rules() {
        assert_eq!(
            fields("irregular", "", "", "").rule(),
            Ok(FrequencyRule::Irregular)
        );
        let rule = fields("every", "7", " 3 ", "month").rule().unwrap();
        assert_eq!(FrequencyFields::of(&frequency(rule)).every, "3");
        assert_eq!(rule.to_koha(), (Some(TimeUnit::Month), 1, 3));
        let rule = fields("per-unit", "2", "9", "day").rule().unwrap();
        assert_eq!(rule.to_koha(), (Some(TimeUnit::Day), 2, 1));
    }

    #[test]
    fn counts_and_units_out_of_range_are_refused() {
        for (rule, per_unit, every, unit, refusal) in [
            ("per-unit", "1", "", "day", RuleRefusal::BadCount),
            ("per-unit", "100", "", "day", RuleRefusal::BadCount),
            ("every", "", "0", "week", RuleRefusal::BadCount),
            ("every", "", "x", "week", RuleRefusal::BadCount),
            ("every", "", "2", "decade", RuleRefusal::UnknownUnit),
            ("both", "2", "2", "week", RuleRefusal::BadCount),
        ] {
            assert_eq!(
                fields(rule, per_unit, every, unit).rule(),
                Err(refusal),
                "{rule} {per_unit} {every} {unit}"
            );
        }
    }

    fn frequency(rule: FrequencyRule) -> Frequency {
        Frequency {
            id: FrequencyId(1),
            factory: None,
            name: Some("Synthetic".to_owned()),
            rule,
            state: RowState::InUse,
            row_version: 1,
        }
    }
}
