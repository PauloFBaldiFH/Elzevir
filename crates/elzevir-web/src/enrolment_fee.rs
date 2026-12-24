// SPDX-License-Identifier: GPL-3.0-or-later
//! How the screens say the enrolment fee of a patron category before it is charged
//! (docs/specs/circulation/enrolment-fee.md, items 10 to 14).

use std::sync::Arc;

use elzevir_app::patrons::PatronCategory;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::circulation::money;

/// A category as a list offers it, with its fee beside the name.
pub(crate) fn beside(t: &I18n, name: String, fee: Option<Money>) -> String {
    match fee {
        Some(fee) => t.get_texts(
            "enrolment-fee-beside",
            &[("category", &name), ("amount", &money(t, fee))],
        ),
        None => name,
    }
}

/// Whether the change to another category charges the fee of the new one; no when the
/// choice cannot be read, so that a list opens without the amounts.
pub(crate) async fn on_change(state: &AppState) -> bool {
    crate::policy_in_force::read(state)
        .await
        .is_ok_and(|policy| policy.fee_on_category_change().value)
}

/// The categories without the fees a change of category does not charge.
pub(crate) async fn charged_on_change(
    state: &AppState,
    categories: Vec<PatronCategory>,
) -> Vec<PatronCategory> {
    if categories.iter().all(|category| category.fee.is_none()) || on_change(state).await {
        return categories;
    }
    let free = |category| PatronCategory {
        fee: None,
        ..category
    };
    categories.into_iter().map(free).collect()
}

/// The fee of a category; none also when it cannot be read.
pub(crate) async fn of(state: &AppState, category: PatronCategoryId) -> Option<Money> {
    let desk = Arc::clone(state.patrons.as_ref()?);
    let categories = tokio::task::spawn_blocking(move || desk.categories())
        .await
        .ok()?
        .ok()?;
    let found = |other: &PatronCategory| other.id == category;
    categories.into_iter().find(found)?.fee
}

/// The button that renews the enrolment, with what it adds to the account (item 11).
pub(crate) async fn renew_button(state: &AppState, category: PatronCategoryId) -> String {
    let t = &state.inner.i18n;
    match of(state, category).await {
        Some(fee) => t.get_with("patron-enrolment-renew-fee", "amount", &money(t, fee)),
        None => t.get("patron-enrolment-renew"),
    }
}
