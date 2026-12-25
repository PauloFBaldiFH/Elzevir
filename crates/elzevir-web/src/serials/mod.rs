// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the serial frequencies and numbering patterns
//! (docs/specs/serials/frequencies-and-patterns.md, items 13 to 19): what both lists share.

mod batch_change;
pub(crate) mod batches;
pub(crate) mod claims;
pub(crate) mod cover;
pub(crate) mod expiry;
pub(crate) mod figures;
pub(crate) mod frequencies;
pub(crate) mod history;
pub(crate) mod instance_subscriptions;
pub(crate) mod issue_actions;
pub(crate) mod issues;
pub(crate) mod opac_alerts;
pub(crate) mod opac_subscriptions;
mod panel;
mod pattern_parts;
pub(crate) mod patterns;
pub(crate) mod receive;
mod receive_items;
mod relations;
pub(crate) mod renewal;
pub(crate) mod routing;
pub(crate) mod routing_patron;
pub(crate) mod routing_slip;
pub(crate) mod staff_alerts;
pub(crate) mod subscription_form;
pub(crate) mod subscription_page;
pub(crate) mod subscriptions;
mod titles;

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::serials::{
    FrequencyId, PatternId, SerialCommand, SerialRefusal, SerialRow, SerialSettings,
    SerialSettingsError, SerialUses,
};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_domain::serial::RowState;
use elzevir_web_templates::{
    PatronAlertRow, PatronRoutingRow, SerialListKeys, SerialRowLine, StaffSerialRows,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// What the patron's record shows of the serials: the requests for notice of new issues and
/// the routing lists the patron is on.
pub(crate) async fn patron_rows(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
) -> (Vec<PatronAlertRow>, Vec<PatronRoutingRow>) {
    (
        staff_alerts::patron_rows(state, session, patron).await,
        routing_patron::patron_rows(state, session, patron).await,
    )
}

/// One of the two lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Frequencies,
    Patterns,
}

impl Kind {
    /// The list's address.
    pub(crate) const fn base(self) -> &'static str {
        match self {
            Self::Frequencies => "/equipe/periodicos/frequencias",
            Self::Patterns => "/equipe/periodicos/padroes",
        }
    }

    const fn row(self, id: i64) -> SerialRow {
        match self {
            Self::Frequencies => SerialRow::Frequency(FrequencyId(id)),
            Self::Patterns => SerialRow::Pattern(PatternId(id)),
        }
    }

    const fn keys(self) -> SerialListKeys {
        match self {
            Self::Frequencies => SerialListKeys {
                title: "serial-frequencies-title",
                intro: "serial-frequencies-intro",
                none: "serial-frequencies-none",
                new: "serial-frequency-new",
                rule: Some("serial-field-rule"),
            },
            Self::Patterns => SerialListKeys {
                title: "serial-patterns-title",
                intro: "serial-patterns-intro",
                none: "serial-patterns-none",
                new: "serial-pattern-new",
                rule: None,
            },
        }
    }

    /// The notice of a change named `done` in the list's address.
    const fn notice_key(self, done: &str) -> Option<&'static str> {
        let frequencies = matches!(self, Self::Frequencies);
        match done.as_bytes() {
            b"salvo" if frequencies => Some("serial-frequency-saved"),
            b"apagado" if frequencies => Some("serial-frequency-deleted"),
            b"retirado" if frequencies => Some("serial-frequency-retired"),
            b"reativado" if frequencies => Some("serial-frequency-restored"),
            b"salvo" => Some("serial-pattern-saved"),
            b"apagado" => Some("serial-pattern-deleted"),
            b"retirado" => Some("serial-pattern-retired"),
            b"reativado" => Some("serial-pattern-restored"),
            _ => None,
        }
    }
}

/// The signed-in staff member who may manage the frequencies and patterns and the
/// settings, or the answer that ends the request (item 19).
pub(crate) fn open(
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
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::SerialSettings,
        ])));
    }
    Ok((session, settings))
}

/// A refusal, or the answer that ends the request.
pub(crate) type Failed = Result<SerialRefusal, Box<Response>>;

