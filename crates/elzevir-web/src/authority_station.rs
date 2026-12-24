// SPDX-License-Identifier: GPL-3.0-or-later
//! The search of authority sources in the "+ Authority" form
//! (docs/specs/catalog/authority-sources.md, items 16 to 19): each source asked on
//! its own; "Approve" fills the form's row and stores nothing.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_sources::{
    AuthorityDraft, AuthorityObservation, AuthorityQuery, AuthoritySource, review_page,
};
use elzevir_app::drafts::{DRAFTS_PER_PAGE, DraftQueryError, MAX_DRAFT_PAGE, SourceOutcome};
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{AuthorityApproval, DraftAnswer, DraftLine, DraftOutcome, I18n};
use serde::Deserialize;

use crate::draft_station::silence;
use crate::record_form::{subject_kind, subject_names};
use crate::staff::current_session;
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
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let operator = session.identity;
    if !operator.can(Permission::Cataloguing) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(kind) = subject_kind(&params.class) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            t.get("authority-class-unknown"),
        )
            .into_response();
    };
    let query = match AuthorityQuery::new(&params.name, kind) {
        Ok(query) => query,
        Err(DraftQueryError::Empty) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, t.get("draft-query-empty")).into_response();
        }
        Err(DraftQueryError::TooLong) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, t.get("draft-query-long")).into_response();
        }
    };
    let page = params.page.unwrap_or(1).clamp(1, MAX_DRAFT_PAGE);
    let context = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        // A slow source can outlive both the session and the cataloguing grant.
        let check_access = || {
            let account = context
                .inner
                .staff
                .by_login(&operator.login)
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .ok_or(StatusCode::FORBIDDEN)?;
            let current = current_session(&context, &headers).ok_or(StatusCode::UNAUTHORIZED)?;
            if current.identity != operator
                || !account.active
                || account.id != operator.id
                || account.login != operator.login
                || ![Permission::StaffInterface, Permission::Cataloguing]
                    .iter()
                    .all(|p| operator.can(*p) && account.permissions.contains(p))
            {
                return Err(StatusCode::FORBIDDEN);
            }
            Ok(())
        };
        check_access()?;
        let answer = sources(operator.id)
            .search_one_authority(ServerId(server), &query, page)
            .ok_or(StatusCode::NOT_FOUND)?;
        let outcome = shown(
            &context.inner.i18n,
            &query,
            &answer.source,
            answer.outcome,
            page,
        );
        check_access()?;
        Ok::<_, StatusCode>(outcome)
    })
    .await;
    match result {
        Ok(Ok(outcome)) => (
            [(header::CACHE_CONTROL, "no-store")],
            render(&DraftAnswer { t, outcome }),
        )
            .into_response(),
        Ok(Err(status)) => status.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The form's view of an answer: each line carries what "Approve" fills in.
fn shown(
    t: &I18n,
    query: &AuthorityQuery,
    source: &str,
    outcome: SourceOutcome<AuthorityDraft>,
    page: u32,
) -> DraftOutcome {
    match outcome {
        SourceOutcome::Found {
            total,
            drafts,
            skipped,
            missing,
        } => {
            if total == 0 && drafts.is_empty() && skipped == 0 {
                return DraftOutcome::Nothing;
            }
            let lines = review_page(query, drafts)
                .into_iter()
                .filter_map(|(draft, notes)| line(t, source, draft, &notes))
                .collect();
            let shown_so_far = u64::from(page).saturating_mul(u64::from(DRAFTS_PER_PAGE));
            DraftOutcome::Found {
                total: t.get_numbers("draft-found", &[("total", total)]),
                drafts: lines,
                skipped,
                missing,
                next_page: (shown_so_far < total && page < MAX_DRAFT_PAGE).then_some(page + 1),
            }
        }
        SourceOutcome::NoResponse(why) => DraftOutcome::NoResponse(silence(t, why)),
        SourceOutcome::Refused(message) => DraftOutcome::Refused(message),
    }
}

/// One line: the heading, then the class, the control number and the variants.
fn line(
    t: &I18n,
    source: &str,
    draft: AuthorityDraft,
    notes: &[AuthorityObservation],
) -> Option<DraftLine> {
    let heading = draft.heading;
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
