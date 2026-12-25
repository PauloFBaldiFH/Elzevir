// SPDX-License-Identifier: GPL-3.0-or-later
//! Publishing and rolling back author table sections (docs/specs/catalog/call-number.md,
//! section 19; ADR 0025). A publication starts from a comparison the server keeps in the
//! administrator's session; the browser holds only a one-use token and resends the file.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::call_number::System;
use elzevir_app::call_number::preview::{MAX_BYTES, Mapping, Submission};
use elzevir_app::call_number::versions::{self, Change, Command, Impact};
use elzevir_app::catalog_settings::{CatalogSettingsError, CatalogSettingsStore};
use elzevir_domain::call_number::AuthorTable;
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::catalog_settings::{misfit_text, open};
use crate::security::{random_token, tokens_match};
use crate::session::{ActiveSession, HeldReview};
use crate::staff::{SESSION_COOKIE, cookie};

/// How long a comparison stays publishable. Long enough to read the report, short
/// enough that an unattended screen does not keep a publication armed.
const REVIEW_LIFETIME: Duration = Duration::from_mins(15);

/// Parsing a section is bounded work; two at a time keep the desk responsive.
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// Why a publication or rollback did not happen. Nothing was written in any case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refused {
    /// The section changed, a profile using it changed, or the comparison is not this one.
    Stale,
    /// The comparison expired or was already used.
    Expired,
    /// The file, section or provenance cannot be published.
    Invalid,
    /// The baseline or rollback target does not fit this section.
    Target,
    /// The saved selection failed verification and must be rolled back first.
    Unverified,
    /// The stored version failed verification.
    Corrupt,
}

impl Refused {
    const fn code(self) -> &'static str {
        match self {
            Self::Stale => "stale",
            Self::Expired => "expired",
            Self::Invalid => "invalid",
            Self::Target => "target",
            Self::Unverified => "unverified",
            Self::Corrupt => "corrupt",
        }
    }

    const fn status(self) -> StatusCode {
        match self {
            Self::Stale | Self::Expired | Self::Unverified => StatusCode::CONFLICT,
            Self::Invalid | Self::Target | Self::Corrupt => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }

    fn answer(self, state: &AppState, section: &str) -> Response {
        let message = state.inner.i18n.get_texts(
            &format!("author-table-refused-{}", self.code()),
            &[("section", &shown(section, state))],
        );
        (
            self.status(),
            axum::Json(json!({ "refusal": self.code(), "message": message })),
        )
            .into_response()
    }
}

impl From<versions::Refusal> for Refused {
    fn from(refusal: versions::Refusal) -> Self {
        match refusal {
            versions::Refusal::Stale => Self::Stale,
            versions::Refusal::Invalid => Self::Invalid,
            versions::Refusal::Target => Self::Target,
            versions::Refusal::Corrupt => Self::Corrupt,
        }
    }
}

/// The section as a person reads it: the default section has no name.
fn shown(section: &str, state: &AppState) -> String {
    if section.is_empty() {
        state.inner.i18n.get("author-table-default-section")
    } else {
        section.to_owned()
    }
}

/// The declared origin of the file under review.
#[derive(Deserialize)]
pub(crate) struct Provenance {
    source: String,
    edition: String,
    /// A declared system's identifier, or empty for a generic table.
    #[serde(default)]
    system: String,
}

/// The publication request names its comparison.
#[derive(Deserialize)]
pub(crate) struct Publish {
    token: String,
}

/// A rollback names what the administrator saw: the section's revision and the
/// profiles that use it.
#[derive(Deserialize)]
pub(crate) struct Rollback {
    section: String,
    expected: i64,
    version: i64,
    impact: String,
}

/// The signed-in administrator, after the CSRF header and with the session id, or the
/// answer that ends the request.
fn admit(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, String, Arc<dyn CatalogSettingsStore>), Box<Response>> {
    let (session, store) = open(state, headers)?;
    let token = headers.get("x-csrf-token").and_then(|v| v.to_str().ok());
    if !token.is_some_and(|value| tokens_match(&session.csrf, value)) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let id = cookie(headers, SESSION_COOKIE)
        .ok_or_else(|| Box::new(StatusCode::FORBIDDEN.into_response()))?;
    Ok((session, id, store))
}

/// Reads the body after authentication, within the section limit and the parse slots.
async fn body(
    request: axum::extract::Request,
) -> Result<(axum::body::Bytes, tokio::sync::SemaphorePermit<'static>), Box<Response>> {
    let Ok(slot) = SLOTS.try_acquire() else {
        return Err(Box::new(StatusCode::TOO_MANY_REQUESTS.into_response()));
    };
    match axum::body::to_bytes(request.into_body(), MAX_BYTES).await {
        Ok(bytes) => Ok((bytes, slot)),
        Err(_) => Err(Box::new(StatusCode::PAYLOAD_TOO_LARGE.into_response())),
    }
}

/// What a submission is compared with, read fresh: the generation view and the saved
/// profiles.
struct Fresh {
    tables: elzevir_app::call_number::Tables,
    profiles: std::collections::BTreeMap<String, elzevir_app::call_number::Profile>,
}

fn fresh(
    store: &dyn CatalogSettingsStore,
    file: Option<Arc<AuthorTable>>,
) -> Result<Fresh, Box<Response>> {
    let unavailable = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
    Ok(Fresh {
        tables: store.author_tables(file).map_err(|_| unavailable())?,
        profiles: store.profiles().map_err(|_| unavailable())?,
    })
}

