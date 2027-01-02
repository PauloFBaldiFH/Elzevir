// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff HTTP boundary for a server-prepared capture (catalog/ai-proposals.md).
use crate::concepts::language_names;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, CaptureApprovalError, CaptureRevision, render};
use axum::{
    Form, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use elzevir_app::ai_control::AiCause;
use elzevir_app::capture_confirmation::{
    ApprovalTicket, CaptureWriter, Confirmation, DispatchError, PrepareError,
};
use elzevir_app::capture_usage::{DailyLimit, LimitOf};
use elzevir_app::catalog::NewRecord;
use elzevir_domain::capture::StatedText;
use elzevir_web_templates::{I18n, StaffCapture};
use serde::Deserialize;
use std::sync::Arc;

mod photos;
pub use photos::PhotoStation;
use photos::edition::stated_label;
pub(crate) use photos::subjects::suggests as suggests_subjects;

const ROOT: &str = "/equipe/acervo/captura";
impl AppState {
    /// Enable the review routes with this institution's writer.
    #[must_use]
    pub fn with_capture_writer(mut self, writer: Arc<dyn CaptureWriter>) -> Self {
        self.capture_writer = Some(writer);
        self
    }
    /// Hand a server-built revision to the review page after a staff action.
    /// The returned URL contains only the review identifier and revision.
    ///
    /// # Errors
    /// Rejects an unavailable writer, stale revision or unauthorized session.
    pub fn prepare_capture_page(
        &self,
        headers: &HeaderMap,
        csrf: &str,
        institution: [u8; 16],
        previous: Option<CaptureRevision>,
        build: impl FnOnce(ApprovalTicket) -> Result<Confirmation, PrepareError>,
    ) -> Result<String, CaptureApprovalError> {
        self.capture_writer
            .as_ref()
            .ok_or(CaptureApprovalError::Unavailable)?;
        let session = cookie(headers, SESSION_COOKIE).ok_or(CaptureApprovalError::Denied)?;
        self.inner
            .sessions
            .prepare_capture(&session, csrf, institution, previous, build)
            .map(url)
    }
}

fn url(key: CaptureRevision) -> String {
    format!(
        "{ROOT}/{:032x}/{}",
        u128::from_be_bytes(key.review),
        key.revision
    )
}
fn parse_id(id: &str) -> Result<[u8; 16], StatusCode> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::NOT_FOUND);
    }
    let review = u128::from_str_radix(id, 16)
        .map_err(|_| StatusCode::NOT_FOUND)?
        .to_be_bytes();
    Ok(review)
}
fn key(id: &str, revision: u64) -> Result<CaptureRevision, StatusCode> {
    Ok(CaptureRevision {
        review: parse_id(id)?,
        revision,
    })
}
pub(crate) fn routes() -> Router<AppState> {
    photos::routes()
        .route("/equipe/acervo/captura/{id}/{revision}", get(page))
        .route(
            "/equipe/acervo/captura/{id}/{revision}/aprovar",
            post(approve),
        )
        .route(
            "/equipe/acervo/captura/{id}/{revision}/descartar",
            post(discard),
        )
        .layer(axum::middleware::map_response(
            |mut r: Response| async move {
                r.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-store"),
                );
                r
            },
        ))
        .route(
            "/static/elzevir-capture.js",
            get(crate::assets::capture_script),
        )
        .route("/equipe/acervo/fontes", get(crate::draft_station::search))
        .route(
            "/equipe/acervo/fontes/endereco",
            get(crate::draft_address::read),
        )
        .route(
            "/equipe/acervo/fontes/ultimo-recurso",
            get(crate::draft_address::last_resort),
        )
        .route(
            "/static/elzevir-photos.js",
            get(crate::assets::photos_script),
        )
        .route(
            "/equipe/acervo/fontes/{id}",
            get(crate::draft_station::answer),
        )
}

