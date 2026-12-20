// SPDX-License-Identifier: GPL-3.0-or-later
//! The History of an entity that is neither a patron's nor an Item
//! (docs/specs/catalog/history.md, section 8): one page for every such entity, told apart
//! by what it reads with, who may open it and where it leads back. Its lines name no
//! patron.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::trail::{
    TRAIL_PAGE_SIZE, TrailEntry, TrailPage, TrailReader, describe, record_kinds,
};
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::StaffEntityTrail;

use crate::patron_trail::TrailQuery;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::trail_lines::Words;
use crate::{AppState, render};

/// What sets one entity's History apart.
struct Kept {
    entity: AuditEntity,
    /// Who may open it: whoever may open the entity's own page.
    access: fn(&AppState, &ActiveSession) -> bool,
    /// The menu entry the page belongs to.
    scope: &'static str,
    /// The entity's own page, the way back.
    page: fn(i64) -> String,
    /// The History's own address, for its page links.
    address: fn(i64) -> String,
    /// The heading's message for an entity that exists, with `$name`.
    about: &'static str,
    /// The heading's message for one that no longer exists, with `$number`.
    gone: &'static str,
    /// Where a deleted entity's History leads back to.
    list: &'static str,
    /// The way back's words.
    back: &'static str,
}

/// An authority is edited in the catalog's focused block, which has no address of its
/// own, so its History leads back to the catalog.
const CATALOG: &str = "/equipe/acervo";

const AGENT: Kept = Kept {
    entity: AuditEntity::Agent,
    access: crate::staff_bar::catalogues,
    scope: "acervo",
    page: |_| CATALOG.to_owned(),
    address: |id| format!("/equipe/acervo/autoridade/{id}/historico"),
    about: "trail-agent-about",
    gone: "trail-agent-gone",
    list: CATALOG,
    back: "trail-catalog-back",
};

const SUBJECT: Kept = Kept {
    entity: AuditEntity::Subject,
    access: crate::staff_bar::catalogues,
    scope: "acervo",
    page: |_| CATALOG.to_owned(),
    address: |id| format!("/equipe/acervo/assunto/{id}/historico"),
    about: "trail-subject-about",
    gone: "trail-subject-gone",
    list: CATALOG,
    back: "trail-catalog-back",
};

const VENDOR: Kept = Kept {
    entity: AuditEntity::Vendor,
    access: crate::vendors::keeps_vendors,
    scope: "",
    page: |id| crate::vendors::page_of(VendorId(id)),
    address: |id| format!("{}/historico", crate::vendors::page_of(VendorId(id))),
    about: "trail-vendor-about",
    gone: "trail-vendor-gone",
    list: "/equipe/aquisicao/fornecedores",
    back: "trail-vendor-back",
};

/// The History pages of section 8.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/autoridade/{id}/historico", get(agent))
        .route("/equipe/acervo/assunto/{id}/historico", get(subject))
        .route("/equipe/aquisicao/fornecedores/{id}/historico", get(vendor))
}

/// `GET /equipe/acervo/autoridade/{id}/historico`: a name authority's History.
pub(crate) async fn agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    history(&state, &headers, id, query.page(), &AGENT).await
}

/// `GET /equipe/acervo/assunto/{id}/historico`: a subject authority's History.
pub(crate) async fn subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    history(&state, &headers, id, query.page(), &SUBJECT).await
}

/// `GET /equipe/aquisicao/fornecedores/{id}/historico`: a vendor's History.
pub(crate) async fn vendor(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    history(&state, &headers, id, query.page(), &VENDOR).await
}

/// What the page read.
struct Read {
    name: Option<String>,
    page: TrailPage,
    earlier: Vec<Option<TrailEntry>>,
}

async fn history(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    page: usize,
    kept: &Kept,
) -> Response {
    let Some(session) = current_session(state, headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !(kept.access)(state, &session) {
        return crate::refusal::lacking(&session, |session| (kept.access)(state, session));
    }
    let Some(trail) = state.trail.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let entity = kept.entity;
    let read = tokio::task::spawn_blocking(move || {
        let offset = (page - 1).saturating_mul(TRAIL_PAGE_SIZE);
        let read = trail.trail(entity, id, offset, TRAIL_PAGE_SIZE)?;
        Ok::<_, CatalogReadError>(Read {
            name: trail.name(entity, id)?,
            earlier: earlier_records(trail.as_ref(), entity, id, &read.entries)?,
            page: read,
        })
    })
    .await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let words = Words::plain(t);
    let pages = read.page.total.div_ceil(TRAIL_PAGE_SIZE).max(1);
    let lines = read
        .page
        .entries
        .iter()
        .zip(&read.earlier)
        .map(|(entry, earlier)| words.line(entry, describe(entry, earlier.as_ref())))
        .collect();
    let (about, back) = match read.name {
        Some(name) => (t.get_with(kept.about, "name", &name), (kept.page)(id)),
        None => (
            t.get_with(kept.gone, "number", &id.to_string()),
            kept.list.to_owned(),
        ),
    };
    render(&StaffEntityTrail {
        t,
        scope: kept.scope,
        about,
        back: (back, t.get(kept.back)),
        hint: t.get("trail-entity-hint"),
        lines,
        total: u64::try_from(read.page.total).unwrap_or(u64::MAX),
        page: u64::try_from(page).unwrap_or(u64::MAX),
        pages: u64::try_from(pages).unwrap_or(u64::MAX),
        address: (kept.address)(id),
    })
}

/// For each change of a record on the page, the record before it: the next older one on
/// the page, or the newest before the page. Only the changes (not the first record) look
/// for one.
fn earlier_records(
    trail: &dyn TrailReader,
    entity: AuditEntity,
    id: i64,
    entries: &[TrailEntry],
) -> Result<Vec<Option<TrailEntry>>, CatalogReadError> {
    let kinds = record_kinds(entity);
    let record = |entry: &TrailEntry| kinds.contains(&entry.kind.as_str());
    entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            if !record(entry) {
                return Ok(None);
            }
            match entries.iter().skip(at + 1).find(|older| record(older)) {
                Some(older) => Ok(Some(older.clone())),
                None => trail.latest_before(entity, id, entry.seq, kinds),
            }
        })
        .collect()
}
