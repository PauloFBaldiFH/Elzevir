// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff selection among the capture profiles of `elzevir.toml`, when it has any, and the
//! institution's use of the day. Without one the page is the AI Center.

use crate::{
    AppState, ai_center::DoneQuery, render, security::tokens_match, session::ActiveSession,
    staff::current_session,
};
use axum::{
    Form,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use elzevir_app::{
    ai_settings::{CaptureSettings, PersonUsage, Selection, SettingsError},
    capture_usage::Day,
    staff::Permission,
};
use elzevir_web_templates::{AiTokens, CaptureOption, CaptureTotals, StaffCaptureSettings};
use serde::Deserialize;
use std::sync::Arc;

pub(crate) struct Admin {
    store: Arc<dyn CaptureSettings>,
    profiles: Vec<CaptureOption>,
    default: Option<String>,
    active: Option<String>,
    limit: Option<u32>,
}

impl AppState {
    /// Offer the institution's public profile descriptions to administrators.
    #[must_use]
    pub fn with_capture_settings(
        self,
        store: Arc<dyn CaptureSettings>,
        profiles: Vec<CaptureOption>,
        default: Option<String>,
        active: Option<String>,
    ) -> Self {
        self.with_capture_settings_and_limit(store, profiles, default, active, None)
    }

    /// Display the same host limit applied to both readers by the writer.
    #[must_use]
    pub fn with_capture_settings_and_limit(
        mut self,
        store: Arc<dyn CaptureSettings>,
        profiles: Vec<CaptureOption>,
        default: Option<String>,
        active: Option<String>,
        limit: Option<u32>,
    ) -> Self {
        self.capture_settings = Some(Arc::new(Admin {
            store,
            profiles,
            default,
            active,
            limit,
        }));
        self
    }
}

impl Admin {
    /// `ai_daily_limit` of `elzevir.toml`.
    pub(crate) const fn file_limit(&self) -> Option<u32> {
        self.limit
    }

    /// The use of each person, for the page of use and limits.
    pub(crate) fn usage_by_person(&self, period: Day) -> Result<Vec<PersonUsage>, SettingsError> {
        self.store.usage_by_person(period)
    }
}

pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    (state.ai_center.is_some() || state.capture_settings.is_some())
        && session.identity.can(Permission::System)
}

pub(crate) fn administrator(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    if !session.identity.can(Permission::System) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::System])));
    }
    Ok(session)
}

fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<Admin>), Box<Response>> {
    let session = administrator(state, headers)?;
    let admin = state
        .capture_settings
        .clone()
        // The AI Center has forms of its own.
        .filter(|_| state.ai_center.is_none())
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    Ok((session, admin))
}

/// The institution's use today, or whether it could not be read. No totals when nothing
/// here keeps them.
pub(crate) async fn usage(state: &AppState, limit: Option<u32>) -> (bool, Option<CaptureTotals>) {
    let Some(admin) = &state.capture_settings else {
        return (false, None);
    };
    let store = Arc::clone(&admin.store);
    let Ok(day) = Day::of(jiff::Timestamp::now(), &state.inner.config.time_zone) else {
        return (true, None);
    };
    let Ok(Ok(usage)) = tokio::task::spawn_blocking(move || store.daily_usage(day)).await else {
        return (true, None);
    };
    let totals = usage.map(|u| {
        let asked = u.questions + u.photos + u.suggestions;
        let used = asked.saturating_sub(u.not_sent);
        CaptureTotals {
            used,
            allowance: limit.map(|n| (n, u64::from(n).saturating_sub(used))),
            questions: u.questions,
            photos: u.photos,
            suggestions: u.suggestions,
            failed: u.failed,
            unfinished: asked.saturating_sub(u.finished),
            reported: u.reported,
            tokens: (u.reported > 0).then_some(AiTokens {
                input: u.input_tokens,
                cached: u.cached_tokens,
                output: u.output_tokens,
            }),
        }
    });
    (false, totals)
}

pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(notice): DoneQuery,
) -> Response {
    let session = match administrator(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    // With no AI table in elzevir.toml the choices are made here (assistant.md, 2.3).
    if let Some(center) = state.ai_center.clone() {
        return crate::ai_center::page(&state, &session, &center, notice.feito.as_deref()).await;
    }
    let Some(admin) = state.capture_settings.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let store = Arc::clone(&admin.store);
    let Ok(Ok(choice)) = tokio::task::spawn_blocking(move || store.selection()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (usage_error, totals) = usage(&state, admin.limit).await;
    let selected = choice.effective(admin.default.as_deref());
    let missing = selected.is_some_and(|id| !admin.profiles.iter().any(|p| p.id == id));
    let active = admin
        .profiles
        .iter()
        .find(|p| Some(&p.id) == admin.active.as_ref());
    render(&StaffCaptureSettings {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        profiles: &admin.profiles,
        revision: choice.revision,
        selected: selected.unwrap_or("off"),
        missing,
        active,
        saved: notice.saved == Some(1),
        // Keep profile deactivation available even if an audit row cannot be read.
        usage_error,
        totals,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fields {
    csrf: String,
    revision: i64,
    profile: String,
    confirm: Option<String>,
}

pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, admin) = match open(&state, &headers) {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    if fields.confirm.as_deref() != Some("yes") || fields.revision < 0 {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get("ai-settings-invalid"),
        )
            .into_response();
    }
    let profile = if fields.profile == "off" {
        None
    } else if let Some(profile) = admin.profiles.iter().find(|p| p.id == fields.profile) {
        Some(profile.id.clone())
    } else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get("ai-settings-invalid"),
        )
            .into_response();
    };
    let change = Selection {
        revision: fields.revision,
        profile,
    };
    match tokio::task::spawn_blocking(move || admin.store.select(session.identity.id, change)).await
    {
        Ok(Ok(())) => Redirect::to("/equipe/admin/ia?saved=1").into_response(),
        Ok(Err(SettingsError::Denied)) => StatusCode::FORBIDDEN.into_response(),
        Ok(Err(SettingsError::Stale)) => {
            (StatusCode::CONFLICT, t.get("ai-settings-stale")).into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
