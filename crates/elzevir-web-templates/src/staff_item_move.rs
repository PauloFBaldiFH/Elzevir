// SPDX-License-Identifier: GPL-3.0-or-later
//! The move dialog of an Item (docs/specs/catalog/moving.md, items 11 to 13).

use askama::Template;

use crate::I18n;

/// The body of the move dialog: the Item, where it is, where it goes, and what moves with
/// it.
#[derive(Template)]
#[template(path = "staff_item_move.html")]
pub struct ItemMoveDialog<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The Item.
    pub item: i64,
    /// The Item's `row_version`, sent back with the command.
    pub version: i64,
    /// Barcode, if any.
    pub barcode: Option<String>,
    /// Call number, if any.
    pub call_number: Option<String>,
    /// The Instance the Item belongs to now.
    pub from: MoveRecord,
    /// The destination, once found.
    pub to: Option<MoveRecord>,
    /// What was typed for the destination.
    pub query: String,
    /// Why the destination cannot take the Item, as a Fluent key.
    pub problem: Option<&'static str>,
    /// Current holds that name the Item.
    pub holds: u64,
}

/// An Instance as the dialog names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRecord {
    /// Instance id.
    pub id: i64,
    /// Title.
    pub title: String,
    /// Place, publisher and date, as one line.
    pub imprint: Option<String>,
}

impl ItemMoveDialog<'_> {
    /// "N holds move with it".
    #[must_use]
    pub fn holds_text(&self) -> String {
        self.t.get_numbers("move-holds", &[("count", self.holds)])
    }

    /// "Record N".
    #[must_use]
    pub fn record_text(&self, record: &MoveRecord) -> String {
        self.t.get_numbers(
            "move-record",
            &[("id", u64::try_from(record.id).unwrap_or_default())],
        )
    }
}
