// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a line makes when it is ordered (docs/specs/acquisitions/orders.md, items 3
//! and 18): the fields its copies take, when a basket makes them, and why they are refused.

use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::distribution::DistributionRefusal;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::Money;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::codes::CodeTable;
use crate::item_copies::CopiesFormat;
use crate::item_deletion::DeleteRefusal;
use crate::items::ItemFields;
use crate::serial_items::{IssueItems, ItemsFor, ItemsProblem};

/// The status number of an Item made on ordering: not for loan, "on order" until it is
/// received (item 18; Koha: `notforloan` -1, "Ordered" in Koha's sample values).
pub const ON_ORDER: i64 = -1;

/// What each copy a line makes takes: one set of fields for every copy, the barcodes
/// counted on from the first as the Item grid's "+N rows" does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCopies {
    /// The copies' columns; the barcode is the first copy's.
    pub fields: ItemFields,
    /// How a copy without a barcode is numbered: the format in force.
    pub auto_barcode: AutoBarcode,
    /// The date the Items are acquired: the library's today.
    pub acquired_on: Date,
}

impl LineCopies {
    /// What `copies` copies of these fields refuse before the store checks their places.
    #[must_use]
    pub fn problems(&self, copies: u16, rule: &CopiesFormat) -> Vec<ItemsProblem> {
        self.block(copies).problems(rule)
    }

    /// The barcode typed, none when empty.
    #[must_use]
    pub fn barcode(&self) -> Option<&str> {
        self.fields
            .barcode
            .as_deref()
            .map(str::trim)
            .filter(|barcode| !barcode.is_empty())
    }

    /// The same rules as a serial issue's Item block, which a line's copies share.
    fn block(&self, copies: u16) -> IssueItems {
        IssueItems {
            issue: ItemsFor::Added,
            fields: self.fields.clone(),
            enumeration: None,
            copies,
            acquired_on: self.acquired_on,
        }
    }
}

/// Whether the writer makes a line's Items now, and with what.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderItems {
    /// The caller makes no Items and the basket's moment is not checked: the command
    /// line and commands written before Items were made on ordering.
    #[default]
    Unchecked,
    /// The basket's moment decides, the library's default where it names none (item 3):
    /// on ordering, outside a standing basket, `copies` makes one Item per copy.
    Checked {
        /// The library's default moment (`[acquisitions] create_items`).
        library: ItemsMade,
        /// What the copies take, when the line makes Items now.
        copies: Option<LineCopies>,
    },
    /// As [`Self::Checked`], with each copy's fields read from a MARC file by their
    /// codes (item 15): one Item per entry, in order.
    File {
        /// The library's default moment (`[acquisitions] create_items`).
        library: ItemsMade,
        /// The copies.
        copies: FileCopies,
    },
    /// As [`Self::Checked`], with each copy's own fields, as a vendor's message says them
    /// (docs/specs/acquisitions/edifact.md, items 63 and 74): one Item per entry, in order.
    Each {
        /// The library's default moment (`[acquisitions] create_items`).
        library: ItemsMade,
        /// The copies; none when the line makes no Items now.
        copies: Vec<LineCopies>,
    },
}

/// The copies a MARC file gives a line (item 15; Koha: `MarcItemFieldsToOrder`), each
/// with its own fields named by the codes records carry, as an import reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCopies {
    /// One entry per copy.
    pub copies: Vec<FileCopy>,
    /// How a copy without a barcode is numbered: the format in force.
    pub auto_barcode: AutoBarcode,
    /// The date the Items are acquired: the library's today.
    pub acquired_on: Date,
}

/// One copy a file gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCopy {
    /// The home branch's code.
    pub home_branch: String,
    /// The holding branch's code; none takes the home branch.
    pub holding_branch: Option<String>,
    /// The circulation policy's code (Koha: `itype`).
    pub policy: String,
    /// The shelving location's code, created in the home branch when it has none, as an
    /// import does.
    pub location: Option<String>,
    /// The collection's code, created likewise.
    pub collection: Option<String>,
    /// The call number.
    pub call_number: Option<String>,
    /// The barcode; none takes the format's next.
    pub barcode: Option<String>,
    /// The copy number.
    pub copy_number: Option<String>,
    /// The purchase price.
    pub price: Option<Money>,
}

/// Why a line's Items were refused (item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemsRefusal {
    /// The basket makes Items on ordering and the line brings no fields for them.
    Missing,
    /// The basket makes no Items now, yet the line brings fields for them.
    NotNow,
    /// The line would order fewer copies than the Items it already made.
    BelowItems {
        /// How many Items it has.
        items: u16,
    },
    /// A rule of the copies' fields, as for a serial issue's Items.
    Copies(ItemsProblem),
    /// A barcode another Item has.
    BarcodeTaken,
    /// A copy from a file names a branch or circulation policy code the library lacks.
    UnknownCode(CodeTable),
    /// The copies are not shared out among the branches as asked (item 18a).
    Shares(DistributionRefusal),
    /// The line already made Items in a branch beyond what it now sends there (item 18a).
    MadeElsewhere,
    /// An Item of the line cannot be deleted with it.
    Kept(DeleteRefusal),
}

impl ItemsRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Missing => "order-line-items-missing",
            Self::NotNow => "order-line-items-not-now",
            Self::BelowItems { .. } => "order-line-items-below",
            Self::Copies(problem) => problem.message_key(),
            Self::BarcodeTaken => "order-line-items-barcode-taken",
            Self::UnknownCode(CodeTable::Branch) => "order-line-items-unknown-branch",
            Self::UnknownCode(_) => "order-line-items-unknown-policy",
            Self::Shares(DistributionRefusal::TooMany { .. }) => "order-line-shares-too-many",
            Self::Shares(DistributionRefusal::Repeated(_)) => "order-line-shares-repeated",
            Self::MadeElsewhere => "order-line-shares-made-elsewhere",
            Self::Kept(_) => "order-line-items-kept",
        }
    }
}

/// Whether a line of a basket makes its Items when it is ordered: on ordering, by the
/// basket or else the library, and never in a standing basket (Koha:
/// `neworderempty.tt`, `AcqCreateItemOrdering and not basket.is_standing`).
#[must_use]
pub fn made_on_ordering(basket: Option<ItemsMade>, library: ItemsMade, standing: bool) -> bool {
    !standing && basket.unwrap_or(library) == ItemsMade::Ordering
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_basket_s_moment_wins_over_the_library_s_and_standing_makes_none() {
        use ItemsMade::{Cataloguing, Ordering, Receiving};
        assert!(made_on_ordering(None, Ordering, false));
        assert!(!made_on_ordering(None, Receiving, false));
        assert!(made_on_ordering(Some(Ordering), Cataloguing, false));
        assert!(!made_on_ordering(Some(Receiving), Ordering, false));
        assert!(!made_on_ordering(Some(Ordering), Ordering, true));
    }
}
