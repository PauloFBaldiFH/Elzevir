// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of an Item (docs/specs/catalog/history.md, section 6): every logged
//! command that touched it, a page at a time, newest first. A line names a patron only
//! for staff who may see patrons, and only a patron who keeps a reading history.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::patrons::{PatronDesk, ReadingHistory};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::trail::{TRAIL_PAGE_SIZE, TrailItem, TrailPage, What, describe};
use elzevir_app::undo::Saved;
use elzevir_domain::patron::PatronId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{StaffEntityTrail, TrailLine};

use crate::patron_trail::TrailQuery;
use crate::patrons::{full_name, sees_patrons};
use crate::staff::current_session;
use crate::trail_lines::{Words, desks};
use crate::{AppState, render};

/// Whether the operator may read an Item's History, as `history` checks it: the audit
/// reader connected, and circulation or cataloguing.
pub(crate) fn sees_item_history(state: &AppState, session: &crate::session::ActiveSession) -> bool {
    state.trail.is_some()
        && (session.identity.can(Permission::OperateDesk)
            || session.identity.can(Permission::Cataloguing))
}

/// What the page read.
struct Read {
    item: Option<TrailItem>,
    /// The last save of the Item, which can be undone.
    undo: Option<i64>,
    page: TrailPage,
    /// The periods of courses the lines name.
    courses: BTreeMap<i64, String>,
    /// The branches where the operations were made.
    desks: BTreeMap<i64, String>,
    patrons: BTreeMap<i64, String>,
    statuses: Vec<elzevir_app::item_status::StatusName>,
}

/// `GET /equipe/circulacao/exemplar/{id}/historico`: the Item's History, for staff who
/// may lend or catalogue it. A deleted Item keeps its History.
pub(crate) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let sees_item = |session: &crate::session::ActiveSession| {
        session.identity.can(Permission::OperateDesk)
            || session.identity.can(Permission::Cataloguing)
    };
    if !sees_item(&session) {
        return crate::refusal::lacking(&session, sees_item);
    }
    let Some(trail) = state.trail.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Patrons are named only to staff who may see them.
    let patrons = sees_patrons(&session)
        .then(|| state.patrons.clone())
        .flatten();
    let statuses = state.item_statuses.clone();
    let page = query.page();
    let catalogues = session.identity.can(Permission::Cataloguing);
    let history = Arc::clone(&state.inner.staff_ports.history);
    let block = EntityRef {
        entity: EntityKind::Item,
        id,
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        let read = trail.trail(AuditEntity::Item, id, offset, TRAIL_PAGE_SIZE)?;
        let named = patrons.map_or_else(BTreeMap::new, |desk| named(desk.as_ref(), actor, &read));
        let whats: Vec<_> = (read.entries.iter())
            .map(|entry| describe(entry, None))
            .collect();
        Ok::<_, CatalogReadError>(Read {
            item: trail.item(id)?,
            desks: desks(trail.as_ref(), &read.entries)?,
            courses: crate::trail_lines::courses(trail.as_ref(), &whats)?,
            undo: crate::undoing::last_of(&*history, Saved::Block(block)),
            page: read,
            patrons: named,
            // Without the names, a status shows its generic name and number.
            statuses: statuses
                .and_then(|desk| desk.status_names().ok())
                .unwrap_or_default(),
        })
    })
    .await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let pages = read.page.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    let words = Words::of(t, "trail-item-", read.patrons, read.statuses)
        .naming_branches(read.desks)
        .naming_courses(read.courses);
    let lines = read
        .page
        .entries
        .iter()
        .map(|entry| TrailLine {
            undo: (catalogues && Some(entry.seq) == read.undo)
                .then(|| crate::undoing::address(entry.seq)),
            ..words.line(entry, describe(entry, None))
        })
        .collect();
    let (about, back) = match read.item {
        Some(item) => {
            let barcode = item.barcode.unwrap_or_default();
            (
                format!("{} · {}", item.title, barcode),
                format!("/equipe/circulacao/exemplar?codigo={barcode}"),
            )
        }
        None => (
            t.get_with("trail-item-gone", "item", &id.to_string()),
            "/equipe/circulacao/exemplar".to_owned(),
        ),
    };
    render(&StaffEntityTrail {
        t,
        scope: "devolucao",
        about,
        back: (back, t.get("trail-item-back")),
        hint: t.get("trail-item-hint"),
        lines,
        total: u64::try_from(read.page.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
        address: format!("/equipe/circulacao/exemplar/{id}/historico"),
    })
}

/// The patrons the page's lines name who may be named: on record and keeping a reading
/// history. A patron who keeps none would have the Item's History tell what they read, and
/// one of a branch whose patrons the account does not see is left out as well.
fn named(desk: &dyn PatronDesk, actor: StaffId, page: &TrailPage) -> BTreeMap<i64, String> {
    let mut names = BTreeMap::new();
    for entry in &page.entries {
        let What::Done {
            patron: Some(patron),
            ..
        } = describe(entry, None)
        else {
            continue;
        };
        if names.contains_key(&patron) {
            continue;
        }
        // A patron the desk cannot read is left unnamed, like one who keeps no history.
        if matches!(desk.out_of_sight(actor, PatronId(patron)), Ok(None))
            && let Ok(Some(found)) = desk.patron(PatronId(patron))
            && found.fields.reading_history == ReadingHistory::Kept
        {
            names.insert(
                patron,
                full_name(&found.fields.surname, found.fields.called()),
            );
        }
    }
    names
}
