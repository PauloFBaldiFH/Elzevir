// SPDX-License-Identifier: GPL-3.0-or-later
//! Shipments: the Items that leave a branch for another together
//! (docs/specs/circulation/transfers.md, items 18 to 24).

use elzevir_domain::catalog::BranchId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::transfers::TransferId;

/// Most Items in one shipment.
pub const MAX_SHIPMENT_ITEMS: usize = 1_000;

/// How many finished shipments the page of a branch shows, the latest ones.
pub const FINISHED_SHOWN: usize = 50;

/// A shipment, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ShipmentId(pub i64);

/// What is done to a shipment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShipmentCommand {
    /// The open transfers given leave together (item 19).
    Form {
        /// The branch they leave from.
        from: BranchId,
        /// The branch they go to.
        to: BranchId,
        /// The transfers.
        transfers: Vec<TransferId>,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// The bag did not leave: its transfers wait for another shipment (item 20).
    Undo(ShipmentId),
    /// The destination read everything there was (item 22).
    Close {
        /// The shipment.
        shipment: ShipmentId,
        /// When, in the library's time zone.
        at: Zoned,
    },
}

/// What it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipmentDone {
    /// The shipment left.
    Formed(ShipmentId),
    /// It was undone.
    Undone,
    /// It was closed, with so many Items on its list and not read.
    Closed {
        /// How many are missing.
        missing: u32,
    },
}

/// Why it was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShipmentRefusal {
    /// No Item was chosen, or more than [`MAX_SHIPMENT_ITEMS`].
    #[error("a shipment takes from 1 to {MAX_SHIPMENT_ITEMS} items")]
    Size,
    /// A transfer is not open between these branches any more, or left in another shipment.
    #[error("the transfers changed meanwhile")]
    Changed,
    /// There is no such shipment, or it is closed.
    #[error("no open shipment has this number")]
    NotOpen,
    /// Some of its Items were already read at the destination.
    #[error("the shipment is already being received")]
    Received,
}

impl ShipmentRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Size => "shipment-error-size",
            Self::Changed => "shipment-error-changed",
            Self::NotOpen => "shipment-error-not-open",
            Self::Received => "shipment-error-received",
        }
    }
}

/// An Item that travels, as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TravellingItem {
    /// Its barcode.
    pub barcode: Option<String>,
    /// Its title.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// Why it travels, as stored; none when the transfer is gone.
    pub reason: Option<String>,
}

/// An open transfer that left with no shipment (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToShip {
    /// The transfer.
    pub transfer: TransferId,
    /// Where it goes.
    pub to: BranchId,
    /// The name of that branch.
    pub to_name: String,
    /// The Item.
    pub item: TravellingItem,
}

/// A shipment, in a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentSummary {
    /// The shipment.
    pub id: ShipmentId,
    /// The branch it left from.
    pub from: BranchId,
    /// Its name.
    pub from_name: String,
    /// The branch it goes to.
    pub to: BranchId,
    /// Its name.
    pub to_name: String,
    /// When it left.
    pub sent_at: Zoned,
    /// The login of who formed it, when the account still exists.
    pub sent_by: Option<String>,
    /// How many Items are on its list.
    pub items: u32,
    /// How many were read at the destination.
    pub arrived: u32,
    /// How many are still on their way.
    pub on_the_way: u32,
    /// Whether the destination closed it.
    pub closed: bool,
}

impl ShipmentSummary {
    /// Whether nothing is left to do: it was closed, or every Item has an answer.
    #[must_use]
    pub const fn finished(&self) -> bool {
        self.closed || self.on_the_way == 0
    }
}

/// The page of the shipments of a branch.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shipments {
    /// What is to leave from the branch, by destination.
    pub to_ship: Vec<ToShip>,
    /// Those from the branch, on their way.
    pub leaving: Vec<ShipmentSummary>,
    /// Those to the branch, on their way.
    pub coming: Vec<ShipmentSummary>,
    /// The latest finished ones, from or to the branch.
    pub finished: Vec<ShipmentSummary>,
}

/// Where an Item of a shipment stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipmentItemState {
    /// On its way.
    OnTheWay,
    /// Read at the destination.
    Arrived,
    /// Its transfer was cancelled, or the Item was read elsewhere and sent again.
    Left,
}

/// An Item on the list of a shipment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipmentLine {
    /// The Item.
    pub item: TravellingItem,
    /// Where it stands.
    pub state: ShipmentItemState,
}

/// A shipment with its list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shipment {
    /// The shipment.
    pub summary: ShipmentSummary,
    /// Its Items, in the order of their titles.
    pub lines: Vec<ShipmentLine>,
    /// The Items from the same branch read at the destination since it left, and on no list
    /// (item 23).
    pub unlisted: Vec<TravellingItem>,
}
