// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an order line to another vendor's open basket on its own page
//! (docs/specs/acquisitions/orders.md, item 20; Koha: `transferorder.pl`): the vendor is
//! chosen first, then one of its open baskets. Both lines' pages name the move.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::baskets::{BasketId, StoredBasket};
use elzevir_app::order_lines::{
    LineChangeRefusal, LineCommand, LineId, LineOutput, OrderLines, StoredLine,
};
use elzevir_app::order_transfers::{LineTransfer, TransferEnd};
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_web_templates::{
    I18n, Notice, OrderLineMove, StaffOrderLineTransfer, TransferBasket, TransferVendor,
};
use serde::Deserialize;

use crate::baskets::{Opened, blocking, manages};
use crate::circulation::{now, refused};
use crate::order_line_pages::{Shown, line_page_of, open_line, send};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page that moves line `id`.
fn transfer_page_of(id: LineId) -> String {
    format!("{}/transferir", line_page_of(id))
}

/// Whether `line` may move: not cancelled, nothing received, and its basket managed by
/// the operator (item 20; Koha's `TransferOrder` returns for a received order).
fn movable(opened: &Opened, basket: &StoredBasket, line: &StoredLine) -> bool {
    matches!(line.status, LineStatus::New | LineStatus::Ordered)
        && line.received == 0
        && manages(&opened.session, basket)
}

/// The link to the move page of `line`, when it may move, and where it came from and
/// went to.
pub(crate) async fn moving(
    t: &I18n,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    basket: &StoredBasket,
    line: Option<&StoredLine>,
) -> Result<(Option<String>, Vec<OrderLineMove>), Box<Response>> {
    let Some(line) = line else {
        return Ok((None, Vec::new()));
    };
    let reader = Arc::clone(lines);
    let id = line.id;
    let transfers = blocking(move || reader.transfers(id)).await?;
    let moves = [
        transfers
            .from
            .map(|end| shown_end(t, "order-line-moved-from", &end)),
        transfers
            .to
            .map(|end| shown_end(t, "order-line-moved-to", &end)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let page = movable(opened, basket, line).then(|| transfer_page_of(line.id));
    Ok((page, moves))
}

/// One end of a move as the line's page names it, linking the other line.
fn shown_end(t: &I18n, label: &str, end: &TransferEnd) -> OrderLineMove {
    OrderLineMove {
        label: t.get(label),
        text: t.get_texts(
            "order-line-moved-text",
            &[
                ("vendor", end.vendor_name.as_str()),
                ("basket", end.basket_name.as_str()),
                ("day", shown(t, end.on).as_str()),
            ],
        ),
        href: line_page_of(end.line),
    }
}

/// The vendor chosen on the move page.
#[derive(Deserialize)]
pub(crate) struct TransferParams {
    #[serde(default)]
    fornecedor: Option<i64>,
}

/// `GET /equipe/aquisicao/linhas/{id}/transferir` (item 20): the vendors with an open
/// basket, then the chosen vendor's open baskets.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<TransferParams>,
) -> Response {
    let (opened, _, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    page(&state, &opened, &shown, params.fornecedor, Vec::new()).await
}

/// The move as posted.
#[derive(Deserialize)]
pub(crate) struct TransferForm {
    csrf: String,
    row_version: i64,
    cesta: i64,
    #[serde(default)]
    fornecedor: Option<i64>,
}

/// `POST /equipe/aquisicao/linhas/{id}/transferir` (item 20): moves the line, then shows
/// its copy's page; a refusal shows the move page again with the reason.
pub(crate) async fn transfer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<TransferForm>,
) -> Response {
    let (opened, lines, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = LineCommand::Transfer(LineTransfer {
        id: LineId(id),
        row_version: form.row_version,
        basket: BasketId(form.cesta),
        at: now(&state),
    });
    let t = &state.inner.i18n;
    match send(&opened, &lines, command).await {
        Ok(Ok(LineOutput::Transferred(done))) => {
            Redirect::to(&format!("{}?transferida=1", line_page_of(done.to))).into_response()
        }
        Ok(Err(LineChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            let notices = vec![refused(t.get(refusal.message_key()))];
            page(&state, &opened, &shown, form.fornecedor, notices).await
        }
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// The move page of the line `shown` holds, with `vendor`'s open baskets once one is
/// chosen; a line that may not move goes back to its page.
async fn page(
    state: &AppState,
    opened: &Opened,
    shown: &Shown,
    vendor: Option<i64>,
    notices: Vec<Notice>,
) -> Response {
    let Shown::Stored { basket, line } = shown else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !movable(opened, basket, line) {
        return Redirect::to(&line_page_of(line.id)).into_response();
    }
    let (vendors, baskets) = match choices(opened, basket.id, vendor).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffOrderLineTransfer {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
        heading: line.title.clone(),
        line_page: line_page_of(line.id),
        action: transfer_page_of(line.id),
        row_version: line.row_version,
        notices,
        vendors,
        chosen: vendor,
        baskets,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The vendors with an open basket, by name, and `vendor`'s open baskets other than
/// `own`, once a vendor is chosen.
async fn choices(
    opened: &Opened,
    own: BasketId,
    vendor: Option<i64>,
) -> Result<(Vec<TransferVendor>, Option<Vec<TransferBasket>>), Box<Response>> {
    let baskets = Arc::clone(&opened.baskets);
    let counts = blocking(move || baskets.counts()).await?;
    let vendors = Arc::clone(&opened.vendors);
    let listed = blocking(move || vendors.vendors()).await?;
    let offered = listed
        .into_iter()
        .filter(|line| counts.get(&line.id).is_some_and(|count| count.open > 0))
        .map(|line| TransferVendor {
            selected: vendor == Some(line.id.0),
            id: line.id.0,
            name: line.name,
        })
        .collect();
    let Some(vendor) = vendor else {
        return Ok((offered, None));
    };
    let baskets = Arc::clone(&opened.baskets);
    let open = blocking(move || baskets.baskets(VendorId(vendor)))
        .await?
        .into_iter()
        .filter(|basket| basket.closed_on.is_none() && basket.id != own)
        .map(|basket| TransferBasket {
            id: basket.id.0,
            name: basket.name,
        })
        .collect();
    Ok((offered, Some(open)))
}
