// SPDX-License-Identifier: GPL-3.0-or-later
//! The form that receives one order line into an invoice
//! (docs/specs/acquisitions/receiving.md, items 12 to 16 and 19; Koha: `orderreceive.pl`,
//! `finishreceive.pl`).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::invoices::{InvoiceCommand, InvoiceId, InvoiceOutput, StoredInvoice};
use elzevir_app::order_lines::{LineId, StoredLine};
use elzevir_app::order_receipts::{LineReceipt, OrderedItem, ReceiptPrice};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::receiving_price::offered_price;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{BasketChoice, BasketFact, I18n, StaffReceipt};
use jiff::civil::Date;

use crate::AppState;
use crate::baskets::blocking;
use crate::budgets::{amount_field, amount_text, decimal_mark};
use crate::circulation::refused;
use crate::invoice_receiving::{receiver, receiving_page};
use crate::invoices::{Opened, open_to_post, read, refused_field, send};
use crate::render;
use crate::serials::patterns::today;
use crate::suggestion_cost::fund_groups;
use crate::vendor_purchasing::scaled_text;

/// The form as posted.
#[derive(Debug, Default, Clone)]
pub(crate) struct Posted {
    csrf: String,
    versao_linha: i64,
    versao_nota: i64,
    exemplares: String,
    dia: String,
    fundo: String,
    preco: String,
    moeda: String,
    imposto: String,
    reposicao: String,
    nota: String,
    /// The Items ticked, as posted (item 16).
    itens: Vec<String>,
}

impl Posted {
    /// The form from its fields; `item` repeats, once for each Item ticked.
    fn of(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                // A version that does not read is a stale one, which the writer refuses.
                "versao_linha" => posted.versao_linha = value.trim().parse().unwrap_or(0),
                "versao_nota" => posted.versao_nota = value.trim().parse().unwrap_or(0),
                "exemplares" => posted.exemplares = value,
                "dia" => posted.dia = value,
                "fundo" => posted.fundo = value,
                "preco" => posted.preco = value,
                "moeda" => posted.moeda = value,
                "imposto" => posted.imposto = value,
                "reposicao" => posted.reposicao = value,
                "nota" => posted.nota = value,
                "item" => posted.itens.push(value),
                _ => {}
            }
        }
        posted
    }
}

/// The invoice, the line and whether the vendor's invoice prices include tax.
struct Read {
    invoice: StoredInvoice,
    line: StoredLine,
    includes_tax: bool,
    /// Whether the line's basket is standing (item 15).
    standing: bool,
    /// The library's active currency and those offered, when it keeps currencies.
    currencies: Vec<(CurrencyCode, bool)>,
    /// The line's Items still on order (item 16).
    items: Vec<OrderedItem>,
}

/// Reads invoice `id` and line `line`; a line that is not one of the invoice's vendor's
/// lines waiting answers 404, and the writer checks it again.
async fn read_both(
    state: &AppState,
    opened: &Opened,
    id: InvoiceId,
    line: LineId,
) -> Result<Read, Box<Response>> {
    let invoice = read(&opened.invoices, id).await?;
    let not_found = || Box::new(StatusCode::NOT_FOUND.into_response());
    let invoices = Arc::clone(&opened.invoices);
    let vendor = invoice.vendor;
    let standing = blocking(move || invoices.awaiting_lines(vendor))
        .await?
        .into_iter()
        .find(|awaiting| awaiting.line == line)
        .ok_or_else(not_found)?
        .standing;
    let lines = state.order_lines.clone().ok_or_else(not_found)?;
    let stored = blocking(move || lines.line(line))
        .await?
        .ok_or_else(not_found)?;
    let invoices = Arc::clone(&opened.invoices);
    let items = blocking(move || invoices.items_on_order(line)).await?;
    let vendors = Arc::clone(&opened.vendors);
    let vendor = invoice.vendor;
    let includes_tax = blocking(move || vendors.vendor(vendor))
        .await?
        .is_none_or(|stored| stored.vendor.purchasing.invoice_includes_tax);
    let currencies = match state.currencies.clone() {
        Some(currencies) => blocking(move || currencies.currencies())
            .await?
            .into_iter()
            .filter_map(|currency| match currency.state {
                CurrencyState::Active => Some((currency.code, true)),
                CurrencyState::Offered => Some((currency.code, false)),
                CurrencyState::Archived => None,
            })
            .collect(),
        None => Vec::new(),
    };
    Ok(Read {
        invoice,
        line: stored,
        includes_tax,
        standing,
        currencies,
        items,
    })
}

