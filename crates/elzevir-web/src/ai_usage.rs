// SPDX-License-Identifier: GPL-3.0-or-later
//! Use and limits of AI (docs/specs/interface/assistant.md, item 2.7): the day's limits and
//! who used what in the last days. It serves the AI Center and the profiles of
//! `elzevir.toml` alike, because both count from the same audit.

use std::sync::Arc;

use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use elzevir_app::{
    ai_center::{AiCenterCommand, AiCenterError, AiCenterStore, AiChange, AiLimits, AiRefusal},
    ai_settings::PersonUsage,
    capture_usage::Day,
};
use elzevir_web_templates::{AiTokens, AiUsageLine, StaffAiUsage};
use serde::Deserialize;

use crate::{
    AppState,
    ai_settings::{administrator, usage},
    render,
    security::tokens_match,
    session::ActiveSession,
};

pub(crate) const PATH: &str = "/equipe/admin/ia/uso";
/// Periods offered, in days. The first is shown when none is asked for.
const PERIODS: [u16; 4] = [30, 1, 7, 90];

impl AppState {
    /// Offer the daily limits of the library, next to the use that they bound.
    #[must_use]
    pub fn with_ai_limits(mut self, store: Arc<dyn AiCenterStore>) -> Self {
        self.ai_limits = Some(store);
        self
    }
}

type Opened = (ActiveSession, Arc<dyn AiCenterStore>);

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let session = administrator(state, headers)?;
    let store = state
        .ai_limits
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    Ok((session, store))
}

/// `?dias=` and `?feito=` of the page.
#[derive(Default, Deserialize)]
pub(crate) struct Asked {
    dias: Option<u16>,
    feito: Option<String>,
}

/// What was typed in the limits, given back when it is refused.
struct Typed {
    institution: String,
    operator: String,
}

/// `GET /equipe/admin/ia/uso`.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = (asked.feito.as_deref() == Some("limites")).then(|| t.get("ai-limits-saved"));
    let days = asked.dias.filter(|days| PERIODS.contains(days));
    show(&state, &opened, days.unwrap_or(PERIODS[0]), notice, None).await
}

async fn show(
    state: &AppState,
    (session, store): &Opened,
    days: u16,
    notice: Option<String>,
    refused: Option<(String, Typed)>,
) -> Response {
    let t = &state.inner.i18n;
    let unavailable = || StatusCode::SERVICE_UNAVAILABLE.into_response();
    let store = Arc::clone(store);
    let Ok(Ok(settings)) = tokio::task::spawn_blocking(move || store.ai_settings()).await else {
        return unavailable();
    };
    let file_limit = state
        .capture_settings
        .as_ref()
        .and_then(|admin| admin.file_limit());
    let limit = file_limit.or(settings.limits.institution);
    let (usage_error, totals) = usage(state, limit).await;
    let people = people(state, days).await;
    let text = |limit: Option<u32>| limit.map_or_else(String::new, |limit| limit.to_string());
    let (refused, typed) = refused.unzip();
    let typed = typed.unwrap_or_else(|| Typed {
        institution: text(settings.limits.institution),
        operator: text(settings.limits.operator),
    });
    render(&StaffAiUsage {
        t,
        csrf: &session.csrf,
        revision: settings.revision,
        notice,
        refused,
        usage_error: usage_error || people.is_none(),
        totals,
        by_file: file_limit
            .map(|limit| t.get_with("ai-limits-by-file", "limit", &limit.to_string())),
        institution: &typed.institution,
        operator: &typed.operator,
        periods: [1, 7, 30, 90]
            .map(|one: u16| (one, t.get(&format!("ai-usage-days-{one}")), one == days)),
        partial: people
            .iter()
            .flatten()
            .any(|line| line.reported < line.exchanges),
        lines: people
            .unwrap_or_default()
            .into_iter()
            .map(|line| AiUsageLine {
                login: line.login.unwrap_or_else(|| t.get("ai-usage-gone")),
                function: t.get(crate::ai_center::use_label(line.function)),
                exchanges: line.exchanges,
                failed: line.failed,
                tokens: (line.reported > 0).then_some(AiTokens {
                    input: line.input_tokens,
                    cached: line.cached_tokens,
                    output: line.output_tokens,
                }),
            })
            .collect(),
    })
}

/// `None` when it could not be read: never shown as no use.
async fn people(state: &AppState, days: u16) -> Option<Vec<PersonUsage>> {
    let admin = state.capture_settings.clone()?;
    let zone = &state.inner.config.time_zone;
    let period = Day::last(days, jiff::Timestamp::now(), zone).ok()?;
    tokio::task::spawn_blocking(move || admin.usage_by_person(period))
        .await
        .ok()?
        .ok()
}

#[derive(Deserialize)]
pub(crate) struct Limits {
    csrf: String,
    revision: i64,
    /// Absent when the file decides it, and then the saved one stays.
    institution: Option<String>,
    operator: String,
}

/// An empty field is no limit.
fn limit(text: &str) -> Result<Option<u32>, ()> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse().map(Some).map_err(drop),
    }
}

/// `POST /equipe/admin/ia/uso`: saves the limits, in force from the next request.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Limits>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let typed = Typed {
        institution: form.institution.clone().unwrap_or_default(),
        operator: form.operator.clone(),
    };
    let institution = form.institution.as_deref().map(limit).transpose();
    let (Ok(institution), Ok(operator)) = (institution, limit(&form.operator)) else {
        let refusal = (t.get("ai-refused-limit"), typed);
        let page = show(&state, &opened, PERIODS[0], None, Some(refusal)).await;
        return (StatusCode::UNPROCESSABLE_ENTITY, page).into_response();
    };
    let (actor, store) = (opened.0.identity.id, Arc::clone(&opened.1));
    let saved = tokio::task::spawn_blocking(move || {
        let institution = match institution {
            Some(typed) => typed,
            None => store.ai_settings()?.limits.institution,
        };
        let change = AiChange::Limits(AiLimits {
            institution,
            operator,
        });
        let command = AiCenterCommand {
            revision: form.revision,
            change,
        };
        store.change_ai(actor, command)
    })
    .await
    .unwrap_or(Err(AiCenterError::Unavailable));
    let (status, message) = match saved {
        Ok(_) => return Redirect::to(&format!("{PATH}?feito=limites")).into_response(),
        Err(AiCenterError::Refused(AiRefusal::Stale { .. })) => {
            (StatusCode::CONFLICT, "ai-refused-stale")
        }
        Err(AiCenterError::Denied) => (StatusCode::FORBIDDEN, "ai-refused-denied"),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "ai-limits-not-saved"),
    };
    let refusal = (t.get(message), typed);
    let page = show(&state, &opened, PERIODS[0], None, Some(refusal)).await;
    (status, page).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_limit_is_none_and_zero_is_a_limit() {
        assert_eq!(limit("  "), Ok(None));
        assert_eq!(limit("0"), Ok(Some(0)));
        assert_eq!(limit(" 120 "), Ok(Some(120)));
        for text in ["-1", "1.5", "ten", "4294967296"] {
            assert_eq!(limit(text), Err(()), "{text}");
        }
    }
}
