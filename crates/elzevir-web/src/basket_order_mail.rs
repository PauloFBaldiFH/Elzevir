// SPDX-License-Identifier: GPL-3.0-or-later
//! "Send order": a basket's order e-mailed at once to its vendor
//! (docs/specs/acquisitions/orders.md, item 8).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::basket_mail::prepare_order;
use elzevir_app::baskets::{BasketChangeRefusal, BasketCommand, BasketId, BasketOutput};
use elzevir_app::order_lines::StoredLine;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::baskets::{
    basket_page, basket_page_of, blocking, manages, open, posted_form, send, stored_basket,
    unavailable, vendor_of,
};
use crate::budgets::amount_text;
use crate::circulation::refused;
use crate::print_notices::built_in_text;

/// The action of the basket's "Send order" button.
pub(crate) fn send_order_of(id: BasketId) -> String {
    format!("{}/enviar", basket_page(id))
}

/// One line of the order's e-mail: its title, how many copies and the list price
/// (Koha's `ACQORDER` loop: title, quantity and list price).
fn mail_line(t: &I18n, line: &StoredLine) -> String {
    let quantity = line.terms.quantity.to_string();
    let price = amount_text(t, line.terms.list_price);
    match &line.currency {
        Some(currency) => t.get_texts(
            "notice-order-line",
            &[
                ("title", line.title.as_str()),
                ("quantity", quantity.as_str()),
                ("price", price.as_str()),
                ("currency", currency.as_str()),
            ],
        ),
        None => t.get_texts(
            "notice-order-line-no-currency",
            &[
                ("title", line.title.as_str()),
                ("quantity", quantity.as_str()),
                ("price", price.as_str()),
            ],
        ),
    }
}

/// `POST /equipe/aquisicao/cestas/{id}/enviar` (item 8): sends the order to the vendor's
/// contacts for orders, then records it on the basket; nothing is recorded unless the
/// e-mail went.
pub(crate) async fn send_order(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if let Err(response) = posted_form(&opened.session, pairs) {
        return *response;
    }
    let (Some(mail), Some(lines)) = (state.order_mail.clone(), state.order_lines.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = BasketId(id);
    let stored = match stored_basket(&opened, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let refusal =
        |stored, refusal| basket_page_of(&state, &opened, stored, None, Vec::new(), Some(refusal));
    if !manages(&opened.session, &stored) {
        return refusal(stored, BasketChangeRefusal::NotYours).await;
    }
    let vendor = match vendor_of(&opened.vendors, stored.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let baskets = Arc::clone(&opened.baskets);
    let read = blocking(move || {
        let lines = lines.lines(id).map_err(|_| ())?;
        let text = baskets.order_text().map_err(|_| ())?;
        Ok::<_, ()>((lines, text))
    })
    .await;
    let (lines, text) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let prepared = match prepare_order(&vendor, &stored, &lines) {
        Ok(prepared) => prepared,
        Err(refused) => return refusal(stored, refused).await,
    };
    let text = text.unwrap_or_else(|| built_in_text(state.library_texts(), NoticeTextKind::Order));
    let written: Vec<String> = prepared
        .lines
        .iter()
        .map(|line| mail_line(state.library_texts(), line))
        .collect();
    let message = prepared.message(&text, &written);
    let to = message.to.email.clone();
    let sent = tokio::task::spawn_blocking(move || mail.send_order(&message)).await;
    if !matches!(sent, Ok(Ok(()))) {
        let notices = vec![refused(t.get("basket-order-mail-failed"))];
        return basket_page_of(&state, &opened, stored, None, notices, None).await;
    }
    let command = BasketCommand::RecordOrderMail {
        id,
        sent_at: jiff::Timestamp::now(),
        to,
    };
    match send(&opened, command).await {
        Ok(Ok(
            BasketOutput::OrderMailed(_) | BasketOutput::Saved { .. } | BasketOutput::Deleted(_),
        )) => Redirect::to(&format!("{}?enviado=1", basket_page(id))).into_response(),
        // Only the switch writes Koha's baskets.
        Ok(Ok(BasketOutput::Switched(_))) => unavailable(),
        // The e-mail went: the page says it was not recorded rather than sending again.
        Ok(Err(_)) => {
            let notices = vec![refused(t.get("basket-order-mail-unrecorded"))];
            basket_page_of(&state, &opened, stored, None, notices, None).await
        }
        Err(response) => *response,
    }
}