/// Whose daily limit was reached, its value and where it is set.
fn daily_limit(t: &I18n, reached: DailyLimit) -> String {
    let key = match reached.of {
        LimitOf::Institution => "capture-limit-institution",
        LimitOf::Operator => "capture-limit-operator",
    };
    t.get_with(key, "limit", &reached.limit.to_string())
}

/// What the provider of AI answered instead of a reading, in the words of the assistant.
const fn provider_trouble(cause: AiCause) -> Option<&'static str> {
    Some(match cause {
        AiCause::Limit => "assistant-failed-credit",
        AiCause::Key | AiCause::NotFound => "assistant-failed-settings",
        AiCause::Network => "capture-photos-network",
        AiCause::Provider | AiCause::Server => return None,
    })
}

fn failed(t: &I18n, e: &CaptureApprovalError) -> Response {
    match e {
        CaptureApprovalError::Denied => StatusCode::FORBIDDEN.into_response(),
        CaptureApprovalError::Stale => {
            (StatusCode::CONFLICT, t.get("capture-stale")).into_response()
        }
        CaptureApprovalError::Invalid(_) | CaptureApprovalError::Unreadable => {
            StatusCode::UNPROCESSABLE_ENTITY.into_response()
        }
        CaptureApprovalError::DailyLimit(reached) => (
            StatusCode::TOO_MANY_REQUESTS,
            [("x-elzevir-limit", "daily")],
            daily_limit(t, *reached),
        )
            .into_response(),
        CaptureApprovalError::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        CaptureApprovalError::Provider(cause) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [("x-elzevir-reason", "provider")],
            t.get(provider_trouble(*cause).unwrap_or("capture-photos-failed")),
        )
            .into_response(),
    }
}
fn source(t: &I18n, v: &serde_json::Value) -> String {
    if let Some(name) = v
        .pointer("/Edition/Draft/origin")
        .and_then(serde_json::Value::as_str)
    {
        return name.to_owned();
    }
    if let Some(id) = v
        .pointer("/Edition/Local/0")
        .and_then(serde_json::Value::as_i64)
    {
        return format!("{} #{id}", t.get("capture-local"));
    }
    t.get(match v.as_str() {
        Some("Photograph") => "capture-photo",
        Some("Operator") => "capture-operator",
        Some("Suggestion") => "capture-suggestion",
        _ => "capture-omitted",
    })
}

/// Whether the capture review page answers: a capture writer is connected. The page then
/// shows only the operator's own pending captures, so any signed-in staff member may open it.
pub(crate) fn reviews_captures(state: &AppState, _: &crate::session::ActiveSession) -> bool {
    state.capture_writer.is_some()
}

