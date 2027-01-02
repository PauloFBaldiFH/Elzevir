// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of an Instance as a grid (docs/specs/catalog/items.md, items 12 and 17
//! to 28). The server writes the rows; `<elz-item-grid>` in the catalog script edits them.

use askama::Template;

use crate::I18n;

/// The grid of one Instance.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing the page shows or hides"
)]
#[derive(Template)]
#[template(path = "staff_item_grid.html")]
pub struct ItemGrid<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The placeholder of a new row's empty barcode when the save gives automatic
    /// barcodes; `None` when the format is off.
    pub automatic: Option<String>,
    /// Where the batch is sent.
    pub endpoint: String,
    /// The record's version when the grid was read.
    pub version: i64,
    /// Whether the session may delete Items, which shows "Delete Item"
    /// (docs/specs/catalog/item-batches.md, item 30).
    pub can_delete: bool,
    /// Whether the confirmation of new Items offers them to a label batch
    /// (docs/specs/catalog/labels.md, item 56).
    pub can_label: bool,
    /// The columns, in order.
    pub columns: Vec<GridColumn>,
    /// What the button that shows every column says, when the record template leaves some
    /// out (docs/specs/catalog/record-templates.md, item 28).
    pub show_all: Option<String>,
    /// The stored Items, in creation order.
    pub rows: Vec<GridRow>,
    /// What the courses change about them, one line each
    /// (docs/specs/circulation/course-reserves.md, item 23).
    pub courses: Vec<String>,
    /// Where the staff took them for some days, one line each
    /// (docs/specs/catalog/temporary-places.md, item 12).
    pub taken: Vec<String>,
    /// The page that takes them somewhere, once there are any.
    pub take: Option<String>,
    /// The codes the cells with a list choose from.
    pub lists: Vec<GridList>,
    /// The call number a new Item starts with, from the library's author table
    /// (docs/specs/catalog/call-number.md).
    pub suggestion: Option<SuggestedCallNumber>,
    /// Whether some type of the list is one Koha lent no Item of
    /// (docs/specs/catalog/items.md, item 48).
    pub not_lent: bool,
    /// Named call number layouts in display order.
    pub profiles: Vec<String>,
    /// At least one automatic assignment.
    pub has_scopes: bool,
    /// Recorded access points for an explicit filing choice.
    pub headings: Vec<String>,
    /// The people the Work is about, for a biography.
    pub people: Vec<String>,
}

impl ItemGrid<'_> {
    /// Whether the record template leaves the column `name` out of sight.
    fn out(&self, name: &str) -> bool {
        self.columns
            .iter()
            .any(|column| column.name == name && column.out)
    }
}

/// A call number suggested from the classification and the author table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedCallNumber {
    /// The whole call number.
    pub call_number: String,
    /// The table entry the author notation comes from, to check in the book.
    pub entry: String,
}

/// One editable column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridColumn {
    /// The column's name in the batch's JSON.
    pub name: &'static str,
    /// Message key of its header.
    pub label_key: &'static str,
    /// The list its cell suggests from, if any.
    pub list: Option<&'static str>,
    /// Whether a new row copies it from the row above (item 19).
    pub inherited: bool,
    /// Whether the record template leaves it out of sight.
    pub out: bool,
    /// The library's name for it, in place of its header.
    pub named: Option<String>,
    /// The library's help.
    pub help: Option<String>,
    /// Message key of what the template asks of it.
    pub demand: Option<&'static str>,
}

impl GridColumn {
    /// Its header.
    #[must_use]
    pub fn label(&self, t: &I18n) -> String {
        self.named.clone().unwrap_or_else(|| t.get(self.label_key))
    }
}

/// One stored Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridRow {
    /// The Item's id.
    pub id: i64,
    /// CSS class of its circulation signal.
    pub signal_class: &'static str,
    /// Message key of its circulation signal.
    pub signal_key: &'static str,
    /// Symbol of its signal's icon in `/static/elzevir-icons.svg`.
    pub signal_icon: &'static str,
    /// The cells, in column order.
    pub cells: Vec<GridCell>,
}

/// One cell of a stored Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCell {
    /// The value the batch carries: a code in a coded column.
    pub value: String,
    /// In a coded column, the name shown in place of the code.
    pub name: Option<String>,
}

/// The codes of one list, with their names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridList {
    /// Its name, as columns refer to it.
    pub name: &'static str,
    /// Its rows, in name order.
    pub options: Vec<GridOption>,
}

/// One row a list cell can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridOption {
    /// What the batch carries: an id.
    pub key: String,
    /// What the cell shows.
    pub name: String,
    /// The branch the row belongs to, for shelving places and collections.
    pub branch: Option<String>,
    /// Whether the new Items of `branch` start here when they name no place.
    pub first: bool,
    /// Whether Koha lent no Item of this type (docs/specs/catalog/items.md, item 48).
    pub not_lent: bool,
}
