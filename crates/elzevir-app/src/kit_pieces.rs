// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting the pieces of a kit at the desk (docs/specs/circulation/kits.md).

use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::pieces::{
    CountRefusal, CountedPiece, MissingPiece, Piece, pieces_of, still_missing,
};
use elzevir_domain::statement::Statement;
use jiff::Zoned;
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
    /// When, in the library's time zone.
    pub at: Zoned,
}

impl CountPieces {
    /// How many pieces are missing, all together.
    #[must_use]
    pub fn missing(&self) -> u64 {
        self.counted
            .iter()
            .map(|one| u64::from(one.piece.count.saturating_sub(one.here)))
            .sum()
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
}

impl ItemPieces {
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
