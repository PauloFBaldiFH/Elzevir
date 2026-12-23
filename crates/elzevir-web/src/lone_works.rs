// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works with no Instance that a staff search finds
//! (docs/specs/catalog/moving.md, items 29 and 30).

use elzevir_app::catalog::{CatalogReadError, CatalogReader};
use elzevir_app::instance_move::MoveWork;
use elzevir_app::lone_works::{LoneWorkIndex, MOST_LISTED, find};
use elzevir_web_templates::{I18n, LoneWorkLine, LoneWorksLine};

use crate::AppState;
use crate::editing::family_page;

/// The Works found, with how many there are in all.
pub(crate) struct Found {
    total: usize,
    works: Vec<MoveWork>,
}

/// The Works with no Instance that have every word of `text`; `None` when there are none.
/// A reading that fails says nothing: the results below stand by themselves. Blocking.
pub(crate) fn found(state: &AppState, text: &str) -> Option<Found> {
    let index = state.lone_works.as_deref()?;
    let total = index.search(text, MOST_LISTED).ok()?.total;
    let works = find(index, &*state.inner.opac.catalog, text, MOST_LISTED).ok()?;
    (!works.is_empty()).then_some(Found { total, works })
}

/// The line over the results that names them.
pub(crate) fn line(t: &I18n, found: Found) -> LoneWorksLine {
    let total = u64::try_from(found.total).unwrap_or(u64::MAX);
    LoneWorksLine {
        heading: t.get_numbers("lone-works-found", &[("count", total)]),
        works: found
            .works
            .into_iter()
            .map(|work| LoneWorkLine {
                url: family_page(work.family),
                title: work.title,
                agent: work.agent,
            })
            .collect(),
        more: found.total > MOST_LISTED,
    }
}

/// `choices`, filled up to `most` with the Works with no Instance that `text` finds.
pub(crate) fn beside(
    index: Option<&dyn LoneWorkIndex>,
    catalog: &dyn CatalogReader,
    text: &str,
    most: usize,
    mut choices: Vec<MoveWork>,
) -> Result<Vec<MoveWork>, CatalogReadError> {
    if let Some(index) = index
        && choices.len() < most
        && !text.starts_with("bf:")
    {
        let mut lone = find(index, catalog, text, most)?;
        lone.retain(|work| !choices.iter().any(|known| known.id == work.id));
        choices.append(&mut lone);
        choices.truncate(most);
    }
    Ok(choices)
}
