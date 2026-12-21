// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's policy choices under Administration
//! (docs/specs/operations/policy-choices.md, items 17 to 21): each choice of the registry
//! with its value in force and its source, what saving the other value would touch, the
//! last change with its undo, and the History.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError,
    CirculationSettingsRefusal, CirculationSettingsStore, Impact, LastChange, LoggedChange,
    in_force, last_change,
};
use elzevir_app::staff::Permission;
use elzevir_data::policy_choice::{Channel, ChoiceInfo, Moment};
use elzevir_domain::policy::{CirculationPolicy, CirculationRow, Source};
use elzevir_web_templates::{ChoiceGroupShown, ChoiceShown, I18n, StaffCirculationChoices};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PAGE: &str = "/equipe/admin/escolhas";

/// Whether the staff bar offers the page: every choice of the registry is changed with
/// the Administration permission (a test below keeps that true until a choice names
/// another).
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.circulation_settings.is_some() && session.identity.can(Permission::Administration)
}

/// The signed-in administrator and the choices, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CirculationSettingsStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.circulation_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Administration) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::Administration,
        ])));
    }
    Ok((session, store))
}

/// A value as read: yes, no, or the file's or Koha's when nothing is saved.
fn value_text(t: &I18n, value: Option<ChoiceValue>) -> String {
    match value {
        Some(ChoiceValue::Boolean(true)) => t.get("choice-yes"),
        Some(ChoiceValue::Boolean(false)) => t.get("choice-no"),
        None => t.get("choice-unsaved"),
    }
}

/// A choice and a value, as a History line names them (item 21).
pub(crate) fn said(t: &I18n, choice: ChoiceKey, value: Option<ChoiceValue>) -> String {
    t.get_texts(
        "choice-said",
        &[
            ("choice", &t.get(choice.info().question)),
            ("value", &value_text(t, value)),
        ],
    )
}

/// Choices and values, as one History line names them.
pub(crate) fn said_all(t: &I18n, choices: &[(ChoiceKey, Option<ChoiceValue>)]) -> String {
    choices
        .iter()
        .map(|(choice, value)| said(t, *choice, *value))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Where the value in force comes from (item 17).
fn source_text(t: &I18n, value: ChoiceValue, source: Source) -> String {
    let value = value_text(t, Some(value));
    match source {
        Source::KohaDefault => t.get_with("choice-source-koha", "value", &value),
        Source::File(key) => t.get_texts("choice-source-file", &[("value", &value), ("key", key)]),
        Source::Institution { row_version } => t.get_texts(
            "choice-source-institution",
            &[("value", &value), ("version", &row_version.to_string())],
        ),
    }
}

const fn channel_key(channel: Channel) -> &'static str {
    match channel {
        Channel::Desk => "choice-channel-desk",
        Channel::Opac => "choice-channel-opac",
        Channel::Api => "choice-channel-api",
        Channel::Sip2 => "choice-channel-sip2",
        Channel::PeriodicRun => "choice-channel-periodic-run",
    }
}

/// Where the choice decides and when a saved value applies.
fn applies_text(t: &I18n, info: &ChoiceInfo) -> String {
    let channels = info
        .consumers
        .iter()
        .map(|channel| t.get(channel_key(*channel)))
        .collect::<Vec<_>>()
        .join(", ");
    let moment = match info.moment {
        Moment::NextOperations => "choice-moment-next-operations",
    };
    t.get_with(moment, "channels", &channels)
}

/// What saving the other value would touch (item 19).
fn preview_text(t: &I18n, impact: Impact) -> String {
    let (key, loans, patrons) = match impact {
        Impact::LoansPastEnrolment { loans, patrons } => {
            ("choice-preview-past-enrolment", loans, patrons)
        }
        Impact::LoansAtEnrolmentEnd { loans, patrons } => {
            ("choice-preview-at-enrolment-end", loans, patrons)
        }
    };
    t.get_numbers(key, &[("loans", loans), ("patrons", patrons)])
}

