// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/nao-encontrados`: the Items a branch did not find on its shelves, and
//! the holds no branch can send (docs/specs/circulation/holds-to-pull.md, items 24 to 28).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::holds_to_pull::{ItemNotFound, StuckHold, StuckReason};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{I18n, NotFoundRow, Notice, StaffItemsNotFound, StuckRow, url_encode};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{Opened, back_office, ok, refusal_notices, refused};
use crate::holds_to_pull::{answered, branch};
use crate::patron_sight::work_at;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/nao-encontrados";

/// The branch the page is of; empty for every one.
#[derive(Default, Deserialize)]
pub(crate) struct NotFoundParams {
    biblioteca: Option<String>,
}

fn address(branch: Option<&str>) -> String {
    match branch.map(str::trim).filter(|branch| !branch.is_empty()) {
        Some(branch) => format!("{PATH}?biblioteca={}", url_encode(branch)),
        None => PATH.to_owned(),
    }
}

fn item_row(state: &AppState, t: &I18n, item: ItemNotFound) -> NotFoundRow {
    let place = [Some(item.branch), item.location];
    NotFoundRow {
        item: item.item.0,
        title: item.title,
        call_number: item.call_number.unwrap_or_default(),
        place: place.into_iter().flatten().collect::<Vec<_>>().join(", "),
        noted: crate::label_batches::stamp(
            state,
            "not-found-noted",
            &item.noted_at,
            item.noted_by.as_deref(),
        ),
        found_label: t.get_with("not-found-found-label", "barcode", &item.barcode),
        status_url: format!(
            "/equipe/circulacao/exemplar?codigo={}",
            url_encode(&item.barcode)
        ),
        barcode: item.barcode,
    }
}

fn hold_row(t: &I18n, hold: StuckHold, opens_queue: bool) -> StuckRow {
    StuckRow {
        title: hold.title,
        queue_url: opens_queue.then(|| format!("/equipe/circulacao/filas/{}", hold.instance.0)),
        pickup: hold.pickup,
        since: shown(t, hold.since),
        reason: match hold.reason {
            StuckReason::NotFound(count) => {
                t.get_numbers("not-found-why-not-found", &[("count", u64::from(count))])
            }
            StuckReason::NoneLeft => t.get("not-found-why-none-left"),
            StuckReason::Refused => t.get("not-found-why-refused"),
        },
    }
}

async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    asked: Option<&str>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(chosen) = branch(asked) else {
        return (StatusCode::BAD_REQUEST, "bad filter").into_response();
    };
    let at = match work_at(state, &session, chosen, Permission::CirculationBackOffice).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let of = at.branch;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        Ok::<_, ()>((codes, loans.items_not_found(of).map_err(|_| ())?))
    })
    .await;
    let Ok(Ok((codes, list))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let total = |key: &str, rows: usize| {
        t.get_numbers(key, &[("count", u64::try_from(rows).unwrap_or(u64::MAX))])
    };
    // The queue of a title opens with a permission of its own.
    let opens_queue = crate::waiting_holds::sees_waiting_holds(&session);
    let refusal = notices.iter().any(|notice| notice.refused);
    let page = render(&StaffItemsNotFound {
        t,
        csrf: &session.csrf,
        notices,
        branch: of.map(|branch| branch.0),
        every: at.every(),
        branches: at.options(codes.branches),
        items_total: total("not-found-items-total", list.items.len()),
        holds_total: total("not-found-holds-total", list.holds.len()),
        items: list
            .items
            .into_iter()
            .map(|item| item_row(state, t, item))
            .collect(),
        holds: list
            .holds
            .into_iter()
            .map(|hold| hold_row(t, hold, opens_queue))
            .collect(),
    });
    answered(page, refusal)
}

/// `GET /equipe/circulacao/nao-encontrados`.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<NotFoundParams>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let of = params.biblioteca.as_deref();
    let notices = match after_post::take(&state, &headers, &opened.0, &address(of)) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    };
    page(&state, opened, of, notices).await
}

/// The form that says an Item turned up.
#[derive(Deserialize)]
pub(crate) struct FoundForm {
    csrf: String,
    item: i64,
    #[serde(default)]
    biblioteca: Option<String>,
}

/// `POST /equipe/circulacao/nao-encontrados`: the Item was found on the shelf after all.
pub(crate) async fn found(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<FoundForm>,
) -> Response {
    let opened = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = CirculationCommand::ItemFoundAgain(ItemId(form.item));
    let (writer, actor) = (Arc::clone(&opened.2), opened.0.identity.id);
    let sent = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let of = form.biblioteca.as_deref();
    let notices = match sent {
        Ok(Ok(_)) => {
            let address = address(of);
            let kept = Kept::Notices(vec![ok(t.get("not-found-found-done"))]);
            let to = (address.as_str(), address.as_str());
            match after_post::see_other(&state, (&headers, &opened.0), to, kept) {
                Ok(response) => return response,
                Err(Kept::Notices(notices)) => notices,
                Err(_) => Vec::new(),
            }
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    page(&state, opened, of, notices).await
}