/// Compares an uploaded section with what generation reads now and keeps the comparison
/// in the session. Answers the report and the token that publishes exactly this.
pub(crate) async fn review(
    State(state): State<AppState>,
    Query(mapping): Query<Mapping>,
    Query(provenance): Query<Provenance>,
    request: axum::extract::Request,
) -> Response {
    let (session, id, store) = match admit(&state, request.headers()) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    let (bytes, slot) = match body(request).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let file = state.inner.config.author_table.clone();
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let section = mapping.section.clone().unwrap_or_default();
        let Some(section_ref) = mapping.section.as_deref() else {
            return Refused::Invalid.answer(&worker, "");
        };
        // An unknown identifier is refused, never published as a generic table.
        let system = System::parse(&provenance.system);
        if system.is_none() && !provenance.system.is_empty() {
            return Refused::Invalid.answer(&worker, &section);
        }
        let fresh = match fresh(&*store, file) {
            Ok(fresh) => fresh,
            Err(response) => return *response,
        };
        let Ok(baseline) = fresh.tables.baseline(section_ref) else {
            return Refused::Unverified.answer(&worker, &section);
        };
        let submission = Submission {
            bytes: &bytes,
            mapping: &mapping,
            baseline,
            source: &provenance.source,
            edition: &provenance.edition,
            system,
            profiles: &fresh.profiles,
        };
        let (review, report) = match submission.review() {
            Ok(reviewed) => reviewed,
            Err(refusal) => {
                // Row and file problems are explained by the comparison report itself.
                if refusal == versions::Refusal::Invalid {
                    match submission.report() {
                        Ok(report) if report.candidate().is_err() => {
                            return (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(report))
                                .into_response();
                        }
                        Err(problem) => {
                            return (StatusCode::UNPROCESSABLE_ENTITY, axum::Json(problem))
                                .into_response();
                        }
                        Ok(_) => {}
                    }
                }
                return Refused::from(refusal).answer(&worker, &section);
            }
        };
        let Ok(token) = random_token() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        let held = HeldReview {
            token: token.clone(),
            review,
            mapping,
            source: provenance.source,
            edition: provenance.edition,
            system,
            until: Instant::now() + REVIEW_LIFETIME,
        };
        let kept = worker
            .inner
            .sessions
            .with_author_review(&id, &session.identity, |slot| {
                *slot = Some(Box::new(held));
            });
        if kept.is_none() {
            return StatusCode::FORBIDDEN.into_response();
        }
        // What the profile rules make of the declared system, before anything is published.
        let warning = misfit_text(&fresh.profiles, &section, system, &worker.inner.i18n);
        axum::Json(json!({ "token": token, "report": report, "warning": warning })).into_response()
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Publishes the comparison the token names, after comparing the resent file and the
/// current section and profiles with what was reviewed. The comparison is used up
/// whatever the outcome.
pub(crate) async fn publish(
    State(state): State<AppState>,
    Query(publish): Query<Publish>,
    request: axum::extract::Request,
) -> Response {
    let (session, id, store) = match admit(&state, request.headers()) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    // Take the comparison before reading the body, so a second request cannot race it.
    let taken =
        state
            .inner
            .sessions
            .with_author_review(&id, &session.identity, |slot| match slot {
                Some(held) if tokens_match(&held.token, &publish.token) => slot.take(),
                _ => None,
            });
    let Some(taken) = taken else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Some(held) = taken else {
        return Refused::Expired.answer(&state, "");
    };
    let section = held.mapping.section.clone().unwrap_or_default();
    if Instant::now() >= held.until {
        return Refused::Expired.answer(&state, &section);
    }
    let (bytes, slot) = match body(request).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let file = state.inner.config.author_table.clone();
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let fresh = match fresh(&*store, file) {
            Ok(fresh) => fresh,
            Err(response) => return *response,
        };
        let Ok(baseline) = fresh.tables.baseline(&section) else {
            return Refused::Unverified.answer(&worker, &section);
        };
        let submission = Submission {
            bytes: &bytes,
            mapping: &held.mapping,
            baseline,
            source: &held.source,
            edition: &held.edition,
            system: held.system,
            profiles: &fresh.profiles,
        };
        match held.review.confirm(&submission) {
            Ok(command) => commit(&worker, &*store, &session, command),
            Err(refusal) => Refused::from(refusal).answer(&worker, &section),
        }
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Selects an earlier version of a section again, when the section and its profiles are
/// still what the administrator saw. History keeps every version.
pub(crate) async fn rollback(
    State(state): State<AppState>,
    Query(rollback): Query<Rollback>,
    headers: HeaderMap,
) -> Response {
    let (session, _, store) = match admit(&state, &headers) {
        Ok(admitted) => admitted,
        Err(response) => return *response,
    };
    let worker = state.clone();
    tokio::task::spawn_blocking(move || {
        let Ok(profiles) = store.profiles() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let Ok(impact) = Impact::review(&rollback.section, &profiles) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if !tokens_match(impact.sha256(), &rollback.impact) {
            return Refused::Stale.answer(&worker, &rollback.section);
        }
        let command = Command {
            section: rollback.section,
            expected: rollback.expected,
            impact,
            change: Change::Rollback {
                version: rollback.version,
            },
        };
        commit(&worker, &*store, &session, command)
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Sends the command to the writer, which checks the account, the revision and the
/// profiles once more inside its transaction.
fn commit(
    state: &AppState,
    store: &dyn CatalogSettingsStore,
    session: &ActiveSession,
    command: Command,
) -> Response {
    let section = command.section.clone();
    match store.author_table(session.identity.id, command) {
        Ok(revision) => axum::Json(json!({ "revision": revision })).into_response(),
        Err(CatalogSettingsError::AuthorTable(refusal)) => {
            Refused::from(refusal).answer(state, &section)
        }
        Err(CatalogSettingsError::Denied) => {
            crate::refusal::lacks(&[elzevir_app::staff::Permission::CatalogPolicy])
        }
        Err(CatalogSettingsError::Busy) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
