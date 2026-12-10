// SPDX-License-Identifier: GPL-3.0-or-later
//! The search filters of `switch-from-koha`: each filter the staff saw becomes a saved
//! search (docs/specs/catalog/advanced-search.md, item 57).

use std::fmt::Write as _;

use elzevir_app::catalog::{CatalogCommand, CatalogReader, CatalogRefusal};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::koha_migration::{KohaPlan, SearchFilterLeftover};
use elzevir_app::saved_searches::{SavedSearchChange, SavedSearchRefusal};
use elzevir_store::{CommandFailed, ElzevirStore};
use elzevir_web_templates::url_encode;

/// What the step did, with Koha's key and name of each filter it left out or changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchFiltersDone {
    /// Saved searches created.
    pub(crate) brought: usize,
    /// Filters whose name a saved search already has, from an earlier switch or another
    /// filter.
    pub(crate) again: Vec<(u64, String)>,
    /// Filters whose name was cut to 100 characters.
    pub(crate) shortened: Vec<(u64, String)>,
    /// Filters left out, by why.
    pub(crate) left: Vec<(u64, String, Leftover)>,
}

/// Why a filter did not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leftover {
    /// Read from the dump.
    Read(SearchFilterLeftover),
    /// Its search is longer than a saved search keeps.
    TooLong,
}

/// The parameters as the listing's address writes them.
fn address(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{name}={}", url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The saved searches, after the catalog, whose codes name the places.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<SearchFiltersDone, String> {
    let places = store.koha_places().map_err(|e| e.to_string())?;
    let planned = plan.search_filters_plan(&places);
    let mut done = SearchFiltersDone {
        left: planned
            .left
            .into_iter()
            .map(|(id, name, why)| (id, name, Leftover::Read(why)))
            .collect(),
        ..SearchFiltersDone::default()
    };
    for search in planned.searches {
        let named = (search.koha_id, search.name.clone());
        let change = SavedSearchChange::Create {
            name: search.name,
            address: address(&search.search.pairs()),
        };
        let answer = store
            .submit(WriteCommand::Catalog(CatalogCommand::ChangeSavedSearch(
                change,
            )))
            .map_err(|e| e.to_string())?
            .wait();
        match answer {
            Ok(_) => done.brought += 1,
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::SavedSearch(
                SavedSearchRefusal::NameTaken,
            )))) => {
                done.again.push(named);
                continue;
            }
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::SavedSearch(
                SavedSearchRefusal::BadAddress,
            )))) => {
                done.left.push((named.0, named.1, Leftover::TooLong));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        }
        if search.shortened {
            done.shortened.push(named);
        }
    }
    Ok(done)
}

const fn leftover(why: Leftover) -> &'static str {
    match why {
        Leftover::Read(SearchFilterLeftover::OpacOnly) => {
            "shown only in the OPAC, which has no saved searches"
        }
        Leftover::Read(SearchFilterLeftover::Hidden) => "shown nowhere",
        Leftover::Read(SearchFilterLeftover::NoName) => "without a name",
        Leftover::Read(SearchFilterLeftover::Unreadable) => "query or limits unreadable",
        Leftover::TooLong => "longer than a saved search keeps",
    }
}

/// The report: the filters' keys and names, which are the library's settings.
pub(crate) fn report(done: &SearchFiltersDone) -> String {
    let mut text = format!(
        "saved searches: {} brought from Koha's search filters, {} with a name already saved\n",
        done.brought,
        done.again.len()
    );
    // Writing to a String cannot fail.
    for (id, name) in &done.again {
        writeln!(
            text,
            "search filter {id} \"{name}\" not brought: its name is already saved"
        )
        .unwrap_or_default();
    }
    for (id, name) in &done.shortened {
        writeln!(
            text,
            "search filter {id} comes as \"{name}\", its name cut to 100 characters"
        )
        .unwrap_or_default();
    }
    for (id, name, why) in &done.left {
        writeln!(
            text,
            "search filter {id} \"{name}\" left out: {}",
            leftover(*why)
        )
        .unwrap_or_default();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_the_one_the_listing_writes() {
        let pairs = [
            ("q".to_owned(), "maré alta".to_owned()),
            ("f".to_owned(), "location:3".to_owned()),
        ];
        assert_eq!(address(&pairs), "q=mar%C3%A9%20alta&f=location%3A3");
    }
}
