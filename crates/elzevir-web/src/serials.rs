// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the serial frequencies (docs/specs/serials/frequencies-and-patterns.md,
//! items 1 to 5, 13, 14, 16, 17 and 19).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::serials::{
    Frequency, FrequencyDraft, FrequencyId, SerialCommand, SerialRefusal, SerialRow,
    SerialSettings, SerialSettingsError,
};
use elzevir_app::staff::Permission;
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::frequency::{Count, FrequencyRule, RuleRefusal, Several, TimeUnit};
use elzevir_web_templates::{
    ContentChoice, I18n, SerialRowLine, StaffSerialFrequencies, StaffSerialFrequencyForm,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const FREQUENCIES: &str = "/equipe/periodicos/frequencias";

const UNITS: [TimeUnit; 4] = [
    TimeUnit::Day,
    TimeUnit::Week,
    TimeUnit::Month,
    TimeUnit::Year,
];

/// The signed-in staff member who may manage the frequencies and the settings, or the
/// answer that ends the request (item 19).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn SerialSettings>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(settings) = state.serials.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::SerialSettings) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, settings))
}

/// The name shown for `frequency`: the library's, or the factory one in the reader's
/// language (item 5).
fn frequency_name(t: &I18n, frequency: &Frequency) -> String {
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

async fn frequencies(settings: &Arc<dyn SerialSettings>) -> Result<Vec<Frequency>, Box<Response>> {
    let settings = Arc::clone(settings);
    match tokio::task::spawn_blocking(move || settings.frequencies()).await {
        Ok(Ok(rows)) => Ok(rows),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

async fn list_page(
    state: &AppState,
    session: &ActiveSession,
    settings: &Arc<dyn SerialSettings>,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let rows = match frequencies(settings).await {
        Ok(rows) => rows,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let count = rows.len();
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSerialFrequencies {
        t,
        csrf: &session.csrf,
        rows: rows
            .iter()
            .enumerate()
            .map(|(index, frequency)| SerialRowLine {
                id: frequency.id.0,
                url: format!("{FREQUENCIES}/{}", frequency.id.0),
                name: frequency_name(t, frequency),
                rule: rule_text(t, frequency.rule),
                retired: frequency.state == RowState::Retired,
                first: index == 0,
                last: index + 1 == count,
            })
            .collect(),
        notice,
        refused,
    });
    (status, body).into_response()
}

/// Query string of the list: what the last change did.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/periodicos/frequencias`: the list (item 16).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_deref() {
        Some("salva") => Some(t.get("serial-frequency-saved")),
        Some("apagada") => Some(t.get("serial-frequency-deleted")),
        Some("retirada") => Some(t.get("serial-frequency-retired")),
        Some("reativada") => Some(t.get("serial-frequency-restored")),
        _ => None,
    };
    list_page(&state, &session, &settings, notice, None).await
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
    frequencies(settings)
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

/// The message of a refusal.
fn refusal_text(t: &I18n, refusal: &SerialRefusal) -> String {
    t.get(refusal.message_key())
}

/// Sends `command` to the writer as the signed-in staff member.
async fn change(
    settings: &Arc<dyn SerialSettings>,
    session: &ActiveSession,
    command: SerialCommand,
) -> Result<(), Result<SerialRefusal, Box<Response>>> {
    let settings = Arc::clone(settings);
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || settings.change(actor, command)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(SerialSettingsError::Refused(refusal))) => Err(Ok(refusal)),
        Ok(Err(SerialSettingsError::Busy)) => Err(Err(Box::new(
            (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response(),
        ))),
        Ok(Err(SerialSettingsError::Unavailable(_))) | Err(_) => Err(Err(Box::new(
            StatusCode::SERVICE_UNAVAILABLE.into_response(),
        ))),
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
        Ok(()) => Redirect::to(&format!("{FREQUENCIES}?feito=salva")).into_response(),
        Err(Ok(refusal)) => {
            let message = refusal_text(t, &refusal);
            form_page(&state, &session, existing.as_ref(), fields, Some(message))
        }
        Err(Err(response)) => *response,
    }
}

/// The fields of a row's buttons on the list.
#[derive(Deserialize)]
pub(crate) struct ActionFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    action: String,
}

/// `POST /equipe/periodicos/frequencias/{id}/acao`: moves, retires or brings back a row
/// (items 13 and 16).
pub(crate) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ActionFields>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row = SerialRow::Frequency(FrequencyId(id));
    let (command, done) = match fields.action.as_str() {
        "up" => (SerialCommand::Move { row, up: true }, None),
        "down" => (SerialCommand::Move { row, up: false }, None),
        "retire" => (
            SerialCommand::SetState {
                row,
                state: RowState::Retired,
            },
            Some("retirada"),
        ),
        "restore" => (
            SerialCommand::SetState {
                row,
                state: RowState::InUse,
            },
            Some("reativada"),
        ),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    after(&state, &session, &settings, command, done).await
}

/// The form token of the delete button.
#[derive(Deserialize)]
pub(crate) struct TokenField {
    #[serde(default)]
    csrf: String,
}

/// `POST /equipe/periodicos/frequencias/{id}/apagar`: deletes a row (item 14).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<TokenField>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = SerialCommand::Delete {
        row: SerialRow::Frequency(FrequencyId(id)),
    };
    after(&state, &session, &settings, command, Some("apagada")).await
}

/// Applies `command`, then shows the list: with `done` as its notice, or the refusal.
async fn after(
    state: &AppState,
    session: &ActiveSession,
    settings: &Arc<dyn SerialSettings>,
    command: SerialCommand,
    done: Option<&str>,
) -> Response {
    match change(settings, session, command).await {
        Ok(()) => {
            let target = done.map_or_else(
                || FREQUENCIES.to_owned(),
                |done| format!("{FREQUENCIES}?feito={done}"),
            );
            Redirect::to(&target).into_response()
        }
        Err(Ok(refusal)) => {
            let message = refusal_text(&state.inner.i18n, &refusal);
            list_page(state, session, settings, None, Some(message)).await
        }
        Err(Err(response)) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