/// The form's fields as the line offers them (item 12): the copies still awaited (one on
/// a standing line), today, the line's fund, the offered price (item 13), its tax rate,
/// replacement price and note.
fn offered(t: &I18n, read: &Read, today: Date) -> Posted {
    let line = &read.line;
    let awaited = if read.standing {
        1
    } else {
        line.terms.quantity.saturating_sub(line.received)
    };
    let stored = &line.prices.stored;
    Posted {
        versao_linha: line.row_version,
        versao_nota: read.invoice.row_version,
        exemplares: awaited.to_string(),
        dia: today.to_string(),
        fundo: line.fund.0.to_string(),
        preco: amount_field(
            t,
            offered_price(stored.unit, stored.estimated, read.includes_tax),
        ),
        imposto: scaled_text(line.terms.tax_rate.ten_thousandths(), 2, decimal_mark(t)),
        reposicao: amount_field(t, line.prices.form.replacement),
        nota: line.terms.note.clone(),
        // The first Items are ticked, one for each copy awaited (Koha: `orderreceive.tt`).
        itens: read
            .items
            .iter()
            .take(usize::from(awaited))
            .map(|item| item.id.0.to_string())
            .collect(),
        ..Posted::default()
    }
}

/// The line's Items still on order as boxes, ticked as posted (item 16).
fn item_boxes(t: &I18n, read: &Read, posted: &Posted) -> Vec<BasketChoice> {
    read.items
        .iter()
        .map(|item| {
            let value = item.id.0.to_string();
            BasketChoice {
                label: match &item.barcode {
                    Some(barcode) => t.get_texts(
                        "receipt-item",
                        &[("barcode", barcode), ("library", &item.library)],
                    ),
                    None => t.get_texts(
                        "receipt-item-no-barcode",
                        &[("id", &value), ("library", &item.library)],
                    ),
                },
                selected: posted.itens.contains(&value),
                value,
            }
        })
        .collect()
}

