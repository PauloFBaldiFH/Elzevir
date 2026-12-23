// SPDX-License-Identifier: GPL-3.0-or-later
//! The capture station of a new family (docs/specs/catalog/capture-station.md): each
//! answer of the draft sources as it comes, and the drafts it found kept in memory until approved.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::drafts::{
    DRAFTS_PER_PAGE, Draft, DraftField, DraftQuery, DraftQueryError, DraftSource, MAX_DRAFT_PAGE,
    SourceOutcome, TypedQuery,
};
use elzevir_app::server_test::TestStep;
use elzevir_app::source_health::{Misconfigured, PauseReason};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_web_templates::{DraftAnswer, DraftLine, DraftOutcome, I18n};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::content_history::saved_text;
use crate::security::random_token;
use crate::source_stream::{Asker, told};
use crate::staff::current_session;
use crate::{AppState, render};

/// How long a found draft can still be approved (item 14).
const KEPT_FOR: Duration = Duration::from_hours(2);
/// Most drafts kept at once; the oldest goes first (item 14).
const MOST_KEPT: usize = 1000;

/// The servers each operator's search asks (docs/specs/catalog/copy-cataloging.md, item 4a).
pub(crate) type DraftSourcesOf = Arc<dyn Fn(StaffId) -> Arc<dyn DraftSource> + Send + Sync>;

/// The institution's draft sources and the drafts they found lately.
pub(crate) struct Drafts {
    source: DraftSourcesOf,
    kept: Mutex<VecDeque<Kept>>,
}

struct Kept {
    key: String,
    at: Instant,
    draft: Draft,
}

impl Drafts {
    pub(crate) fn new(source: DraftSourcesOf) -> Self {
        Self {
            source,
            kept: Mutex::new(VecDeque::new()),
        }
    }

    /// The servers `staff` asks, without adding results to the approval queue.
    pub(crate) fn of(&self, staff: StaffId) -> Arc<dyn DraftSource> {
        (self.source)(staff)
    }

    /// Keeps `draft` under a new random key; `None` when no key can be drawn.
    fn keep(&self, draft: Draft) -> Option<String> {
        let key = random_token().ok()?;
        let now = Instant::now();
        // A poisoned list still holds whole entries: each push and pop is one step.
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        while kept
            .front()
            .is_some_and(|oldest| now.duration_since(oldest.at) > KEPT_FOR)
            || kept.len() >= MOST_KEPT
        {
            kept.pop_front();
        }
        kept.push_back(Kept {
            key: key.clone(),
            at: now,
            draft,
        });
        Some(key)
    }

    /// The draft kept under `key`, while it has not expired.
    pub(crate) fn kept(&self, key: &str) -> Option<Draft> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.iter()
            .find(|entry| entry.key == key && entry.at.elapsed() <= KEPT_FOR)
            .map(|entry| entry.draft.clone())
    }
}

/// The query string of one source's answer (item 7).
#[derive(Deserialize)]
pub(crate) struct StationParams {
    #[serde(default)]
    isbn: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    any: String,
    #[serde(default)]
    issn: String,
    #[serde(default)]
    year: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    lc_call_number: String,
    #[serde(default)]
    dewey: String,
    #[serde(default)]
    control_number: String,
    #[serde(default)]
    standard_identifier: String,
    page: Option<u32>,
    /// Asks the server itself, even when its answer is kept (copy-cataloging.md, item 16).
    again: Option<String>,
}

impl StationParams {
    /// The search, or why it cannot be made.
    fn query(&self, t: &I18n) -> Result<DraftQuery, String> {
        DraftQuery::new(&TypedQuery {
            isbn: &self.isbn,
            issn: &self.issn,
            title: &self.title,
            author: &self.author,
            any: &self.any,
            year: &self.year,
            subject: &self.subject,
            lc_call_number: &self.lc_call_number,
            dewey: &self.dewey,
            control_number: &self.control_number,
            standard_identifier: &self.standard_identifier,
        })
        .map_err(|error| {
            t.get(match error {
                DraftQueryError::Empty => "draft-query-empty",
                DraftQueryError::TooLong => "draft-query-long",
            })
        })
    }
}

