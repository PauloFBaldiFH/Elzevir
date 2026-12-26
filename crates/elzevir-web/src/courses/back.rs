// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a course left out of their place, to be carried back
//! (docs/specs/circulation/course-reserves.md, items 26b and 26c).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::courses::{
    BackPage, CourseCommand, CourseError, CourseOutput, ITEMS_PAGE_SIZE, ItemToPutBack, Stand,
    WhichItem,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_web_templates::{BackRow, I18n, ItemsBackPage, Notice, url_encode};
use serde::Deserialize;

use super::words::said;
use super::{
    OPEN, PATH, Port, answered, around, counted, failed, go, notice, offering_address, opened, with,
};
use crate::AppState;
use crate::circulation::ok;
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::CourseItemsRemove;

fn address() -> String {
    format!("{PATH}/devolver")
}

/// The branch the list is of and its page.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    /// The number of a branch, `todas`, or nothing for the active one.
    biblioteca: String,
    pagina: Option<usize>,
}

/// How many Items of `branch` are to put back, for the hub.
pub(crate) async fn opening_count(state: &AppState, branch: Option<BranchId>) -> Option<u64> {
    let day = today(state);
    let read = with(state.modules.courses()?, move |port| {
        port.to_put_back(day, branch, 0)
    });
    u64::try_from(read.await.ok()?.total).ok()
}

/// `GET /equipe/circulacao/cursos/devolver`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, &address());
    page(&state, (&session, &port), &asked, notice).await
}

async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    asked: &Asked,
    notice: Option<Notice>,
) -> Response {
    let mut branches = crate::active_branch::branches(state, session).await;
    let all = asked.biblioteca == "todas" || branches.is_empty();
    let typed = asked.biblioteca.parse().ok();
    let at = typed
        .filter(|typed| branches.iter().any(|one| one.id == *typed))
        .or_else(|| {
            let active = branches.iter().find(|one| one.selected);
            active.or(branches.first()).map(|one| one.id)
        })
        .filter(|_| !all);
    for one in &mut branches {
        one.selected = Some(one.id) == at;
    }
    let page = asked.pagina.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(ITEMS_PAGE_SIZE);
    let day = today(state);
    let read = with(port, move |port| {
        port.to_put_back(day, at.map(BranchId), offset)
    });
    let found: BackPage = match read.await {
        Ok(found) => found,
        Err(error) => return failed(&error, &OPEN),
    };
    let codes = match codes(state).await {
        Ok(codes) => codes,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let branch = at.map_or_else(|| "todas".to_owned(), |at| at.to_string());
    let (previous, next) = around((page, ITEMS_PAGE_SIZE, found.total), |page| {
        format!("{}?biblioteca={branch}&pagina={page}", address())
    });
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let page = ItemsBackPage {
        t,
        csrf: &session.csrf,
        url: address(),
        notice,
        puts_back: session.identity.can(NEEDED),
        all,
        branches,
        branch,
        total: counted(t, "courses-back-total", found.total),
        rows: found.items.iter().map(|one| row(t, &codes, one)).collect(),
        page,
        previous,
        next,
    };
    answered(&page, refused)
}

async fn codes(state: &AppState) -> Result<CodeLists, StatusCode> {
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.codes()).await {
        Ok(Ok(codes)) => Ok(codes),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// A place by its names: the location and the collection it has.
fn place(t: &I18n, codes: &CodeLists, (location, collection): Stand) -> String {
    let named: Vec<&str> = [
        location.map(|id| codes.location(id)),
        collection.map(|id| codes.collection(id)),
    ]
    .into_iter()
    .flatten()
    .collect();
    if named.is_empty() {
        t.get("courses-back-general")
    } else {
        named.join(" · ")
    }
}

fn row(t: &I18n, codes: &CodeLists, one: &ItemToPutBack) -> BackRow {
    let barcode = one
        .barcode
        .clone()
        .unwrap_or_else(|| one.item.0.to_string());
    BackRow {
        id: one.item.0,
        href: format!(
            "/equipe/circulacao/exemplar?codigo={}",
            url_encode(&barcode)
        ),
        barcode,
        title: one.title.clone(),
        call_number: one.call_number.clone().unwrap_or_default(),
        branch: codes.branch(one.home).to_owned(),
        stands: place(t, codes, one.stands),
        goes: place(t, codes, one.goes),
        course: one.course.clone(),
        course_url: offering_address(one.offering),
        ended: one.ended.map_or_else(
            || t.get("courses-state-off"),
            |last| t.get_with("courses-state-ended", "date", &shown(t, last)),
        ),
        next: one.next.as_ref().map(|(course, first)| {
            t.get_texts(
                "courses-back-next",
                &[("course", course), ("date", &shown(t, *first))],
            )
        }),
        on_loan: one.on_loan,
    }
}

/// What a person sent: the barcode read, or the line chosen.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    exemplar: Option<i64>,
    #[serde(default)]
    biblioteca: String,
    #[serde(default)]
    pagina: Option<usize>,
}

/// `POST /equipe/circulacao/cursos/devolver`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, port) = match opened(&state, &headers, Some(NEEDED)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let command = CourseCommand::PutBack {
        which: typed.exemplar.map_or_else(
            || WhichItem::Barcode(typed.codigo.clone()),
            |item| WhichItem::Item(ItemId(item)),
        ),
        today: today(&state),
    };
    let actor = session.identity.id;
    let asked = Asked {
        biblioteca: typed.biblioteca,
        pagina: typed.pagina,
    };
    match with(&port, move |port| port.change_course(actor, command)).await {
        Ok(output) => {
            // It is put back already: without the names, the answer says so and no more.
            let place = match (output, codes(&state).await) {
                (CourseOutput::PutBack(_, goes), Ok(codes)) => place(t, &codes, goes),
                _ => String::new(),
            };
            let said = if place.is_empty() {
                t.get("courses-back-done-plain")
            } else {
                t.get_with("courses-back-done", "place", &place)
            };
            let to = format!(
                "{}?biblioteca={}&pagina={}",
                address(),
                url_encode(&asked.biblioteca),
                asked.pagina.unwrap_or(1).max(1)
            );
            go(&state, (&headers, &session), &to, ok(said))
        }
        Err(CourseError::Refused(refusal)) => {
            let notice = said(t, &refusal);
            page(&state, (&session, &port), &asked, Some(notice)).await
        }
        Err(error) => failed(&error, &[NEEDED]),
    }
}
