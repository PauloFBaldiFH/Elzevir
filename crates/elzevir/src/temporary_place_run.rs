// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells the search, every hour, of the Items whose temporary place began or ended
//! (docs/specs/catalog/temporary-places.md, item 14). Every other screen asks the days itself.

use std::sync::Arc;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::tasks::TaskEnd;
use elzevir_store::ElzevirStore;
use jiff::civil::Date;

fn told(store: &ElzevirStore, today: Date) -> Option<usize> {
    // Nothing is written when nothing turned, which is almost every hour.
    if !store.temporary_places_turned(today).ok()? {
        return Some(0);
    }
    let command = WriteCommand::Catalog(CatalogCommand::TemporaryPlacesInSearch);
    match store.submit(command).ok()?.wait().ok()? {
        WriteOutput::Catalog(CatalogOutput::PlacesInSearch(records)) => Some(records),
        _ => None,
    }
}

/// Sends those records to the search; the history of the tasks says how many.
pub(crate) async fn tell(store: &Arc<ElzevirStore>, today: Date) -> TaskEnd {
    let store = Arc::clone(store);
    match tokio::task::spawn_blocking(move || told(&store, today)).await {
        Ok(Some(records)) => TaskEnd::done(u64::try_from(records).unwrap_or(u64::MAX)),
        _ => TaskEnd::FAILED,
    }
}
