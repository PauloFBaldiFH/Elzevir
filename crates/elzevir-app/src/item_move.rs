// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an Item to another Instance (docs/specs/catalog/moving.md).

use elzevir_domain::catalog::{InstanceId, ItemId};
use serde::{Deserialize, Serialize};

use crate::catalog::CatalogReadError;
use crate::listing::{self, CatalogListing, Scan};

/// `catalog.move_item`: an Item, read at `version`, goes to the Instance `to` with its
/// holds.
///
/// Koha: `Koha::Item::move_to_biblio`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMove {
    /// The Item.
    pub item: ItemId,
    /// The Item's `row_version` when the screen read it.
    pub version: i64,
    /// The destination Instance.
    pub to: InstanceId,
}

/// What the move dialog shows of the Item before it moves (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovingItem {
    /// The Item.
    pub item: ItemId,
    /// The Instance it belongs to now.
    pub instance: InstanceId,
    /// Its `row_version`, sent back with the command.
    pub version: i64,
    /// Barcode.
    pub barcode: Option<String>,
    /// Call number.
    pub call_number: Option<String>,
    /// Current holds that name it, which move with it (item 2).
    pub holds: usize,
}

/// The prefix of a record number as the canvas and the RDF export write it.
const INSTANCE_PREFIX: &str = "bf:Instance/";

/// The Instance named by what was typed or dropped for the destination (item 11):
/// `bf:Instance/{id}`; else a barcode or an ISBN, by the search field's own rule; else a
/// record number. `None` when nothing matches; whether a number names a stored Instance
/// is for the caller to read.
///
/// # Errors
///
/// When storage fails.
pub fn destination<L: CatalogListing + ?Sized>(
    listing: &L,
    text: &str,
) -> Result<Option<InstanceId>, CatalogReadError> {
    let text = text.trim();
    if let Some(number) = text.strip_prefix(INSTANCE_PREFIX) {
        return Ok(record_number(number));
    }
    if let Scan::Known(owner) = listing::scan(listing, text)? {
        return Ok(Some(owner.instance));
    }
    Ok(record_number(text))
}

/// A positive record number, written in digits alone.
pub(crate) fn record_number(text: &str) -> Option<InstanceId> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .map(InstanceId)
}
