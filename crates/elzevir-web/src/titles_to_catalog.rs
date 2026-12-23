// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits for the cataloger (docs/specs/catalog/quality-rules.md, items 23 to 28): the
//! counts of the Catalog hub and the page of the titles received on an order.

use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Router, http::header};
use elzevir_app::catalog::{CatalogReader, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::quality_rules::{TITLES_PER_PAGE, TitleToCatalog, TitlesToCatalog};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_web_templates::{I18n, TitleToCatalogView, TitlesToCatalogPage};
use serde::Deserialize;

use crate::incomplete::named;
use crate::instance_move::destination_page;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list's path.
const PATH: &str = "/equipe/acervo/a-catalogar";

/// The address of the list.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(list).post(finish))
}

/// Whether the operator sees what waits for the cataloger.
pub(crate) fn catalogs_titles(state: &AppState, session: &ActiveSession) -> bool {
    state.quality_rules.is_some() && session.identity.can(Permission::Cataloguing)
}

/// How many records are incomplete, for the Catalog hub (item 23); `None` for who does not
/// catalog, and when the rules cannot be read.
pub(crate) async fn incomplete_count(state: &AppState, session: &ActiveSession) -> Option<u64> {
    if !session.identity.can(Permission::Cataloguing) {
        return None;
    }
    let rules = state.quality_rules.clone()?;
    let read = tokio::task::spawn_blocking(move || rules.quality_rules());
    Some(read.await.ok()?.ok()?.incomplete)
}

/// How many titles the list holds as it opens, for the Catalog hub (item 23).
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    Some(read(state, 1).await?.0.total)
}

/// The page asked for, and what the button that led here did.
#[derive(Debug, Default, Deserialize)]
struct PageQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// The record just said to be cataloged.
    #[serde(default)]
    feito: Option<i64>,
    /// The line it was on, which the next title took.
    #[serde(default)]
    linha: Option<usize>,
}

/// "Cataloging done" beside a title.
#[derive(Debug, Deserialize)]
struct FinishForm {
    csrf: String,
    instancia: i64,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    linha: Option<usize>,
}

/// What the page says above the list, and where the focus starts.
#[derive(Default)]
struct Said {
    notice: Option<String>,
    refused: Option<String>,
    line: Option<usize>,
}

/// The page `page` of the list, with the address each title opens in the catalog.
async fn read(state: &AppState, page: usize) -> Option<(TitlesToCatalog, Vec<Option<String>>)> {
    let rules = state.quality_rules.clone()?;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let found = rules.titles_to_catalog(page).ok()?;
        let links = found
            .titles
            .iter()
            .map(|title| record_href(&*catalog, title.work, title.instance));
        let links = links.collect();
        Some((found, links))
    });
    read.await.ok()?
}

/// The listing page that opens the family of `work`, with the focus on `instance`. A family
/// that cannot be read leaves the title without a link.
pub(crate) fn record_href(
    catalog: &dyn CatalogReader,
    work: WorkId,
    instance: InstanceId,
) -> Option<String> {
    let work = catalog.move_work(work).ok()??;
    Some(format!(
        "{}/instancia-{}",
        destination_page(&work),
        instance.0
    ))
}

fn view(
    t: &I18n,
    title: &TitleToCatalog,
    href: Option<String>,
    focused: bool,
) -> TitleToCatalogView {
    TitleToCatalogView {
        instance: title.instance.0,
        title: title.title.clone(),
        href,
        received: title.received_on.to_string(),
        missing: title
            .missing
            .iter()
            .map(|rule| named(t, rule))
            .collect::<Vec<_>>()
            .join(", "),
        focused,
    }
}

async fn page(state: &AppState, csrf: &str, asked: usize, said: Said) -> Response {
    let Some((found, links)) = read(state, asked).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let last = found.titles.len().saturating_sub(1);
    let line = said.line.map(|line| line.min(last));
    let shown = found.page.saturating_mul(TITLES_PER_PAGE);
    let status = if said.refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let mut response = render(&TitlesToCatalogPage {
        t,
        csrf,
        page: found.page,
        total: t.get_numbers("to-catalog-total", &[("count", found.total)]),
        expects: found.titles.iter().any(|title| !title.missing.is_empty()),
        rows: found
            .titles
            .iter()
            .zip(links)
            .enumerate()
            .map(|(at, (title, href))| view(t, title, href, line == Some(at)))
            .collect(),
        previous: (found.page > 1).then(|| format!("{PATH}?pagina={}", found.page - 1)),
        next: (u64::try_from(shown).unwrap_or(u64::MAX) < found.total)
            .then(|| format!("{PATH}?pagina={}", found.page + 1)),
        notice: said.notice,
        refused: said.refused,
    });
    *response.status_mut() = status;
    response
}

/// The session that sees the list, or the answer to who does not.
fn admitted(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if state.quality_rules.is_none() {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    }
    if catalogs_titles(state, &session) {
        Ok(session)
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])))
    }
}

/// `GET /equipe/acervo/a-catalogar?pagina=N` (item 25).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let notice = match query.feito {
        Some(instance) => Some(done(&state, InstanceId(instance)).await),
        None => None,
    };
    let said = Said {
        notice,
        line: query.linha,
        ..Said::default()
    };
    page(&state, &session.csrf, query.pagina.unwrap_or(1), said).await
}

/// What says that `instance` left the list, by its title.
async fn done(state: &AppState, instance: InstanceId) -> String {
    let t = &state.inner.i18n;
    match title_of(state, instance).await {
        Some(title) => t.get_with("to-catalog-done", "title", &title),
        None => t.get("to-catalog-done-untitled"),
    }
}

async fn title_of(state: &AppState, instance: InstanceId) -> Option<String> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.instance(instance));
    Some(read.await.ok()?.ok()??.title)
}

/// `POST /equipe/acervo/a-catalogar`: "Cataloging done" (items 26 and 28).
async fn finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<FinishForm>,
) -> Response {
    let session = match admitted(&state, &headers) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (asked, line) = (form.pagina.unwrap_or(1).max(1), form.linha.unwrap_or(0));
    let instance = InstanceId(form.instancia);
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::FinishCataloging(instance);
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(_)) => Redirect::to(&format!(
            "{PATH}?pagina={asked}&feito={}&linha={line}",
            instance.0
        ))
        .into_response(),
        Ok(Err(EditFailed::Refused(CatalogRefusal::NotWaitingForCataloging(_)))) => {
            let said = Said {
                refused: Some(state.inner.i18n.get("to-catalog-gone")),
                line: Some(line),
                ..Said::default()
            };
            page(&state, &session.csrf, asked, said).await
        }
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