/// The last change and the form that undoes it: saving the value it replaced, or
/// emptying the column when it replaced none (item 20).
fn last_text(t: &I18n, last: &LastChange) -> (String, (&'static str, &'static str)) {
    let when = last.at.as_deref().map_or_else(
        || t.get("history-unknown-time"),
        |at| {
            format!(
                "{} {} UTC",
                at.get(..10).unwrap_or(at),
                at.get(11..16).unwrap_or("")
            )
        },
    );
    let who = last
        .actor
        .clone()
        .unwrap_or_else(|| t.get("trail-no-account"));
    let text = t.get_texts(
        "choice-last-change",
        &[
            ("when", &when),
            ("who", &who),
            ("was", &value_text(t, last.before)),
            ("became", &value_text(t, last.after)),
        ],
    );
    let undo = match last.before {
        Some(ChoiceValue::Boolean(true)) => ("save", "yes"),
        Some(ChoiceValue::Boolean(false)) => ("save", "no"),
        None => ("reset", ""),
    };
    (text, undo)
}

/// What the page reads, together.
struct Shown {
    row: CirculationRow,
    policy: CirculationPolicy,
    changes: Vec<LoggedChange>,
    /// The preview of each choice, for the value other than the one in force.
    impacts: Vec<(ChoiceKey, Option<Impact>)>,
}