async fn page(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((id, revision)): Path<(String, u64)>,
) -> Response {
    if s.capture_writer.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = cookie(&headers, SESSION_COOKIE) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(active) = current_session(&s, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(key) = key(&id, revision) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    review_page(&s, &session, &active.csrf, key)
}

/// The properties read after the first three, when the record has them.
fn later_fields(
    t: &I18n,
    record: &NewRecord,
    origins: &serde_json::Value,
) -> Vec<(&'static str, Vec<String>, String)> {
    let instance = &record.instance;
    let mut fields: Vec<_> = [
        (StatedText::Edition, &instance.edition),
        (StatedText::Place, &instance.place),
        (StatedText::Publisher, &instance.publisher),
        (StatedText::Date, &instance.date),
        (StatedText::Extent, &instance.extent),
        (StatedText::Series, &instance.series),
    ]
    .into_iter()
    .filter_map(|(text, value)| {
        let origin = source(t, &origins[text.name()]);
        Some((stated_label(text), vec![value.clone()?], origin))
    })
    .collect();
    if !record.languages.is_empty() {
        let origin = &origins["languages"];
        // The page does not state the language: the model judged it.
        let origin = if origin.as_str() == Some("Photograph") {
            t.get("capture-suggestion")
        } else {
            source(t, origin)
        };
        let names = language_names(t, &record.languages);
        fields.push(("staff-fields-languages", names, origin));
    }
    fields
}

fn review_page(s: &AppState, session: &str, csrf: &str, key: CaptureRevision) -> Response {
    let t = &s.inner.i18n;
    let preview = match s.inner.sessions.capture_preview(session, csrf, key) {
        Ok(p) => p,
        Err(e) => return failed(t, &e),
    };
    let record = preview.record();
    let contributors = record
        .contributions
        .iter()
        .map(|c| {
            format!(
                "{} ({})",
                c.heading,
                t.get(crate::record_fields::agent_key(c.kind))
            )
        })
        .collect();
    let mut fields = vec![
        (
            "draft-title",
            vec![record.work_title.clone()],
            source(t, &preview.origins()["title"]),
        ),
        (
            "draft-author",
            contributors,
            source(t, &preview.origins()["contributions"]),
        ),
        (
            "draft-isbn",
            record
                .instance
                .identifiers
                .iter()
                .map(|i| i.value.clone())
                .collect(),
            source(t, &preview.origins()["isbns"]),
        ),
    ];
    fields.extend(later_fields(t, record, preview.origins()));
    render(&StaffCapture {
        t,
        csrf,
        dispatched: preview.dispatched(),
        path: url(key),
        fields,
        candidates: preview
            .matches()
            .candidates
            .iter()
            .map(|m| (m.instance.0, m.title.clone()))
            .collect(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    csrf: String,
    distinct: Option<String>,
}
async fn discard(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((id, revision)): Path<(String, u64)>,
    Form(form): Form<Decision>,
) -> Response {
    if s.capture_writer.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = cookie(&headers, SESSION_COOKIE) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(key) = key(&id, revision) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match s.inner.sessions.discard_capture(&session, &form.csrf, key) {
        Ok(()) => Redirect::to("/equipe/acervo").into_response(),
        Err(e) => failed(&s.inner.i18n, &e),
    }
}

async fn approve(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((id, revision)): Path<(String, u64)>,
    Form(form): Form<Decision>,
) -> Response {
    let Some(writer) = s.capture_writer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = cookie(&headers, SESSION_COOKIE) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Ok(key) = key(&id, revision) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &s.inner.i18n;
    let sessions = &s.inner.sessions;
    let preview = match sessions.capture_preview(&session, &form.csrf, key) {
        Ok(p) => p,
        Err(e) => return failed(t, &e),
    };
    if !preview.matches().candidates.is_empty() && form.distinct.as_deref() != Some("yes") {
        return (StatusCode::UNPROCESSABLE_ENTITY, t.get("capture-distinct")).into_response();
    }
    let command = match sessions.approve_capture(&session, &form.csrf, key) {
        Ok(c) => c,
        Err(e) => return failed(t, &e),
    };
    let outcome =
        tokio::task::spawn_blocking(move || writer.dispatch(command.ticket().actor, &command))
            .await;
    match outcome {
        Ok(Ok(ids)) => {
            if let Err(e) = sessions.capture_committed(&session, &form.csrf, key) {
                return failed(t, &e);
            }
            Redirect::to(&crate::editing::family_page(
                elzevir_app::listing::FamilyHead::Work(ids.work),
            ))
            .into_response()
        }
        Ok(Err(e @ (DispatchError::Denied | DispatchError::Stale))) => {
            if let Err(e) = sessions.finish_capture(&session, &form.csrf, key) {
                return failed(t, &e);
            }
            if e == DispatchError::Denied {
                StatusCode::FORBIDDEN.into_response()
            } else {
                failed(t, &CaptureApprovalError::Stale)
            }
        }
        _ => {
            let mut response = review_page(&s, &session, &form.csrf, key);
            if response.status().is_success() {
                *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
            }
            response
        }
    }
}
