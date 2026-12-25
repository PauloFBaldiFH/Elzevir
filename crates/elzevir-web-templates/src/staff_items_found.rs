// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a search as a list (docs/specs/catalog/items-as-a-list.md).

use askama::Template;

use crate::{FacetStrip, I18n};

/// The page.
#[derive(Template)]
#[template(path = "staff_items_found.html")]
pub struct StaffItemsFound<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The words searched for.
    pub query: String,
    /// Everything else of the address the form carries, as names and values.
    pub kept: Vec<(String, String)>,
    /// The first acquisition day, as typed.
    pub acquired_from: String,
    /// The last acquisition day, as typed.
    pub acquired_to: String,
    /// The same search as a list of titles.
    pub titles_url: String,
    /// The file with every Item of the list.
    pub csv_url: String,
    /// Where the call numbers of the whole list are checked.
    pub audit_url: String,
    /// The item batches with every Item of the list, when it takes them all.
    pub batch_url: Option<String>,
    /// Whether the operator makes labels.
    pub labels: bool,
    /// The search without its order and page: what is picked belongs to it.
    pub search: String,
    /// The menus and the chips.
    pub strip: FacetStrip,
    /// How many Items there are, and the page, in words.
    pub status: String,
    /// Why the Items did not come in the order asked for.
    pub notice: Option<String>,
    /// The headings.
    pub columns: Vec<ItemColumn>,
    /// The Items of the page.
    pub lines: Vec<FoundItemLine>,
    /// The address of the previous page.
    pub previous: Option<String>,
    /// The address of the next page.
    pub next: Option<String>,
}

/// A heading of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemColumn {
    /// Its message key.
    pub key: &'static str,
    /// The address that orders by it, when it can order.
    pub url: Option<String>,
    /// Its `aria-sort`, when the list is ordered by it.
    pub sorted: Option<&'static str>,
}

impl ItemColumn {
    /// Whether an account may leave it out: every column but the title, which says what the
    /// line is.
    #[must_use]
    pub fn optional(&self) -> bool {
        self.key != "items-found-title"
    }
}

/// One Item. It never says who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundItemLine {
    /// Its number.
    pub item: i64,
    /// Where its title opens in the catalog.
    pub url: String,
    /// The barcode, or empty.
    pub barcode: String,
    /// The accession number, or empty.
    pub accession: String,
    /// The title.
    pub title: String,
    /// The call number, or empty.
    pub call_number: String,
    /// The branch, the shelving place and the collection.
    pub place: String,
    /// Whether it can be lent now.
    pub available: bool,
    /// Its statuses, in words.
    pub status: String,
    /// The acquisition date as recorded, or empty.
    pub acquired: String,
    /// The price, or empty.
    pub price: String,
}

impl FoundItemLine {
    /// What names the Item to who does not see its line: the barcode, or the title.
    fn name(&self) -> &str {
        if self.barcode.is_empty() {
            &self.title
        } else {
            &self.barcode
        }
    }
}
