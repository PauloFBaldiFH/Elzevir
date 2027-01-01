// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting the pieces of a kit at the desk (docs/specs/circulation/kits.md).

use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::pieces::{
    CountRefusal, CountedPiece, MissingPiece, Piece, pieces_of, still_missing,
};
use elzevir_domain::statement::Statement;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Kits on a page of the list of what is missing (item 11).
pub const KITS_PER_PAGE: usize = 50;

/// `circ.count_pieces`: what of a kit is here (item 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountPieces {
    /// The kit.
    pub item: ItemId,
    /// Every piece of the list, as it was read, with how many are here.
    pub counted: Vec<CountedPiece>,
    /// Every Item kept in the kit, as it was read, and whether it is here (item 18).
    #[serde(default)]
    pub items: Vec<(ItemId, bool)>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What goes into a kit and what leaves it (items 14 to 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KitCommand {
    /// Puts the Item with a barcode in the kit.
    Put {
        /// The kit.
        kit: ItemId,
        /// The Item's barcode.
        barcode: String,
        /// When.
        at: Zoned,
    },
    /// Takes the Item out of the kit it is in.
    TakeOut {
        /// The kit.
        kit: ItemId,
        /// The Item.
        item: ItemId,
    },
}

impl KitCommand {
    /// The kit it changes.
    #[must_use]
    pub const fn kit(&self) -> ItemId {
        match self {
            Self::Put { kit, .. } | Self::TakeOut { kit, .. } => *kit,
        }
    }

    /// The kind of the write in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Put { .. } => "kits.put",
            Self::TakeOut { .. } => "kits.take_out",
        }
    }
}

/// Why an Item did not go into a kit, or did not leave it (items 15 and 16).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum KitRefusal {
    /// The kit is no longer in the catalog.
    #[error("no such kit")]
    UnknownKit,
    /// No Item has the barcode.
    #[error("no such item")]
    UnknownItem,
    /// The Item is the kit.
    #[error("a kit is not put in itself")]
    Itself,
    /// The Item has others in it.
    #[error("a kit is not put in another")]
    IsKit,
    /// The Item that would be the kit is in another.
    #[error("the item is in a kit, and has none in it")]
    KitInKit,
    /// It is in this kit, or in another, with this barcode.
    #[error("the item is in the kit {0} already")]
    AlreadyInKit(String),
    /// The kit is on loan.
    #[error("the kit is on loan")]
    KitOnLoan,
    /// The Item is on loan.
    #[error("the item is on loan")]
    ItemOnLoan,
    /// A hold is for this Item.
    #[error("the item has a hold")]
    ItemOnHold,
    /// The kit has as many as it may.
    #[error("the kit is full")]
    Full,
    /// The Item is not in the kit any more.
    #[error("the item is not in the kit")]
    NotInKit,
}

impl KitRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownKit => "item-status-error-unknown",
            Self::UnknownItem => "kit-error-unknown-item",
            Self::Itself => "kit-error-itself",
            Self::IsKit => "kit-error-is-kit",
            Self::KitInKit => "kit-error-kit-in-kit",
            Self::AlreadyInKit(_) => "kit-error-already-in-kit",
            Self::KitOnLoan => "kit-error-kit-on-loan",
            Self::ItemOnLoan => "kit-error-item-on-loan",
            Self::ItemOnHold => "kit-error-item-on-hold",
            Self::Full => "kit-error-full",
            Self::NotInKit => "kit-error-not-in-kit",
        }
    }
}

/// An Item kept in a kit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitItem {
    /// The Item.
    pub item: ItemId,
    /// Its barcode; one that lost it since then stays in the kit.
    pub barcode: Option<String>,
    /// The title of its record.
    pub title: String,
    /// Since when it is missing.
    pub missing_since: Option<Date>,
}

impl KitItem {
    /// How the desk is told of it.
    #[must_use]
    pub fn told(&self) -> String {
        match &self.barcode {
            Some(barcode) => format!("{} ({barcode})", self.title),
            None => self.title.clone(),
        }
    }
}

/// The kit an Item is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InKit {
    /// The kit.
    pub kit: ItemId,
    /// Its barcode, or its title when it has none.
    pub name: String,
}

impl CountPieces {
    /// How many pieces are missing, all together.
    #[must_use]
    pub fn missing(&self) -> u64 {
        self.counted
            .iter()
            .map(|one| u64::from(one.piece.count.saturating_sub(one.here)))
            .sum::<u64>()
            + self
                .items
                .iter()
                .map(|(_, here)| u64::from(!here))
                .sum::<u64>()
    }
}

/// Why a count was not recorded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum CountPiecesRefusal {
    /// The Item is no longer in the catalog.
    #[error("no such item")]
    UnknownItem,
    /// The Item has no list of pieces.
    #[error("the item has no pieces to count")]
    NoPieces,
    /// The list changed, or more was counted than there is.
    #[error(transparent)]
    Count(#[from] CountRefusal),
}

impl CountPiecesRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::UnknownItem => "item-status-error-unknown",
            Self::NoPieces => "pieces-error-none",
            Self::Count(CountRefusal::Stale) => "pieces-error-stale",
            Self::Count(CountRefusal::MoreThanThereAre { .. }) => "pieces-error-more",
        }
    }
}

/// The pieces of an Item, as its page shows them (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPieces {
    /// The version of the Item, for who writes its list.
    pub row_version: i64,
    /// What the catalog says of the Item, the pieces among it.
    pub statements: Vec<Statement>,
    /// What the last count missed.
    pub recorded: Vec<MissingPiece>,
    /// The Items kept in it, by title (item 14).
    pub items: Vec<KitItem>,
    /// The kit it is in itself.
    pub within: Option<InKit>,
}

impl ItemPieces {
    /// Whether it is a kit: it has pieces to count, or Items in it.
    #[must_use]
    pub fn is_kit(&self) -> bool {
        !self.items.is_empty() || !self.pieces().is_empty()
    }

    /// The pieces, in order.
    #[must_use]
    pub fn pieces(&self) -> Vec<Piece> {
        pieces_of(&self.statements)
    }

    /// What is missing of them.
    #[must_use]
    pub fn missing(&self) -> Vec<MissingPiece> {
        still_missing(&self.pieces(), &self.recorded)
    }
}

/// A kit with a piece missing (item 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteKit {
    /// Its barcode, when it has one.
    pub barcode: Option<String>,
    /// The title of its record.
    pub title: String,
    /// The branch where it is.
    pub branch: String,
    /// What is missing.
    pub missing: Vec<MissingPiece>,
    /// The Items that are missing from it.
    pub items: Vec<KitItem>,
}

/// A page of the kits with a piece missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncompleteKits {
    /// How many there are on every page.
    pub total: u64,
    /// Those of the page, by title.
    pub kits: Vec<IncompleteKit>,
}

/// The branch and the page of the list of what is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitsAsked {
    /// Where the kits are; `None` for every branch.
    pub branch: Option<BranchId>,
    /// The page, from 1.
    pub page: usize,
}
