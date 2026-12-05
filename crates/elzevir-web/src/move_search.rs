// SPDX-License-Identifier: GPL-3.0-or-later
//! The destinations a move dialog lists for what was typed when it names none exactly:
//! the catalog's own search, by title, agent or subject (docs/specs/catalog/moving.md,
//! items 11 and 24).

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::search::{SearchHit, SearchIndex, SearchQuery, SearchScope};

/// Most destinations a dialog lists; a longer list is a cue to type more.
pub(crate) const MAX_CHOICES: usize = 8;

/// Hits read to fill the list: Instances of one Work count once.
const HITS: usize = 40;

/// The best hits for `text`, as the staff search field ranks them. A record number written
/// as `bf:Instance/…` or `bf:Work/…` names one record or none, so it is not searched.
pub(crate) fn hits(
    index: &dyn SearchIndex,
    text: &str,
) -> Result<Vec<SearchHit>, CatalogReadError> {
    if text.starts_with("bf:") {
        return Ok(Vec::new());
    }
    index
        .search(&SearchQuery::words(text), SearchScope::Staff, 0, HITS)
        .map(|results| results.hits)
        .map_err(|error| CatalogReadError(error.0))
}
