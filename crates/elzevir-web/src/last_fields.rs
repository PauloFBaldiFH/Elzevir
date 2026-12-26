// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields a staff account last searched the catalog by, offered in the empty advanced
//! panel (docs/specs/catalog/advanced-search.md, items 64 to 67).

use std::sync::Arc;

use axum::http::HeaderMap;
use elzevir_app::search_combination::{CombinationUsed, SearchCombination};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{FacetStrip, I18n, LastFields};

use crate::AppState;
use crate::catalog::CatalogParams;
use crate::saved_searches::SAVED_PARAM;
use crate::session::ActiveSession;

/// The query parameter that asks for the panel with the last fields.
const PARAM: &str = "fields";
/// Its only value.
const LAST: &str = "last";

/// The combination stored for the account; none when it cannot be read, since the search
/// works without it.
async fn stored(state: &AppState, staff: StaffId) -> Option<SearchCombination> {
    let accounts = Arc::clone(state.staff_navigations.as_ref()?);
    tokio::task::spawn_blocking(move || accounts.last_combination(staff))
        .await
        .ok()?
        .ok()?
}

/// Whether the person made this search, rather than a link fetched ahead of a click, a saved
/// search opened by its name, or another page of a search already seen (item 65).
fn searched(headers: &HeaderMap, pairs: &[(String, String)]) -> bool {
    let ahead = headers
        .get("sec-fetch-dest")
        .is_some_and(|dest| dest == "empty");
    let named = |wanted: &str| pairs.iter().any(|(name, _)| name == wanted);
    !ahead && !named(SAVED_PARAM) && !named("from")
}

/// Keeps the combination of the search shown for the account when it is another one, and
/// offers the last one in a panel that searches nothing yet.
pub(crate) async fn keep_and_offer(
    state: &AppState,
    session: &ActiveSession,
    (headers, pairs): (&HeaderMap, &[(String, String)]),
    params: &CatalogParams,
    strip: &mut Option<FacetStrip>,
) {
    let Some(panel) = strip.as_mut().and_then(|strip| strip.panel.as_mut()) else {
        return;
    };
    let staff = session.identity.id;
    let asked = params.listing();
    if let Some(used) = SearchCombination::of(asked.rows, asked.sort) {
        if searched(headers, pairs) && stored(state, staff).await.as_ref() != Some(&used) {
            keep(state, staff, used);
        }
        return;
    }
    if asked.rows.first.has_text() {
        return;
    }
    let Some(last) = stored(state, staff).await else {
        return;
    };
    let taken = pairs
        .iter()
        .any(|(name, value)| name == PARAM && value == LAST);
    if taken {
        crate::advanced_panel::wait_for_text(panel, &last);
    } else {
        panel.last_fields = Some(LastFields {
            url: format!("{}&advanced=1&{PARAM}={LAST}", asked.url()),
            names: names(&last, &state.inner.i18n),
        });
    }
}

/// Stores the combination behind the answer: a search does not wait for it, and does not
/// fail with it.
fn keep(state: &AppState, staff: StaffId, combination: SearchCombination) {
    let Some(accounts) = state.staff_navigations.clone() else {
        return;
    };
    tokio::task::spawn_blocking(move || {
        // Not kept, the next search of these fields keeps them: there is nobody to tell.
        accounts
            .keep_combination(CombinationUsed { staff, combination })
            .ok()
    });
}

/// The fields' names, in the order of the rows.
fn names(combination: &SearchCombination, t: &I18n) -> String {
    combination
        .fields()
        .map(|field| t.get(crate::facets::field_key(field)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(raw: &[(&str, &str)]) -> Vec<(String, String)> {
        raw.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn only_a_search_the_person_made_is_kept() {
        let mut headers = HeaderMap::new();
        let search = pairs(&[("in", "title"), ("q", "atlas")]);
        assert!(searched(&headers, &search));
        headers.insert("sec-fetch-dest", "document".parse().unwrap());
        assert!(searched(&headers, &search));
        assert!(!searched(&headers, &pairs(&[("q", "a"), ("saved", "3")])));
        assert!(!searched(&headers, &pairs(&[("q", "a"), ("from", "20")])));
        headers.insert("sec-fetch-dest", "empty".parse().unwrap());
        assert!(!searched(&headers, &search));
    }
}