/// Who catalogs, in the session of `headers`.
pub(crate) fn cataloguer(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<StaffIdentity, StatusCode> {
    match current_session(state, headers) {
        None => Err(StatusCode::UNAUTHORIZED),
        Some(session) if !session.identity.can(Permission::Cataloguing) => {
            Err(StatusCode::FORBIDDEN)
        }
        Some(session) => Ok(session.identity),
    }
}

/// `GET /equipe/acervo/fontes/{id}`: what one server answers (items 5 and 7).
pub(crate) async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(server): Path<i64>,
    Query(params): Query<StationParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let staff = match cataloguer(&state, &headers) {
        Ok(operator) => operator.id,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let query = match params.query(t) {
        Ok(query) => query,
        Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    };
    let page = params.page.unwrap_or(1).clamp(1, MAX_DRAFT_PAGE);
    let asked = (ServerId(server), params.again.is_some());
    match ask(&state, &drafts, staff, asked, query, page).await {
        Ok(Some(outcome)) => render(&DraftAnswer { t, outcome }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(()) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `GET /equipe/acervo/fontes`: the first page of every server the operator asks, each
/// answer told as it comes (docs/specs/catalog/copy-cataloging.md, items 13 to 15b).
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<StationParams>,
) -> Response {
    let Some(drafts) = state.drafts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let operator = match cataloguer(&state, &headers) {
        Ok(operator) => operator,
        Err(status) => return status.into_response(),
    };
    let query = match params.query(&state.inner.i18n) {
        Ok(query) => query,
        Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    };
    let source = drafts.of(operator.id);
    let zone = state.inner.config.time_zone.clone();
    told(
        Asker {
            state,
            headers,
            operator,
        },
        move |stop, hear| source.search_each(&query, 1, stop, hear),
        move |t, outcome| shown(&drafts, (t, &zone), outcome, 1),
    )
}

/// What `server`, one of those `staff` asks, answers to `query`, its drafts kept for
/// approval; `None` when it is not one of them. With `again` it is asked even when its
/// answer is kept.
pub(crate) async fn ask(
    state: &AppState,
    drafts: &Drafts,
    staff: StaffId,
    (server, again): (ServerId, bool),
    query: DraftQuery,
    page: u32,
) -> Result<Option<DraftOutcome>, ()> {
    let source = drafts.of(staff);
    let result = tokio::task::spawn_blocking(move || {
        if again {
            source.search_again(server, &query, page)
        } else {
            source.search_one(server, &query, page)
        }
    })
    .await
    .map_err(drop)?;
    let words = (&state.inner.i18n, &state.inner.config.time_zone);
    Ok(result.map(|result| shown(drafts, words, result.outcome, page)))
}

/// Why a server did not answer, in the operator's words (docs/specs/catalog/
/// copy-cataloging.md, item 14).
pub(crate) fn silence(t: &I18n, why: NoAnswer) -> String {
    match why {
        NoAnswer::NoAddress => t.get("draft-no-address"),
        NoAnswer::NotListening => t.get("draft-not-listening"),
        NoAnswer::Insecure => t.get("draft-insecure"),
        NoAnswer::NotPublic => t.get("draft-not-public"),
        NoAnswer::Broken => t.get("draft-broken"),
        NoAnswer::TimedOut { step, limit } => {
            let key = match step {
                TestStep::Name => "draft-slow-name",
                TestStep::Connection | TestStep::Security => "draft-slow-connection",
                TestStep::Greeting | TestStep::Search | TestStep::Record => "draft-slow-answer",
            };
            t.get_numbers(key, &[("limit", NoAnswer::seconds(limit))])
        }
        NoAnswer::Paused { why, left } => {
            let why = t.get(match why {
                PauseReason::Failures => "draft-paused-failures",
                PauseReason::Blocked => "draft-paused-blocked",
                PauseReason::AskedForLess => "draft-paused-less",
            });
            let minutes = NoAnswer::minutes(left);
            let again = if minutes < 120 {
                t.get_numbers("draft-again-minutes", &[("minutes", minutes)])
            } else {
                t.get_numbers("draft-again-hours", &[("hours", minutes / 60)])
            };
            format!("{why} {again}")
        }
        NoAnswer::Misconfigured(what) => t.get(match what {
            Misconfigured::NoAddress => "draft-wrong-address",
            Misconfigured::NotListening => "draft-wrong-port",
            Misconfigured::Insecure => "draft-wrong-certificate",
        }),
    }
}

/// The words that say which fields the server does not search by, so that their words were
/// looked for in any field (copy-cataloging.md, item 16e).
pub(crate) fn loosened_words(t: &I18n, fields: &[DraftField]) -> Option<String> {
    let names: Vec<_> = fields.iter().map(|field| field_name(t, *field)).collect();
    (!names.is_empty()).then(|| t.get_with("draft-loosened", "fields", &names.join(", ")))
}

/// The name of a search field.
pub(crate) fn field_name(t: &I18n, field: DraftField) -> String {
    t.get(&format!("sources-index-{}", field.name().replace('_', "-")))
}

/// The words that say when a kept answer came.
pub(crate) fn kept_since(t: &I18n, zone: &TimeZone, kept: Option<Timestamp>) -> Option<String> {
    kept.map(|at| t.get_with("draft-kept", "when", &saved_text(t, zone, at)))
}

/// The station's view of an answer, keeping each draft for "Approve".
fn shown(
    drafts: &Drafts,
    (t, zone): (&I18n, &TimeZone),
    outcome: SourceOutcome,
    page: u32,
) -> DraftOutcome {
    match outcome {
        SourceOutcome::Found {
            total,
            drafts: found,
            skipped,
            missing,
            kept,
            loosened,
        } => {
            let kept = kept_since(t, zone, kept);
            let loosened = loosened_words(t, &loosened);
            if total == 0 && found.is_empty() && skipped == 0 {
                return DraftOutcome::Nothing { kept, loosened };
            }
            let lines = found
                .into_iter()
                .filter_map(|draft| {
                    let summary = draft.summary.clone();
                    let key = drafts.keep(draft)?;
                    let details = [summary.author, summary.edition, summary.publication]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    Some(DraftLine {
                        key,
                        title: summary.title,
                        details,
                        isbns: summary.isbns.join(", "),
                        authority: None,
                    })
                })
                .collect();
            let shown_so_far = u64::from(page).saturating_mul(u64::from(DRAFTS_PER_PAGE));
            DraftOutcome::Found {
                total: t.get_numbers("draft-found", &[("total", total)]),
                drafts: lines,
                skipped,
                missing,
                kept,
                loosened,
                next_page: (shown_so_far < total && page < MAX_DRAFT_PAGE).then_some(page + 1),
            }
        }
        SourceOutcome::NoResponse(why) => DraftOutcome::NoResponse(silence(t, why)),
        SourceOutcome::Refused(message) => DraftOutcome::Refused(message),
    }
}
