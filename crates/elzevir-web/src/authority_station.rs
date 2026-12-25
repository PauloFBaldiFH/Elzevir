// SPDX-License-Identifier: GPL-3.0-or-later
//! The search of authority sources in the "+ Authority" form
//! (docs/specs/catalog/authority-sources.md, items 16 to 19): each answer shown as
//! it comes; "Approve" fills the form's row and stores nothing.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_sources::{
    AuthorityDraft, AuthorityObservation, AuthorityQuery, AuthoritySource, review_page,
};
use elzevir_app::drafts::{DRAFTS_PER_PAGE, DraftQueryError, MAX_DRAFT_PAGE, SourceOutcome};
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{AuthorityApproval, DraftAnswer, DraftLine, DraftOutcome, I18n};
use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::draft_station::{cataloguer, kept_since, loosened_words, silence};
use crate::record_form::{subject_kind, subject_names};
use crate::source_stream::{Asker, told};
use crate::{AppState, render};

/// The authority servers each operator's search asks
/// (docs/specs/catalog/copy-cataloging.md, item 4a).
pub(crate) type AuthoritySourcesOf = Arc<dyn Fn(StaffId) -> Arc<dyn AuthoritySource> + Send + Sync>;

/// The query string of one source's answer (item 18).
#[derive(Deserialize)]
pub(crate) struct AuthorityParams {
    #[serde(default)]
    name: String,
    #[serde(default)]
    class: String,
    page: Option<u32>,
    /// Asks the server itself, even when its answer is kept (copy-cataloging.md, item 16).
    again: Option<String>,
}

impl AuthorityParams {
    /// The search, or why it cannot be made.
    fn query(&self, t: &I18n) -> Result<AuthorityQuery, String> {
        let kind = subject_kind(&self.class).ok_or_else(|| t.get("authority-class-unknown"))?;
        AuthorityQuery::new(&self.name, kind).map_err(|error| {
            t.get(match error {
                DraftQueryError::Empty => "draft-query-empty",
                DraftQueryError::TooLong => "draft-query-long",
            })
        })
    }
}

/// `GET /equipe/acervo/fontes-de-autoridade/{id}`: what one authority server answers.
pub(crate) async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(server): Path<i64>,
    Query(params): Query<AuthorityParams>,
) -> Response {
    let Some(sources) = state.authority_sources.clone() else {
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
    let page = params.page.unwrap_or(1).clamp(1, MAX_DRAFT_PAGE);
    let asker = Asker {
        state: state.clone(),
        headers,
        operator,
    };
    let result = tokio::task::spawn_blocking(move || {
        // A slow source can outlive both the session and the cataloguing grant.
        asker.check()?;
        let source = sources(asker.operator.id);
        let answer = if params.again.is_some() {
            source.search_authority_again(ServerId(server), &query, page)
        } else {
            source.search_one_authority(ServerId(server), &query, page)
        }
        .ok_or(StatusCode::NOT_FOUND)?;
        let inner = &asker.state.inner;
        let words = (&inner.i18n, &inner.config.time_zone);
        let outcome = shown(words, &query, answer.outcome, page);
        asker.check()?;
        Ok::<_, StatusCode>(outcome)
    })
    .await;
    let t = &state.inner.i18n;
    match result {
        Ok(Ok(outcome)) => (
            [(header::CACHE_CONTROL, "no-store")],
            render(&DraftAnswer {
                t,
                outcome,
                joined: None,
            }),
        )
            .into_response(),
        Ok(Err(status)) => status.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `GET /equipe/acervo/fontes-de-autoridade`: the first page of every authority server the
/// operator asks, each answer told as it comes (docs/specs/catalog/copy-cataloging.md,
/// items 13 to 15b).
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<AuthorityParams>,
) -> Response {
    let Some(sources) = state.authority_sources.clone() else {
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
    let source = sources(operator.id);
    let asked = query.clone();
    let zone = state.inner.config.time_zone.clone();
    told(
        Asker {
            state,
            headers,
            operator,
        },
        move |stop, hear| source.search_each_authority(&asked, 1, stop, hear),
        move |t, _, outcome| (shown((t, &zone), &query, outcome, 1), None),
    )
}

/// The form's view of an answer: each line carries what "Approve" fills in.
fn shown(
    (t, zone): (&I18n, &TimeZone),
    query: &AuthorityQuery,
    outcome: SourceOutcome<AuthorityDraft>,
    page: u32,
) -> DraftOutcome {
    match outcome {
        SourceOutcome::Found {
            total,
            drafts,
            skipped,
            missing,
            kept,
            loosened,
        } => {
            let kept = kept_since(t, zone, kept);
            let loosened = loosened_words(t, &loosened);
            if total == 0 && drafts.is_empty() && skipped == 0 {
                return DraftOutcome::Nothing { kept, loosened };
            }
            let lines = review_page(query, drafts)
                .into_iter()
                .filter_map(|(draft, notes)| line(t, draft, &notes))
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

/// One line: the heading, then the class, the control number and the variants.
fn line(t: &I18n, draft: AuthorityDraft, notes: &[AuthorityObservation]) -> Option<DraftLine> {
    let AuthorityDraft { origin, heading } = draft;
    // `sru:<server name>` or `z3950:<server name>`.
    let source = origin.split_once(':').map_or("", |(_, name)| name);
    let (kind, label) = subject_names(heading.kind)?;
    let identifier = heading.identifier.unwrap_or_default();
    let mut details = vec![t.get(label)];
    if !identifier.is_empty() {
        details.push(identifier.clone());
    }
    if !heading.variants.is_empty() {
        details.push(format!(
            "{} {}",
            t.get("authority-see-from"),
            heading.variants.join("; ")
        ));
    }
    Some(DraftLine {
        key: String::new(),
        title: heading.heading.clone(),
        details: details.join(" | "),
        isbns: String::new(),
        authority: Some(AuthorityApproval {
            kind,
            heading: heading.heading,
            subdivisions: heading
                .subdivisions
                .iter()
                .filter_map(|kind| subject_names(*kind).map(|(name, _)| name))
                .collect::<Vec<_>>()
                .join(" "),
            identifier,
            source: source.to_owned(),
            review: notes
                .iter()
                .map(|note| match note {
                    AuthorityObservation::OtherClass => t.get("authority-review-class"),
                    AuthorityObservation::MissingIdentifier => t.get("authority-review-missing"),
                    AuthorityObservation::VariantOnly => t.get("authority-review-variant"),
                    AuthorityObservation::DifferentDates => t.get("authority-review-dates"),
                    AuthorityObservation::DifferentIdentifiers => t.get("authority-review-numbers"),
                    AuthorityObservation::ReusedIdentifier => t.get("authority-review-reused"),
                })
                .collect::<Vec<_>>()
                .join(" "),
        }),
    })
}
