// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items the checkout offers when a code belongs to none and the library chose to look
//! for it in the catalog (docs/specs/circulation/desk-search.md).

use std::sync::Arc;

use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::desk_search::{DeskSearch, FoundItem, find};
use elzevir_app::loans::CheckoutRefusal;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{DeskFound, DeskFoundItem, I18n, url_encode};

use crate::AppState;

/// Whether the library chose the search; a choice that cannot be read is Koha's default,
/// no search.
pub(crate) async fn chosen(state: &AppState) -> bool {
    let Some(settings) = state.circulation_settings.clone() else {
        return false;
    };
    tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .is_ok_and(|policy| policy.is_ok_and(|policy| policy.item_barcode_fallback_search().value))
}

/// What the page offers after `refusal` to lend `text`: nothing unless no Item has the
/// code, the library chose the search and there is something to look for (items 1 and 2).
pub(crate) async fn offer(
    state: &AppState,
    refusal: &CirculationRefusal,
    text: &str,
) -> Option<DeskFound> {
    let unknown = matches!(
        refusal,
        CirculationRefusal::Checkout(CheckoutRefusal::UnknownBarcode)
    );
    let text = text.trim().to_owned();
    if !unknown || text.is_empty() || !chosen(state).await {
        return None;
    }
    let index = Arc::clone(&state.inner.opac.index);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let asked = text.clone();
    let read = tokio::task::spawn_blocking(move || {
        let found = find(&*index, &*catalog, &asked).ok()?;
        let branches = catalog.codes().ok()?.branches;
        Some((found, branches))
    })
    .await
    .ok()
    .flatten();
    let t = &state.inner.i18n;
    let Some((found, branches)) = read else {
        // The refusal of the checkout stands on its own (item 8).
        return Some(DeskFound {
            title: t.get("desk-search-failed"),
            ..DeskFound::default()
        });
    };
    let branch = |id: BranchId| {
        branches
            .iter()
            .find(|branch| branch.id == id)
            .map(|branch| branch.name.clone())
            .unwrap_or_default()
    };
    found.map(|found| shown(t, &text, found, branch))
}

/// The list as the page writes it.
fn shown(
    t: &I18n,
    text: &str,
    found: DeskSearch,
    branch: impl Fn(BranchId) -> String,
) -> DeskFound {
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let title = t.get_with(
        match (found.records, found.items.is_empty()) {
            (0, _) => "desk-search-none",
            (_, true) => "desk-search-no-items",
            (_, false) => "desk-search-title",
        },
        "text",
        text,
    );
    let cut = found.cut() && !found.items.is_empty();
    DeskFound {
        title,
        cut: cut.then(|| {
            t.get_numbers(
                "desk-search-cut",
                &[
                    ("shown", count(found.items.len())),
                    ("items", count(found.total)),
                    ("read", count(found.read)),
                    ("records", count(found.records)),
                ],
            )
        }),
        catalog: (cut || found.records > 0 && found.items.is_empty())
            .then(|| format!("/equipe/acervo?q={}", url_encode(text))),
        items: found
            .items
            .into_iter()
            .map(|item| line(t, item, &branch))
            .collect(),
    }
}

/// One Item of the list, with what keeps it from being on the shelf (item 4).
fn line(t: &I18n, found: FoundItem, branch: &impl Fn(BranchId) -> String) -> DeskFoundItem {
    let states: Vec<String> = found
        .item
        .statuses()
        .into_iter()
        .map(|status| crate::facets::item_status(t, status).unwrap_or_else(|| status.to_owned()))
        .collect();
    DeskFoundItem {
        lend: t.get_texts(
            "desk-search-lend",
            &[("barcode", &found.barcode), ("title", &found.title)],
        ),
        facts: [
            found.item.call_number,
            found
                .item
                .inventory_number
                .map(|number| t.get_with("desk-search-inventory", "number", &number)),
            Some(branch(found.item.home_branch)),
        ]
        .into_iter()
        .flatten()
        .filter(|fact| !fact.is_empty())
        .collect::<Vec<String>>()
        .join(" · "),
        state: (!states.is_empty()).then(|| states.join(", ")),
        title: found.title,
        author: found.author,
        barcode: found.barcode,
    }
}
