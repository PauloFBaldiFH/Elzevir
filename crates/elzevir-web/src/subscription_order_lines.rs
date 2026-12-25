// SPDX-License-Identifier: GPL-3.0-or-later
//! The cost of a serial subscription, on its page: the order lines that pay for it and
//! what they add up to by year (docs/specs/acquisitions/orders.md, item 25;
//! docs/specs/serials/subscriptions.md, item 24.8; Koha: the acquisition details of
//! `serials/subscription-detail.pl`).

use elzevir_app::order_lines::PaidLine;
use elzevir_app::subscription_figures::Figure;
use elzevir_app::subscription_panel::cost_by_year;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::acquisitions::basket_totals::{LineTotal, line_total};
use elzevir_web_templates::{I18n, SubscriptionCost, SubscriptionOrderRow, SubscriptionYear};

use crate::AppState;
use crate::baskets::{basket_page, orders};
use crate::budgets::balance_text;
use crate::invoices::{invoice_page, keeps_invoices};
use crate::order_line_pages::{line_page_of, line_sum, rounding, status_text};
use crate::patrons::shown;
use crate::serials::figures::Opened;
use crate::session::ActiveSession;

/// What `subscription` costs, its lines newest first; `None` without the Acquisitions
/// module. Baskets and invoices are links only for staff who may open them. Lines that
/// cannot be read are said so, and the subscription's page still draws.
pub(crate) async fn cost(
    state: &AppState,
    session: &ActiveSession,
    subscription: SubscriptionId,
    opened: &Opened<'_>,
) -> Option<SubscriptionCost> {
    let lines = state.order_lines.clone()?;
    let read = tokio::task::spawn_blocking(move || lines.subscription_lines(subscription)).await;
    let Ok(Ok(found)) = read else {
        return Some(SubscriptionCost {
            lines: None,
            years: Vec::new(),
        });
    };
    let t = &state.inner.i18n;
    let rounding = rounding(state);
    // The cost of a line is its total, as the basket's page sums it.
    let costs: Vec<(PaidLine, LineTotal)> = found
        .into_iter()
        .map(|line| {
            let total = line_total(&line_sum(&line.line), rounding);
            (line, total)
        })
        .collect();
    let years = cost_by_year(
        costs
            .iter()
            .map(|(paid, total)| (paid.line.created_on, paid.line.status, total.included)),
    );
    let opens = Links {
        baskets: orders(session),
        invoices: keeps_invoices(state, session),
    };
    Some(SubscriptionCost {
        lines: Some(
            costs
                .iter()
                .map(|(paid, total)| row(t, paid, *total, opens))
                .collect(),
        ),
        years: years
            .into_iter()
            .map(|(year, cost)| {
                let label = t.get_with("subscription-cost-year", "year", &year.to_string());
                SubscriptionYear {
                    year: year.to_string(),
                    cost: balance_text(t, cost),
                    rows: opened.rows(Figure::Cost { year }, &label),
                    label,
                }
            })
            .collect(),
    })
}

/// What the staff member may open from a row.
#[derive(Clone, Copy)]
struct Links {
    baskets: bool,
    invoices: bool,
}

/// The row of `paid`, which costs `total`.
fn row(t: &I18n, paid: &PaidLine, total: LineTotal, links: Links) -> SubscriptionOrderRow {
    let line = &paid.line;
    SubscriptionOrderRow {
        href: links.baskets.then(|| line_page_of(line.id)),
        number: line.id.0,
        basket: paid.basket_name.clone(),
        basket_href: links.baskets.then(|| basket_page(line.basket)),
        created: shown(t, line.created_on),
        status: status_text(t, line.status),
        fund: line.fund_code.clone(),
        invoice: paid
            .invoice
            .as_ref()
            .map(|(id, number)| (number.clone(), links.invoices.then(|| invoice_page(*id)))),
        copies: format!("{} / {}", line.received, line.terms.quantity),
        cost_excluded: balance_text(t, total.excluded),
        cost_included: balance_text(t, total.included),
    }
}