async fn read(store: &Arc<dyn CirculationSettingsStore>) -> Result<Shown, Box<Response>> {
    let store = Arc::clone(store);
    let read = move || -> Result<Shown, CirculationSettingsError> {
        let policy = store.policy_in_force()?;
        let impacts = ChoiceKey::ALL
            .into_iter()
            .map(|choice| {
                let other = match in_force(&policy, choice).value {
                    ChoiceValue::Boolean(on) => ChoiceValue::Boolean(!on),
                };
                store.impact(choice, other).map(|impact| (choice, impact))
            })
            .collect::<Result<_, _>>()?;
        Ok(Shown {
            row: store.circulation_row()?,
            policy,
            changes: store.changes()?,
            impacts,
        })
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(shown)) => Ok(shown),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Whether the library saved a value for `choice` in the row.
const fn saved(row: &CirculationRow, choice: ChoiceKey) -> bool {
    match choice {
        ChoiceKey::ReturnBeforeExpiry => row.return_before_expiry.is_some(),
    }
}

fn choice_shown(t: &I18n, shown: &Shown, choice: ChoiceKey) -> ChoiceShown {
    let info = choice.info();
    let resolved = in_force(&shown.policy, choice);
    let last = last_change(&shown.changes, choice).map(|last| last_text(t, &last));
    ChoiceShown {
        key: info.key,
        anchor: info.key.replace('.', "-"),
        question: t.get(info.question),
        yes: matches!(resolved.value, ChoiceValue::Boolean(true)),
        source: source_text(t, resolved.value, resolved.source),
        origin: t.get_with("choice-origin", "names", &info.koha_origin.join(", ")),
        applies: applies_text(t, info),
        preview: shown
            .impacts
            .iter()
            .find(|(key, _)| *key == choice)
            .and_then(|(_, impact)| *impact)
            .map(|impact| preview_text(t, impact)),
        saved: saved(&shown.row, choice),
        undo: last.as_ref().map(|(_, undo)| *undo),
        last: last.map(|(text, _)| text),
    }
}

/// Draws the page.
fn page(
    state: &AppState,
    session: &ActiveSession,
    shown: &Shown,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let mut groups: Vec<ChoiceGroupShown> = Vec::new();
    let mut group_keys: Vec<&str> = Vec::new();
    for choice in ChoiceKey::ALL {
        let group = choice.info().group;
        let shown = choice_shown(t, shown, choice);
        if let Some(existing) = group_keys
            .iter()
            .position(|key| *key == group)
            .and_then(|index| groups.get_mut(index))
        {
            existing.choices.push(shown);
        } else {
            group_keys.push(group);
            groups.push(ChoiceGroupShown {
                name: t.get(group),
                choices: vec![shown],
            });
        }
    }
    let status = refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&StaffCirculationChoices {
        t,
        csrf: &session.csrf,
        row_version: shown.row.row_version,
        groups,
        notice,
        refused: refused.map(|(_, message)| message),
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/escolhas`: the choices (item 17).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shown = match read(&store).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_deref() {
        Some("salvo") => Some(t.get("choices-saved")),
        Some("padrao") => Some(t.get("choices-reset-done")),
        _ => None,
    };
    page(&state, &session, &shown, notice, None)
}

/// The fields a choice's form posts.
#[derive(Deserialize)]
pub(crate) struct ChoiceFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    choice: String,
    #[serde(default)]
    action: String,
    #[serde(default)]
    value: String,
    /// The undo button: `save:yes`, `save:no` or `reset:`, in place of the action and
    /// value (item 20).
    #[serde(default)]
    undo: String,
}

/// The command the fields ask for, or `None` when they name no choice or no value.
fn command(fields: &ChoiceFields) -> Option<CirculationSettingsCommand> {
    let choice = Choice(ChoiceKey::from_key(&fields.choice)?);
    let (action, value) = if fields.undo.is_empty() {
        (fields.action.as_str(), fields.value.as_str())
    } else {
        fields.undo.split_once(':')?
    };
    let row_version = fields.row_version;
    match action {
        "save" => {
            let value = match value {
                "yes" => ChoiceValue::Boolean(true),
                "no" => ChoiceValue::Boolean(false),
                _ => return None,
            };
            Some(CirculationSettingsCommand::Save {
                choice,
                value,
                row_version,
            })
        }
        "reset" => Some(CirculationSettingsCommand::Reset {
            choice,
            row_version,
        }),
        _ => None,
    }
}

/// The refusal's message: what happened, and what to do next.
fn refusal_text(t: &I18n, refusal: CirculationSettingsRefusal) -> String {
    match refusal {
        CirculationSettingsRefusal::Stale => t.get("choices-error-stale"),
        CirculationSettingsRefusal::NotCirculation(Choice(key))
        | CirculationSettingsRefusal::WrongType(Choice(key)) => {
            t.get_with("choices-error-value", "choice", &t.get(key.info().question))
        }
    }
}

/// `POST /equipe/admin/escolhas`: saves one choice, empties it, or undoes its last
/// change, over the version read (items 18 and 20).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ChoiceFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(command) = command(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let done = match command {
        CirculationSettingsCommand::Reset { .. } => "padrao",
        _ => "salvo",
    };
    let writer = Arc::clone(&store);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CirculationSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => Redirect::to(&format!("{PAGE}?feito={done}")).into_response(),
        Err(CirculationSettingsError::Refused(refusal)) => {
            // The page comes back with what is stored now, so the person sees what the
            // other change left before choosing again.
            let message = refusal_text(&state.inner.i18n, refusal);
            match read(&store).await {
                Ok(shown) => page(
                    &state,
                    &session,
                    &shown,
                    None,
                    Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
                ),
                Err(response) => *response,
            }
        }
        Err(CirculationSettingsError::Busy | CirculationSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page checks the Administration permission alone; a choice that names another
    /// permission needs the page to check it first.
    #[test]
    fn every_choice_is_changed_with_the_administration_permission() {
        for choice in ChoiceKey::ALL {
            assert_eq!(
                choice.info().permission,
                "administration",
                "{}",
                choice.key()
            );
        }
    }

    fn fields(action: &str, value: &str, undo: &str) -> ChoiceFields {
        ChoiceFields {
            csrf: String::new(),
            row_version: 4,
            choice: "circulation.due_date.return_before_expiry".to_owned(),
            action: action.to_owned(),
            value: value.to_owned(),
            undo: undo.to_owned(),
        }
    }

    #[test]
    fn the_undo_button_wins_over_the_radio() {
        let choice = Choice(ChoiceKey::ReturnBeforeExpiry);
        assert_eq!(
            command(&fields("save", "yes", "")),
            Some(CirculationSettingsCommand::Save {
                choice,
                value: ChoiceValue::Boolean(true),
                row_version: 4
            })
        );
        assert_eq!(
            command(&fields("save", "yes", "reset:")),
            Some(CirculationSettingsCommand::Reset {
                choice,
                row_version: 4
            })
        );
        assert_eq!(command(&fields("save", "maybe", "")), None);
        assert_eq!(command(&fields("drop", "", "")), None);
        let mut unknown = fields("save", "yes", "");
        unknown.choice = "circulation.due_date".to_owned();
        assert_eq!(command(&unknown), None);
    }
}
