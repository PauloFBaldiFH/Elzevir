// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscriptions a new order line can pay for (docs/specs/acquisitions/orders.md,
//! item 25): the record search also finds the serial subscriptions it names, each leading
//! to its line's form, or saying why it cannot be ordered.
//!
//! Koha: `acqui/newordersubscription.pl`.

use std::sync::Arc;

use elzevir_app::order_lines::OrderLines;
use elzevir_app::subscription_search::{SubscriptionIndex, SubscriptionQuery};
use elzevir_app::subscriptions::{SubscriptionLine, Subscriptions};
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{I18n, OrderLineSubscriptionChoice};
use jiff::civil::Date;

use crate::AppState;
use crate::patrons::shown;
use crate::serials::patterns::today;

/// Most subscriptions the search offers.
const CHOICES: usize = 10;

/// Why a subscription found cannot be ordered, if it can't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blocked {
    /// Bought through another vendor than the basket's (Koha: "Cannot be ordered").
    OtherVendor,
    /// It has a line not yet received (Koha: `subscriptionCurrentlyOnOrder`).
    OnOrder,
}

/// A subscription found, with why it cannot be ordered, if it can't.
struct Found {
    line: SubscriptionLine,
    blocked: Option<Blocked>,
}

/// The subscriptions `search` finds, for a basket of `vendor`; none without serials, for
/// a blank search, or when the index cannot be read (the record search still works).
pub(crate) async fn choices(
    state: &AppState,
    lines: &Arc<dyn OrderLines>,
    vendor: VendorId,
    search: &str,
    action: &str,
) -> Vec<OrderLineSubscriptionChoice> {
    let (Some(index), Some(subscriptions)) = (
        state.subscription_index.clone(),
        state.subscriptions.clone(),
    ) else {
        return Vec::new();
    };
    if search.is_empty() {
        return Vec::new();
    }
    let words = search.to_owned();
    let reader = Arc::clone(lines);
    let day = today(state);
    let found = tokio::task::spawn_blocking(move || {
        find(&*index, &*subscriptions, &*reader, &words, vendor, day)
    })
    .await;
    let Ok(Some(found)) = found else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    found
        .into_iter()
        .map(|found| choice(t, found, action))
        .collect()
}

/// Reads the subscriptions `words` find and whether each can be ordered.
fn find(
    index: &dyn SubscriptionIndex,
    subscriptions: &dyn Subscriptions,
    lines: &dyn OrderLines,
    words: &str,
    vendor: VendorId,
    today: Date,
) -> Option<Vec<Found>> {
    let query = SubscriptionQuery {
        words,
        branch: None,
        vendor: None,
        // Koha's search lists every state, closed and expired included.
        state: None,
        ending: None,
        today,
    };
    let page = index.search(&query, 0, CHOICES).ok()?;
    let found = subscriptions.lines(&page.subscriptions).ok()?;
    found
        .into_iter()
        .map(|line| {
            let named = line.subscription.draft.vendor;
            let blocked = if named.is_some_and(|named| named != vendor) {
                Some(Blocked::OtherVendor)
            } else {
                let order = lines.subscription_order(line.subscription.id).ok()?;
                order
                    .is_some_and(|order| order.on_order)
                    .then_some(Blocked::OnOrder)
            };
            Some(Found { line, blocked })
        })
        .collect()
}

/// The choice of `found`: its form, or why it cannot be ordered.
fn choice(t: &I18n, found: Found, action: &str) -> OrderLineSubscriptionChoice {
    let subscription = &found.line.subscription;
    let mut detail = found.line.issns.clone();
    detail.push(t.get_with(
        "order-line-subscription-number",
        "number",
        &subscription.id.0.to_string(),
    ));
    if let Some(end) = subscription.end_date {
        detail.push(t.get_with("order-line-subscription-ends", "day", &shown(t, end)));
    }
    let (url, blocked) = match found.blocked {
        None => (
            Some(format!("{action}?assinatura={}", subscription.id.0)),
            String::new(),
        ),
        Some(Blocked::OnOrder) => (None, t.get("order-line-subscription-on-order")),
        Some(Blocked::OtherVendor) => (None, t.get("order-line-subscription-other-vendor")),
    };
    OrderLineSubscriptionChoice {
        url,
        title: found.line.title,
        detail: detail.join(" · "),
        blocked,
    }
}
