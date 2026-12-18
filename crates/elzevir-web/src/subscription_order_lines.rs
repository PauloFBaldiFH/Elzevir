// SPDX-License-Identifier: GPL-3.0-or-later
//! The order lines that pay for a serial subscription, on its page
//! (docs/specs/acquisitions/orders.md, item 25; Koha: the acquisition details of
//! `serials/subscription-detail.pl`).

use elzevir_app::order_lines::PaidLine;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::acquisitions::basket_totals::line_total;
use elzevir_web_templates::{I18n, SubscriptionOrderRow};

use crate::AppState;
use crate::baskets::{basket_page, orders};
use crate::budgets::balance_text;
use crate::order_line_pages::{line_page_of, line_sum, rounding, status_text};
use crate::patrons::shown;
use crate::session::ActiveSession;

/// The lines that pay for `subscription`, newest first, for staff who work with baskets,
/// since each row links its basket (item 4); none for others, or when the lines cannot
/// be read, so the subscription's page still draws.
pub(crate) async fn rows(
    state: &AppState,
    session: &ActiveSession,
    subscription: SubscriptionId,
) -> Vec<SubscriptionOrderRow> {
    let Some(lines) = state.order_lines.clone().filter(|_| orders(session)) else {
        return Vec::new();
    };
    let paid = tokio::task::spawn_blocking(move || lines.subscription_lines(subscription)).await;
    let Ok(Ok(paid)) = paid else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    let rounding = rounding(state);
    paid.into_iter()
        .map(|paid| row(t, &paid, rounding))
        .collect()
}

/// The row of `paid`: its cost is the line's total, as the basket's page sums it.
fn row(
    t: &I18n,
    paid: &PaidLine,
    rounding: elzevir_domain::acquisitions::totals::PriceRounding,
) -> SubscriptionOrderRow {
    let line = &paid.line;
    let total = line_total(&line_sum(line), rounding);
    SubscriptionOrderRow {
        href: line_page_of(line.id),
        number: line.id.0,
        basket: paid.basket_name.clone(),
        basket_href: basket_page(line.basket),
        created: shown(t, line.created_on),
        status: status_text(t, line.status),
        fund: line.fund_code.clone(),
        copies: format!("{} / {}", line.received, line.terms.quantity),
        cost_excluded: balance_text(t, total.excluded),
        cost_included: balance_text(t, total.included),
    }
}