/// Sends `command` to the writer as the signed-in staff member.
pub(crate) async fn change(
    settings: &Arc<dyn SerialSettings>,
    session: &ActiveSession,
    command: SerialCommand,
) -> Result<(), Failed> {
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

/// Reads the rows of `kind` as the list shows them.
async fn lines(
    state: &AppState,
    settings: &Arc<dyn SerialSettings>,
    kind: Kind,
) -> Result<Vec<SerialRowLine>, Box<Response>> {
    let t = &state.inner.i18n;
    let mut rows = match kind {
        Kind::Frequencies => frequencies::read(settings)
            .await?
            .iter()
            .map(|frequency| frequencies::line(t, frequency))
            .collect::<Vec<_>>(),
        Kind::Patterns => {
            let today = patterns::today(state);
            patterns::read(settings)
                .await?
                .iter()
                .map(|pattern| patterns::line(t, pattern, today))
                .collect()
        }
    };
    let uses = uses(settings).await?;
    let count = rows.len();
    for (index, row) in rows.iter_mut().enumerate() {
        row.first = index == 0;
        row.last = index + 1 == count;
        let subscriptions = match kind {
            Kind::Frequencies => uses.frequencies.get(&FrequencyId(row.id)),
            Kind::Patterns => uses.patterns.get(&PatternId(row.id)),
        };
        row.uses = subscriptions.map_or_else(
            || t.get("serial-uses-none"),
            |count| {
                t.get_numbers(
                    "serial-uses",
                    &[("subscriptions", u64::try_from(*count).unwrap_or(u64::MAX))],
                )
            },
        );
    }
    Ok(rows)
}

/// How many subscriptions use each row (docs/specs/serials/subscriptions.md, item 18).
async fn uses(settings: &Arc<dyn SerialSettings>) -> Result<SerialUses, Box<Response>> {
    let settings = Arc::clone(settings);
    match tokio::task::spawn_blocking(move || settings.uses()).await {
        Ok(Ok(uses)) => Ok(uses),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

async fn list_page(
    state: &AppState,
    session: &ActiveSession,
    settings: &Arc<dyn SerialSettings>,
    kind: Kind,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let rows = match lines(state, settings, kind).await {
        Ok(rows) => rows,
        Err(response) => return *response,
    };
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSerialRows {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        base: kind.base(),
        keys: kind.keys(),
        has_sample: kind == Kind::Patterns,
        rows,
        notice,
        refused,
    });
    (status, body).into_response()
}

/// Query string of a list: what the last change did.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    feito: Option<String>,
}

async fn list(state: AppState, headers: HeaderMap, kind: Kind, params: ListParams) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = params
        .feito
        .as_deref()
        .and_then(|done| kind.notice_key(done))
        .map(|key| state.inner.i18n.get(key));
    list_page(&state, &session, &settings, kind, notice, None).await
}

/// `GET /equipe/periodicos/frequencias`: the frequencies (item 16).
pub(crate) async fn frequency_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    list(state, headers, Kind::Frequencies, params).await
}

/// `GET /equipe/periodicos/padroes`: the numbering patterns (item 16).
pub(crate) async fn pattern_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    list(state, headers, Kind::Patterns, params).await
}

/// The fields of a row's buttons on a list.
#[derive(Deserialize)]
pub(crate) struct ActionFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    action: String,
}

async fn act(
    state: AppState,
    headers: HeaderMap,
    kind: Kind,
    id: i64,
    fields: ActionFields,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row = kind.row(id);
    let (command, done) = match fields.action.as_str() {
        "up" => (SerialCommand::Move { row, up: true }, None),
        "down" => (SerialCommand::Move { row, up: false }, None),
        "retire" => (
            SerialCommand::SetState {
                row,
                state: RowState::Retired,
            },
            Some("retirado"),
        ),
        "restore" => (
            SerialCommand::SetState {
                row,
                state: RowState::InUse,
            },
            Some("reativado"),
        ),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    after(&state, &session, &settings, kind, command, done).await
}

/// `POST /equipe/periodicos/frequencias/{id}/acao`: moves, retires or brings back a
/// frequency (items 13 and 16).
pub(crate) async fn frequency_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ActionFields>,
) -> Response {
    act(state, headers, Kind::Frequencies, id, fields).await
}

/// `POST /equipe/periodicos/padroes/{id}/acao`: the same for a pattern.
pub(crate) async fn pattern_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ActionFields>,
) -> Response {
    act(state, headers, Kind::Patterns, id, fields).await
}

/// The form token of a delete button.
#[derive(Deserialize)]
pub(crate) struct TokenField {
    #[serde(default)]
    csrf: String,
}

async fn delete(
    state: AppState,
    headers: HeaderMap,
    kind: Kind,
    id: i64,
    fields: TokenField,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = SerialCommand::Delete { row: kind.row(id) };
    after(&state, &session, &settings, kind, command, Some("apagado")).await
}

/// `POST /equipe/periodicos/frequencias/{id}/apagar`: deletes a frequency (item 14).
pub(crate) async fn frequency_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<TokenField>,
) -> Response {
    delete(state, headers, Kind::Frequencies, id, fields).await
}

/// `POST /equipe/periodicos/padroes/{id}/apagar`: deletes a pattern (item 14).
pub(crate) async fn pattern_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<TokenField>,
) -> Response {
    delete(state, headers, Kind::Patterns, id, fields).await
}

/// The message of a refusal, with the count of subscriptions it is about.
fn refusal_text(t: &elzevir_web_templates::I18n, refusal: &SerialRefusal) -> String {
    match refusal {
        SerialRefusal::InUse { subscriptions } => t.get_numbers(
            refusal.message_key(),
            &[(
                "subscriptions",
                u64::try_from(*subscriptions).unwrap_or(u64::MAX),
            )],
        ),
        other => t.get(other.message_key()),
    }
}

/// The list after a successful save: `?feito=salvo`.
pub(crate) fn saved(kind: Kind) -> Response {
    Redirect::to(&format!("{}?feito=salvo", kind.base())).into_response()
}

/// Applies `command`, then shows the list: with `done` as its notice, or the refusal.
async fn after(
    state: &AppState,
    session: &ActiveSession,
    settings: &Arc<dyn SerialSettings>,
    kind: Kind,
    command: SerialCommand,
    done: Option<&str>,
) -> Response {
    match change(settings, session, command).await {
        Ok(()) => {
            let target = done.map_or_else(
                || kind.base().to_owned(),
                |done| format!("{}?feito={done}", kind.base()),
            );
            Redirect::to(&target).into_response()
        }
        Err(Ok(refusal)) => {
            let message = refusal_text(&state.inner.i18n, &refusal);
            list_page(state, session, settings, kind, None, Some(message)).await
        }
        Err(Err(response)) => *response,
    }
}