async fn page(
    state: &AppState,
    opened: &Opened,
    read: &Read,
    posted: &Posted,
    refusal: Option<(&'static str, &str)>,
) -> Response {
    let t = &state.inner.i18n;
    let invoices = Arc::clone(&opened.invoices);
    let staff = opened.session.identity.id;
    let kept = read.line.fund;
    let funds = match blocking(move || invoices.fund_choices(staff, Some(kept))).await {
        Ok(funds) => funds,
        Err(response) => return *response,
    };
    let line = &read.line;
    let fact = |key: &str, value: String| BasketFact {
        label: t.get(key),
        value,
    };
    let notices: Vec<_> = refusal.iter().map(|(_, key)| refused(t.get(key))).collect();
    let mut response = render(&StaffReceipt {
        t,
        csrf: &opened.session.csrf,
        heading: t.get_with("receipt-heading", "title", &line.title),
        back: receiving_page(read.invoice.id),
        notices,
        facts: vec![
            fact("receipt-fact-basket", line.basket.0.to_string()),
            fact("receipt-fact-fund", line.fund_code.clone()),
            fact(
                "receipt-fact-copies",
                t.get_numbers(
                    "receiving-copies-of",
                    &[
                        ("received", u64::from(line.received)),
                        ("quantity", u64::from(line.terms.quantity)),
                    ],
                ),
            ),
            fact(
                "receipt-fact-estimated",
                amount_text(t, line.prices.stored.estimated.included),
            ),
            fact(
                "receipt-fact-unit",
                amount_text(t, line.prices.stored.unit.included),
            ),
        ],
        action: format!("{}/{}", receiving_page(read.invoice.id), line.id.0),
        line_version: posted.versao_linha,
        invoice_version: posted.versao_nota,
        copies: posted.exemplares.clone(),
        most: if read.standing {
            elzevir_domain::acquisitions::receipt::MAX_STANDING_COPIES
        } else {
            line.terms.quantity.saturating_sub(line.received).max(1)
        },
        received_on: posted.dia.clone(),
        funds: fund_groups(t, &funds, &posted.fundo),
        price: posted.preco.clone(),
        currencies: read
            .currencies
            .iter()
            .map(|(code, active)| BasketChoice {
                value: if *active {
                    String::new()
                } else {
                    code.as_str().to_owned()
                },
                label: if *active {
                    t.get_with("receipt-currency-active", "code", code.as_str())
                } else {
                    code.as_str().to_owned()
                },
                selected: if *active {
                    posted.moeda.trim().is_empty()
                } else {
                    posted.moeda.trim() == code.as_str()
                },
            })
            .collect(),
        tax_rate: posted.imposto.clone(),
        replacement: posted.reposicao.clone(),
        note: posted.nota.clone(),
        items: item_boxes(t, read, posted),
        refused_field: refusal
            .map(|(field, _)| field)
            .unwrap_or_default()
            .to_owned(),
    });
    if refusal.is_some() && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/notas-fiscais/{id}/receber/{line}` (items 12 and 19).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
) -> Response {
    let opened = match receiver(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match read_both(&state, &opened, InvoiceId(id), LineId(line)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let posted = offered(&state.inner.i18n, &read, today(&state));
    page(&state, &opened, &read, &posted, None).await
}

/// What the form typed, or the field it cannot read and the Fluent key that says why.
fn receipt(
    t: &I18n,
    read: &Read,
    posted: &Posted,
    rules: (
        elzevir_domain::acquisitions::totals::PriceRounding,
        ItemStatusChange,
    ),
) -> Result<LineReceipt, (&'static str, &'static str)> {
    let mark = decimal_mark(t);
    let copies = posted
        .exemplares
        .trim()
        .parse::<u16>()
        .map_err(|_| ("copies", "receipt-error-copies"))?;
    let received_on = posted
        .dia
        .trim()
        .parse::<Date>()
        .map_err(|_| ("day", "receipt-error-day"))?;
    let fund = posted
        .fundo
        .trim()
        .parse::<i64>()
        .map(FundId)
        .map_err(|_| ("fund", "receipt-error-fund"))?;
    let amount =
        Amount::parse(&posted.preco, mark).map_err(|_| ("price", "receipt-error-price"))?;
    let price = match posted.moeda.trim() {
        "" => ReceiptPrice::Local(amount),
        code => ReceiptPrice::Foreign {
            amount,
            currency: CurrencyCode::parse(code)
                .map_err(|_| ("currency", "receipt-error-not-foreign"))?,
        },
    };
    let tax_rate = match TaxRate::parse(&posted.imposto, mark) {
        Ok(Some(rate)) => rate,
        Ok(None) => read.line.terms.tax_rate,
        Err(_) => return Err(("tax_rate", "receipt-error-tax-rate")),
    };
    let replacement = match posted.reposicao.trim() {
        "" => read.line.prices.form.replacement,
        text => {
            Amount::parse(text, mark).map_err(|_| ("replacement", "receipt-error-replacement"))?
        }
    };
    Ok(LineReceipt {
        line: read.line.id,
        line_version: posted.versao_linha,
        invoice: read.invoice.id,
        invoice_version: posted.versao_nota,
        copies,
        received_on,
        fund,
        price,
        tax_rate,
        replacement,
        note: posted.nota.clone(),
        rounding: rules.0,
        items: posted
            .itens
            .iter()
            .map(|item| item.trim().parse::<i64>().map(ItemId))
            .collect::<Result<_, _>>()
            .map_err(|_| ("items", "receipt-error-item-not-on-line"))?,
        item_status: rules.1,
    })
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/receber/{line}` (items 12 to 15):
/// receives the line and returns to the receiving page.
pub(crate) async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let posted = Posted::of(pairs);
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::ReceiveOrders) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match read_both(&state, &opened, InvoiceId(id), LineId(line)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rules = (
        state.inner.config.fund_values.rounding,
        state.inner.config.receipt_item_statuses.received,
    );
    let typed = match receipt(t, &read, &posted, rules) {
        Ok(typed) => typed,
        Err(problem) => return page(&state, &opened, &read, &posted, Some(problem)).await,
    };
    match send(&opened, InvoiceCommand::Receive(typed)).await {
        Ok(Ok(InvoiceOutput::Received(_))) => {
            Redirect::to(&format!("{}?recebida=1", receiving_page(read.invoice.id))).into_response()
        }
        Ok(Err(refusal)) => {
            let problem = (refused_field(refusal), refusal.message_key());
            page(&state, &opened, &read, &posted, Some(problem)).await
        }
        // A receipt answers only "received".
        Ok(Ok(_)) => crate::baskets::unavailable(),
        Err(response) => *response,
    }
}
