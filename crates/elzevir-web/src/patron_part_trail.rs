// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of a patron's placed hold and of a line of their account
//! (docs/specs/catalog/history.md, section 7). Both are the patron's data: reading either
//! is an opening of the patron's record, and an anonymized patron's are not shown.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::patrons::{PatronCommand, PatronDeskError};
use elzevir_app::trail::{TRAIL_PAGE_SIZE, describe};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::StaffEntityTrail;

use crate::circulation::open;
use crate::patron_trail::{TrailQuery, gone, unavailable};
use crate::patrons::{failed, full_name};
use crate::trail_lines::{Words, desks, voided};
use crate::{AppState, render};

/// `GET /equipe/leitores/{patron}/reservas/{hold}/historico`.
pub(crate) async fn hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patron, hold)): Path<(i64, i64)>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let part = Part {
        entity: AuditEntity::Hold,
        id: hold,
        about: "trail-hold-about",
    };
    history(&state, &headers, PatronId(patron), &part, query.page()).await
}

/// `GET /equipe/leitores/{patron}/conta/{line}/historico`.
pub(crate) async fn account_line(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((patron, line)): Path<(i64, i64)>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let part = Part {
        entity: AuditEntity::AccountLine,
        id: line,
        about: "trail-line-about",
    };
    history(&state, &headers, PatronId(patron), &part, query.page()).await
}

/// The entity of the patron's whose History is read.
struct Part {
    entity: AuditEntity,
    id: i64,
    /// The heading's message, with `$number` and `$patron`.
    about: &'static str,
}

async fn history(
    state: &AppState,
    headers: &HeaderMap,
    patron: PatronId,
    part: &Part,
    page: usize,
) -> Response {
    let (session, patrons, _) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(trail) = state.trail.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let actor = session.identity.id;
    let (entity, id) = (part.entity, part.id);
    let read = tokio::task::spawn_blocking(move || {
        let Some(found) = patrons.patron(patron)? else {
            return Ok(Err(true));
        };
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        let read = trail
            .trail(entity, id, offset, TRAIL_PAGE_SIZE)
            .map_err(unavailable)?;
        // Another patron's hold or line is not this patron's to read.
        let theirs = read.total == 0
            || trail
                .shares((entity, id), (AuditEntity::Patron, patron.0))
                .map_err(unavailable)?;
        if !theirs {
            return Ok(Err(false));
        }
        // The opening is logged before the data leaves the server.
        patrons.apply(actor, PatronCommand::View(patron))?;
        let desks = desks(trail.as_ref(), &read.entries).map_err(unavailable)?;
        let amounts = voided(trail.as_ref(), &read.entries).map_err(unavailable)?;
        Ok::<_, PatronDeskError>(Ok((found, read, desks, amounts)))
    })
    .await;
    let t = &state.inner.i18n;
    let (found, read, desks, amounts) = match read {
        Ok(Ok(Ok(read))) => read,
        Ok(Ok(Err(true))) => return gone(t, patron),
        Ok(Ok(Err(false))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let words = Words::plain(t)
        .naming_branches(desks)
        .with_amounts(amounts)
        .about_hold((entity == AuditEntity::Hold).then_some(id));
    let pages = read.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    let record = format!("/equipe/leitores/{}", patron.0);
    let name = full_name(&found.fields.surname, found.fields.called());
    let number = id.to_string();
    let address = format!(
        "{record}/{}/{id}/historico",
        if entity == AuditEntity::Hold {
            "reservas"
        } else {
            "conta"
        }
    );
    render(&StaffEntityTrail {
        t,
        scope: "leitores",
        about: t.get_texts(part.about, &[("number", &number), ("patron", &name)]),
        back: (record, t.get("hold-history-back")),
        hint: t.get("trail-part-hint"),
        lines: read
            .entries
            .iter()
            .map(|entry| words.line(entry, describe(entry, None)))
            .collect(),
        total: u64::try_from(read.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
        address,
    })
}
