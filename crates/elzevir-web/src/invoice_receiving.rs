// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving lines into an invoice: the vendor's lines waiting, filtered by title, ISBN
//! and basket, and the lines the invoice received, with what each fund received and the
//! button that undoes each receipt (docs/specs/acquisitions/receiving.md, items 19 and
//! 20; Koha: `parcel.pl`), and the field that reads the book in hand (items 24 to 27).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::invoices::{InvoiceCommand, InvoiceId, InvoiceOutput, StoredInvoice};
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{AwaitingLine, InvoiceLine, ReceiptUndo};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::basket_totals::line_total;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_web_templates::{
    AwaitingRow, FundReceivedRow, I18n, Notice, ReceivedLineRow, StaffReceiving,
};
use serde::Deserialize;

use crate::baskets::{basket_page, blocking};
use crate::budgets::{amount_text, balance_text};
use crate::circulation::{ok, refused};
use crate::invoice_reading::{self, Reading};
use crate::invoices::{Opened, invoice_page, open, open_to_post, read, send};
use crate::session::ActiveSession;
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
    /// The code read from a book (item 24).
    #[serde(default)]
    leitura: String,
    /// Set after a receipt: the line that holds the copies received, or `repetida`.
    #[serde(default)]
    recebida: Option<String>,
    /// Set after a receipt was undone.
    #[serde(default)]
    desfeito: Option<String>,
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
                    .isbns
                    .iter()
                    .any(|stored| digits(stored).contains(&isbn)))
    }

    /// What the last receipt or undo did, in words (items 23 and 25).
    fn done(&self, t: &I18n, received: &[InvoiceLine]) -> Vec<Notice> {
        let receipt = self.recebida.as_deref().map(|recebida| {
            if recebida == "repetida" {
                return t.get("receipt-already-saved");
            }
            let line = recebida.parse().ok().map(LineId);
            received
                .iter()
                .find(|row| Some(row.line) == line)
                .map_or_else(
                    || t.get("receipt-saved"),
                    |row| {
                        let copies = row.received.to_string();
                        t.get_texts(
                            "receipt-saved-title",
                            &[("copies", &copies), ("title", &row.title)],
                        )
                    },
                )
        });
        let undone = self.desfeito.as_deref().map(|desfeito| {
            t.get(if desfeito == "repetido" {
                "receipt-already-undone"
            } else {
                "receipt-undone"
            })
        });
        [receipt, undone].into_iter().flatten().map(ok).collect()
    }
}

/// Whether the operator receives orders, as `receiver` checks it.
pub(crate) fn receives_orders(state: &AppState, session: &ActiveSession) -> bool {
    crate::invoices::keeps_invoices(state, session)
        && session.identity.can(Permission::ReceiveOrders)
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
    page(&state, &opened, InvoiceId(id), &params, Vec::new()).await
}

/// The page of invoice `id` with `notices` above it, or the receipt form of the one line
/// that waits for the book read (item 24).
async fn page(
    state: &AppState,
    opened: &Opened,
    id: InvoiceId,
    params: &ReceivingParams,
    notices: Vec<Notice>,
) -> Response {
    let stored = match read(&opened.invoices, id).await {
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
        let items = invoices.received_items(invoice)?;
        Ok::<_, elzevir_app::invoices::InvoicesError>((awaiting, received, items))
    })
    .await;
    let (mut awaiting, received, items) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut reading = None;
    if !closed && !params.leitura.trim().is_empty() {
        let listed = invoice_reading::Page {
            vendor,
            awaiting: &awaiting,
            received: &received,
        };
        match invoice_reading::read(state, &opened.session, listed, &params.leitura).await {
            Ok(Reading::Line(line)) => {
                return Redirect::to(&format!("{}/{}", receiving_page(id), line.0)).into_response();
            }
            Ok(Reading::Said(answer, lines)) => {
                if let Some(lines) = lines {
                    awaiting.retain(|line| lines.contains(&line.line));
                }
                reading = Some(*answer);
            }
            Err(_) => return crate::baskets::unavailable(),
        }
    }
    let rounding = state.technical().price_rounding().value;
    let mut view = view(t, &stored, params, (&awaiting, &received), rounding);
    view.csrf = &opened.session.csrf;
    view.notices = params.done(t, &received);
    view.notices.extend(notices);
    view.reading = reading;
    if crate::label_batches::keeps_batches(state, &opened.session) {
        view.label_items = items.iter().map(|received| received.item.0).collect();
    }
    render(&view)
}

fn view<'a>(
    t: &'a I18n,
    stored: &StoredInvoice,
    params: &ReceivingParams,
    (awaiting, received): (&[AwaitingLine], &[InvoiceLine]),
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
        csrf: "",
        heading: t.get_with("receiving-heading", "number", &stored.invoice.number),
        invoice_href: invoice_page(stored.id),
        shipments_href: crate::shipments::shipments_of(stored.vendor),
        notices: Vec::new(),
        closed: stored.state.closed_on().is_some(),
        reading: None,
        label_items: Vec::new(),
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
            .map(|line| ReceivedLineRow {
                line: crate::invoice_lines::line_row(t, line, rounding),
                undo_href: undo_href(stored.id, line.line),
                version: line.row_version,
            })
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
        isbn: line.isbns.first().cloned().unwrap_or_default(),
        basket: line.basket_name.clone(),
        basket_href: basket_page(line.basket),
        fund: line.fund_code.clone(),
        copies,
        estimated: amount_text(t, line.estimated.included),
    }
}

/// Where the receipt of `line` on invoice `invoice` is undone.
fn undo_href(invoice: InvoiceId, line: LineId) -> String {
    format!("{}/{}/desfazer", receiving_page(invoice), line.0)
}

/// The undo button's form.
#[derive(Debug, Deserialize)]
pub(crate) struct UndoForm {
    csrf: String,
    /// The line's version on the page.
    versao: i64,
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/receber/{line}/desfazer` (item 20; Koha:
/// `parcel.pl`, `cud-cancelreceipt`): undoes the line's receipt and goes back to the
/// page, or shows it again with why the undo was refused.
pub(crate) async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
    Form(form): Form<UndoForm>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &form.csrf, Permission::ReceiveOrders) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let config = &state.inner.config;
    let command = InvoiceCommand::UndoReceipt(ReceiptUndo {
        line: LineId(line),
        line_version: form.versao,
        library: state.technical().create_items().value,
        item_status: config.receipt_item_statuses.undone,
        rounding: state.technical().price_rounding().value,
    });
    let invoice = InvoiceId(id);
    match send(&opened, command).await {
        Ok(Ok(InvoiceOutput::ReceiptUndone(_))) => {
            Redirect::to(&format!("{}?desfeito=1", receiving_page(invoice))).into_response()
        }
        Ok(Ok(_)) => crate::baskets::unavailable(),
        // Sent twice: the first sending did the work, so the answer is where it led.
        Ok(Err(elzevir_app::invoices::InvoiceChangeRefusal::AlreadyUndone)) => {
            Redirect::to(&format!("{}?desfeito=repetido", receiving_page(invoice))).into_response()
        }
        Ok(Err(refusal)) => {
            let notice = refused(state.inner.i18n.get(refusal.message_key()));
            let shown = page(
                &state,
                &opened,
                invoice,
                &ReceivingParams::default(),
                vec![notice],
            )
            .await;
            (StatusCode::UNPROCESSABLE_ENTITY, shown).into_response()
        }
        Err(response) => *response,
    }
}
