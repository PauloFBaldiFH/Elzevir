// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines received on an invoice, as its page lists them, with the totals by tax
//! rate, and what each invoice received, as the list counts it
//! (docs/specs/acquisitions/receiving.md, invoices item 9; Koha: `invoice.pl`,
//! `invoices.pl`).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::response::Response;
use elzevir_app::invoices::{InvoiceId, StoredInvoice};
use elzevir_app::order_receipts::{InvoiceLine, ReceiptCount, invoice_line_totals};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket_totals::{Sums, line_total};
use elzevir_domain::acquisitions::currency::CurrencyState;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_web_templates::{
    BasketSumsRow, BasketTotalsView, I18n, InvoiceLineRow, InvoiceLinesView,
};

use crate::AppState;
use crate::baskets::{basket_page, blocking};
use crate::budgets::{amount_text, balance_text, decimal_mark};
use crate::invoices::Opened;
use crate::patrons::shown;
use crate::vendor_purchasing::scaled_text;

/// Where line `line`'s page is.
fn line_page(line: &InvoiceLine) -> String {
    format!("/equipe/aquisicao/linhas/{}", line.line.0)
}

/// The received lines of `stored`, their totals, and the invoice's total with its
/// adjustments and shipping cost (Koha: `invoice.tt`, "Total + adjustments + shipment
/// cost").
pub(crate) async fn view(
    state: &AppState,
    opened: &Opened,
    stored: &StoredInvoice,
) -> Result<InvoiceLinesView, Box<Response>> {
    let invoices = Arc::clone(&opened.invoices);
    let invoice = stored.id;
    let (lines, adjustments) = blocking(move || {
        let lines = invoices.invoice_lines(invoice)?;
        let adjustments = invoices.adjustments(invoice)?;
        Ok::<_, elzevir_app::invoices::InvoicesError>((lines, adjustments))
    })
    .await?;
    let currency = match state.currencies.clone() {
        Some(currencies) => blocking(move || currencies.currencies())
            .await?
            .into_iter()
            .find(|currency| currency.state == CurrencyState::Active)
            .map(|currency| currency.code.as_str().to_owned()),
        None => None,
    };
    let t = &state.inner.i18n;
    let rounding = state.technical().price_rounding().value;
    let shipping = Balance::from(stored.invoice.shipping.unwrap_or(Amount::ZERO)).millionths();
    let extra = adjustments.iter().fold(shipping, |sum, adjustment| {
        sum + i128::from(adjustment.adjustment.adjustment.amount)
    });
    Ok(lines_view(
        t,
        &lines,
        rounding,
        currency,
        Balance::from_millionths(extra),
    ))
}

/// The view of `lines` in `currency`, `extra` (the adjustments and the shipping cost)
/// added to the grand totals.
fn lines_view(
    t: &I18n,
    lines: &[InvoiceLine],
    rounding: PriceRounding,
    currency: Option<String>,
    extra: Balance,
) -> InvoiceLinesView {
    let totals = invoice_line_totals(lines, rounding);
    let mark = decimal_mark(t);
    let row = |label: String, sums: &Sums| BasketSumsRow {
        label,
        quantity: sums.quantity,
        tax_excluded: balance_text(t, sums.tax_excluded),
        tax_value: balance_text(t, sums.tax_value),
        tax_included: balance_text(t, sums.tax_included),
    };
    let view = (!totals.by_rate.is_empty()).then(|| BasketTotalsView {
        currency,
        by_rate: totals
            .by_rate
            .iter()
            .map(|(rate, sums)| {
                let rate = scaled_text(rate.ten_thousandths(), 2, mark);
                row(t.get_with("basket-totals-rate", "rate", &rate), sums)
            })
            .collect(),
        all: row(t.get("basket-totals-all"), &totals.all),
    });
    InvoiceLinesView {
        rows: lines
            .iter()
            .map(|line| line_row(t, line, rounding))
            .collect(),
        totals: view,
        grand_excluded: balance_text(t, totals.all.tax_excluded + extra),
        grand_included: balance_text(t, totals.all.tax_included + extra),
    }
}

/// One received line as the invoice's pages list it.
pub(crate) fn line_row(t: &I18n, line: &InvoiceLine, rounding: PriceRounding) -> InvoiceLineRow {
    InvoiceLineRow {
        href: line_page(line),
        title: line.title.clone(),
        basket_href: basket_page(line.basket),
        basket: line.basket_name.clone(),
        fund: line.fund_code.clone(),
        quantity: line.quantity,
        received_on: shown(t, line.received_on),
        estimated: amount_text(t, line.estimated.included),
        actual: amount_text(t, line.unit.included),
        total: balance_text(t, line_total(&line.sum(), rounding).included),
        invoice_price: line
            .invoice_price
            .as_ref()
            .map(|(amount, code)| {
                t.get_texts(
                    "invoice-line-invoice-price",
                    &[
                        ("amount", amount_text(t, *amount).as_str()),
                        ("currency", code.as_str()),
                    ],
                )
            })
            .unwrap_or_default(),
    }
}

/// What each of `invoices` received, in words, for the list (item 9; Koha:
/// `invoices.pl`, "Received biblios" and "Received items").
pub(crate) async fn received_texts(
    opened: &Opened,
    t: &I18n,
    invoices: Vec<InvoiceId>,
) -> Result<BTreeMap<InvoiceId, String>, Box<Response>> {
    let store = Arc::clone(&opened.invoices);
    let counts = blocking(move || store.receipt_counts(&invoices)).await?;
    Ok(counts
        .into_iter()
        .map(|(id, count)| (id, count_text(t, count)))
        .collect())
}

fn count_text(t: &I18n, count: ReceiptCount) -> String {
    t.get_numbers(
        "invoice-received-count",
        &[
            ("records", u64::try_from(count.records).unwrap_or(u64::MAX)),
            ("copies", u64::try_from(count.copies).unwrap_or(0)),
        ],
    )
}
