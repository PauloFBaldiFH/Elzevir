// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a basket as an EDIFACT file, on the page of the basket
//! (docs/specs/acquisitions/edifact.md, items 39 to 48).
//!
//! Koha: `acqui/basket.pl` (`edi_close_and_order`).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::basket_groups::{GroupId, StoredGroup};
use elzevir_app::baskets::{BasketId, StoredBasket};
use elzevir_app::edi::{
    EdiCommand, EdiError, EdiOrder, EdiOrderId, EdiOutput, Goes, order_file_name,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{EdiGroupOrders, EdiOrderRow, EdiOrdersPart};

use super::{failed, with, words};
use crate::AppState;
use crate::basket_groups;
use crate::baskets::{basket_page, basket_page_of, manages, open, stored_basket};
use crate::cash::{counted, go};
use crate::circulation::{ok, refused};
use crate::patrons::moment_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// What `stored` shows of its orders; `None` while the module is off, and when there is
/// neither an order nor a connection that takes one.
pub(crate) async fn part(
    state: &AppState,
    stored: &StoredBasket,
    manage: bool,
) -> Result<Option<EdiOrdersPart>, Box<Response>> {
    let Some(port) = state.modules.edi().cloned() else {
        return Ok(None);
    };
    let id = stored.id;
    let orders = with(&port, move |port| port.basket_orders(id)).await;
    let orders = orders.map_err(|error| Box::new(failed(&error, Permission::Orders)))?;
    if orders.by.is_none() && orders.made.is_empty() {
        return Ok(None);
    }
    let t = &state.inner.i18n;
    let row = |order: EdiOrder| EdiOrderRow {
        href: format!("{}/edifact/{}", basket_page(id), order.id.0),
        name: t.get_texts(
            "edi-orders-made-on",
            &[
                ("number", &order.number),
                ("moment", &moment_text(t, order.made_at)),
            ],
        ),
        test: order.test,
        goes: match order.goes {
            Goes::ByHand => String::new(),
            Goes::Waits => t.get("edi-order-waits"),
            Goes::Went(at) => t.get_with("edi-order-went", "moment", &moment_text(t, at)),
        },
    };
    let takes = manage && orders.by.is_some();
    Ok(Some(EdiOrdersPart {
        action: (takes && stored.closed_on.is_some())
            .then(|| format!("{}/edifact", basket_page(id))),
        test: orders.by.is_some_and(|(_, test)| test),
        open: takes && stored.closed_on.is_none(),
        changed: orders.changed,
        made: orders.made.into_iter().map(row).collect(),
    }))
}

/// What a person sent.
#[derive(Debug, serde::Deserialize)]
pub(crate) struct Typed {
    csrf: String,
    #[serde(default)]
    outro: Option<String>,
}

/// `POST /equipe/aquisicao/cestas/{id}/edifact`: makes the order.
pub(crate) async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(port) = state.modules.edi().cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !tokens_match(&opened.session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let basket = BasketId(number);
    let actor = opened.session.identity.id;
    let command = EdiCommand::Order {
        basket,
        another: typed.outro.is_some(),
    };
    let t = &state.inner.i18n;
    match with(&port, move |port| port.change_edi(actor, command)).await {
        Ok(EdiOutput::Ordered {
            again, unnumbered, ..
        }) => {
            let mut said = t.get(if again {
                "edi-ordered-again"
            } else {
                "edi-ordered"
            });
            if unnumbered > 0 {
                said.push(' ');
                said.push_str(&counted(t, "edi-ordered-unnumbered", unnumbered));
            }
            go(
                &state,
                (&headers, &opened.session),
                &basket_page(basket),
                ok(said),
            )
        }
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => {
            let stored = match stored_basket(&opened, basket).await {
                Ok(stored) => stored,
                Err(response) => return *response,
            };
            let notices = vec![refused(words::said(t, &refusal))];
            basket_page_of(&state, &opened, stored, None, notices, None).await
        }
        Err(error) => failed(&error, Permission::Orders),
    }
}

/// `GET /equipe/aquisicao/cestas/{id}/edifact/{order}`: the file of an order.
pub(crate) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((number, order)): Path<(i64, i64)>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(port) = state.modules.edi().cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let basket = BasketId(number);
    let stored = match stored_basket(&opened, basket).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    if !manages(&opened.session, &stored) {
        return crate::refusal::lacks(&[Permission::AllOrders]);
    }
    match with(&port, move |port| {
        port.order_file(basket, EdiOrderId(order))
    })
    .await
    {
        Ok(Some((_, bytes))) => crate::report_download::attachment(
            "application/octet-stream",
            &order_file_name(basket, EdiOrderId(order)),
            bytes,
        ),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => failed(&error, Permission::Orders),
    }
}

/// Makes the orders of a closed group; `None` for who cannot, while the module is off, and
/// when no connection takes the orders of its vendor (item 99).
pub(crate) async fn of_group(
    state: &AppState,
    session: &ActiveSession,
    stored: &StoredGroup,
) -> Result<Option<EdiGroupOrders>, Box<Response>> {
    let orders = [Permission::Orders, Permission::AllOrders];
    let Some(port) = state.modules.edi().cloned() else {
        return Ok(None);
    };
    if !stored.closed || !orders.into_iter().any(|one| session.identity.can(one)) {
        return Ok(None);
    }
    let baskets = stored.baskets.clone();
    let read = with(&port, move |port| {
        (baskets.into_iter())
            .map(|basket| port.basket_orders(basket))
            .collect::<Result<Vec<_>, _>>()
    });
    let read = read.await;
    let read = read.map_err(|error| Box::new(failed(&error, Permission::Orders)))?;
    let by = read.iter().find_map(|one| one.by.as_ref());
    Ok(by.map(|(_, test)| EdiGroupOrders {
        action: format!("{}/edifact", basket_groups::group_page(stored.id)),
        test: *test,
        changed: read.iter().any(|one| one.changed),
    }))
}

/// `POST /equipe/aquisicao/grupos/{id}/edifact`: makes the order of each basket, or none.
///
/// Koha: `acqui/basketgroup.pl` (`generate_edifact_orders`)
pub(crate) async fn make_of_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let opened = match basket_groups::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(port) = state.modules.edi().cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !tokens_match(&opened.session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let group = GroupId(number);
    let actor = opened.session.identity.id;
    let command = EdiCommand::OrderGroup {
        group,
        another: typed.outro.is_some(),
    };
    let t = &state.inner.i18n;
    let notice = match with(&port, move |port| port.change_edi(actor, command)).await {
        Ok(EdiOutput::GroupOrdered(made)) => {
            let new = made.iter().filter(|one| !one.again).count();
            let unnumbered: usize = made.iter().map(|one| one.unnumbered).sum();
            let mut said = counted(t, "edi-group-ordered", new);
            if unnumbered > 0 {
                said.push(' ');
                said.push_str(&counted(t, "edi-ordered-unnumbered", unnumbered));
            }
            ok(said)
        }
        Ok(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => refused(words::said(t, &refusal)),
        Err(error) => return failed(&error, Permission::Orders),
    };
    basket_groups::told(&state, &opened, group, notice).await
}
