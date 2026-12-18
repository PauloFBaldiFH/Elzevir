// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving lines into an invoice: the vendor's lines waiting, filtered by title, ISBN
//! and basket, and the lines the invoice received, with what each fund received
//! (docs/specs/acquisitions/receiving.md, item 19; Koha: `parcel.pl`).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::invoices::{InvoiceId, StoredInvoice};
use elzevir_app::order_receipts::{AwaitingLine, InvoiceLine};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::basket_totals::line_total;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_web_templates::{AwaitingRow, FundReceivedRow, I18n, StaffReceiving};
use serde::Deserialize;

use crate::baskets::{basket_page, blocking};
use crate::budgets::{amount_text, balance_text};
use crate::circulation::ok;
use crate::invoices::{Opened, invoice_page, open, read};
use crate::{AppState, render};

/// Where invoice `id` receives lines.
pub(crate) fn receiving_page(id: InvoiceId) -> String {
    format!("{}/receber", invoice_page(id))
}

/// The page's query string: the filters, and the notice of the last receipt.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ReceivingParams {
    #[serde(default)]
    titulo: String,
    #[serde(default)]
    isbn: String,
    #[serde(default)]
    cesta: String,
    /// Set after a receipt.
    #[serde(default)]
    recebida: Option<String>,
}

impl ReceivingParams {
    /// Whether `line` passes the filters: each filter typed is found, without regard to
    /// case, in the title or the basket's name; the ISBN's digits in the record's.
    fn keeps(&self, line: &AwaitingLine) -> bool {
        let has = |text: &str, typed: &str| {
            let typed = typed.trim().to_lowercase();
            typed.is_empty() || text.to_lowercase().contains(&typed)
        };
        let digits = |text: &str| {
            text.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_lowercase()
        };
        let isbn = digits(&self.isbn);
        has(&line.title, &self.titulo)
            && has(&line.basket_name, &self.cesta)
            && (isbn.is_empty()
                || line
                    .isbn
                    .as_deref()
                    .is_some_and(|stored| digits(stored).contains(&isbn)))
    }
}

/// The operator who receives, or the answer that ends the request (Koha's `parcel.pl`
/// needs `order_receive`).
pub(crate) fn receiver(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if opened.session.identity.can(Permission::ReceiveOrders) {
        Ok(opened)
    } else {
        Err(Box::new(StatusCode::FORBIDDEN.into_response()))
    }
}

/// `GET /equipe/aquisicao/notas-fiscais/{id}/receber` (item 19).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ReceivingParams>,
) -> Response {
    let opened = match receiver(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(&opened.invoices, InvoiceId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let invoices = Arc::clone(&opened.invoices);
    let (vendor, invoice) = (stored.vendor, stored.id);
    let closed = stored.state.closed_on().is_some();
    let read = blocking(move || {
        let awaiting = if closed {
            Vec::new()
        } else {
            invoices.awaiting_lines(vendor)?
        };
        let received = invoices.invoice_lines(invoice)?;
        Ok::<_, elzevir_app::invoices::InvoicesError>((awaiting, received))
    })
    .await;
    let (awaiting, received) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rounding = state.inner.config.fund_values.rounding;
    render(&view(t, &stored, &params, &awaiting, &received, rounding))
}

fn view<'a>(
    t: &'a I18n,
    stored: &StoredInvoice,
    params: &ReceivingParams,
    awaiting: &[AwaitingLine],
    received: &[InvoiceLine],
    rounding: PriceRounding,
) -> StaffReceiving<'a> {
    let mut funds: BTreeMap<&str, (i64, Balance)> = BTreeMap::new();
    let mut total = Balance::default();
    for line in received {
        let cost = line_total(&line.sum(), rounding).included;
        let fund = funds.entry(line.fund_code.as_str()).or_default();
        fund.0 += line.quantity;
        fund.1 = fund.1 + cost;
        total = total + cost;
    }
    StaffReceiving {
        t,
        heading: t.get_with("receiving-heading", "number", &stored.invoice.number),
        invoice_href: invoice_page(stored.id),
        shipments_href: crate::shipments::shipments_of(stored.vendor),
        notices: params
            .recebida
            .iter()
            .map(|_| ok(t.get("receipt-saved")))
            .collect(),
        closed: stored.state.closed_on().is_some(),
        title: params.titulo.clone(),
        isbn: params.isbn.clone(),
        basket: params.cesta.clone(),
        awaiting: awaiting
            .iter()
            .filter(|line| params.keeps(line))
            .map(|line| awaiting_row(t, stored.id, line))
            .collect(),
        received: received
            .iter()
            .map(|line| crate::invoice_lines::line_row(t, line, rounding))
            .collect(),
        funds: funds
            .into_iter()
            .map(|(fund, (quantity, cost))| FundReceivedRow {
                fund: fund.to_owned(),
                quantity,
                total: balance_text(t, cost),
            })
            .collect(),
        total: balance_text(t, total),
    }
}

fn awaiting_row(t: &I18n, invoice: InvoiceId, line: &AwaitingLine) -> AwaitingRow {
    let copies = if line.standing {
        t.get("receiving-copies-standing")
    } else {
        t.get_numbers(
            "receiving-copies-of",
            &[
                ("received", u64::try_from(line.received).unwrap_or(0)),
                ("quantity", u64::try_from(line.quantity).unwrap_or(0)),
            ],
        )
    };
    AwaitingRow {
        href: format!("{}/{}", receiving_page(invoice), line.line.0),
        title: line.title.clone(),
        isbn: line.isbn.clone().unwrap_or_default(),
        basket: line.basket_name.clone(),
        basket_href: basket_page(line.basket),
        fund: line.fund_code.clone(),
        copies,
        estimated: amount_text(t, line.estimated.included),
    }
}
