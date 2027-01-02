// SPDX-License-Identifier: GPL-3.0-or-later
//! Live inventory at the shelf (docs/specs/catalog/inventory.md, section 6): a session
//! kept in the database, one command for each book read, and the answer to it.

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::inventory::InventoryProblem;
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_domain::shelf_reading::ShelfRange;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::inventory::{InventoryArea, InventoryFilters};
use crate::item_status::StatusKind;
use crate::loans::checked_barcode;
use crate::staff::StaffId;

/// Most characters of a reading's key (item 19).
pub const MAX_KEY: usize = 64;

/// How many of the latest readings the screen shows (item 22).
pub const SHOWN: usize = 50;

/// An inventory session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShelfSessionId(pub i64);

/// What a session counts: a part of the collection, the order of its shelves and which of
/// its Items are expected there (item 15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfPlan {
    /// The part of the collection.
    pub area: InventoryArea,
    /// The rule its shelves are ordered by.
    pub scheme: ShelfScheme,
    /// Which of its Items are expected.
    pub filters: InventoryFilters,
}

impl ShelfPlan {
    /// The stretch of call numbers of the area.
    #[must_use]
    pub fn range(&self) -> ShelfRange {
        self.area.range(self.scheme)
    }
}

/// A command of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShelfInventoryCommand {
    /// Opens a session (item 15).
    Open(Box<ShelfPlan>),
    /// Reads one book (items 17 to 20).
    Read(ShelfScan),
    /// Ends a session (item 24).
    Close(ShelfSessionId),
}

/// One book read at the shelf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfScan {
    /// The session.
    pub session: ShelfSessionId,
    /// A name the screen gives the reading, so that sending it again stores it once.
    pub key: String,
    /// The barcode.
    pub barcode: String,
    /// When it arrived: the day the book is seen, and the moment a lost one is found.
    pub at: Zoned,
    /// The branch of who reads, whose rules give back what a found Item was charged where the network chose
    /// so (docs/specs/circulation/branch-rules.md, item 9). `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<BranchId>,
}

impl ShelfInventoryCommand {
    /// The command's name in the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open(_) => "inventory.open_session",
            Self::Read(_) => "inventory.read",
            Self::Close(_) => "inventory.close_session",
        }
    }

    /// Applies the rules that need no database.
    ///
    /// # Errors
    ///
    /// The refusal of a range that ends before it starts, or of a reading that is no
    /// barcode or has no key.
    pub fn check(&self) -> Result<(), ShelfInventoryRefusal> {
        match self {
            Self::Open(plan) if plan.range().is_backwards() => {
                Err(ShelfInventoryRefusal::RangeBackwards)
            }
            Self::Read(scan)
                if checked_barcode(&scan.barcode).is_none()
                    || scan.barcode.chars().any(char::is_control) =>
            {
                Err(ShelfInventoryRefusal::NotABarcode)
            }
            Self::Read(scan) if scan.key.is_empty() || scan.key.len() > MAX_KEY => {
                Err(ShelfInventoryRefusal::NotABarcode)
            }
            _ => Ok(()),
        }
    }
}

/// Why a command was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShelfInventoryRefusal {
    /// There is no such session.
    #[error("there is no inventory session {}", .0.0)]
    UnknownSession(ShelfSessionId),
    /// The session has ended; its readings stay as they are.
    #[error("the inventory session ended at {at}")]
    Closed {
        /// When, in UTC.
        at: String,
    },
    /// The last call number stands before the first one.
    #[error("the range of call numbers ends before it starts")]
    RangeBackwards,
    /// The reading is longer than a barcode can be, or has characters none has.
    #[error("the reading is not a barcode")]
    NotABarcode,
}

/// A book beside the place where the one just read belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfNeighbor {
    /// Its call number.
    pub call_number: String,
    /// The title of its Instance.
    pub title: String,
}

/// Where a book that is out of order belongs (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShelfNeighbors {
    /// The book the same person read right before it, which it should come before. Either of
    /// the two may be the one out of its place.
    pub last: Option<ShelfNeighbor>,
    /// The book right before; `None` when it would be the first of the area.
    pub before: Option<ShelfNeighbor>,
    /// The book right after; `None` when it would be the last one.
    pub after: Option<ShelfNeighbor>,
}

/// Where the Item belongs, by its record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShelfHome {
    /// The branch, on the side of the session.
    pub branch: String,
    /// The shelving place.
    pub sublocation: Option<String>,
    /// The collection.
    pub collection: Option<String>,
}

/// The Item a reading found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfItemRead {
    /// The Item.
    pub item: ItemId,
    /// Its Instance.
    pub instance: InstanceId,
    /// The title of its Instance.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// Where it belongs.
    pub home: ShelfHome,
}

/// An earlier reading of the same book in the session (item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadBefore {
    /// When, in UTC.
    pub at: String,
    /// Who read it; `None` when the account is gone.
    pub by: Option<String>,
}

/// The answer to one reading (item 18). It never says who has a book on loan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfReading {
    /// Its number in the session, from 1.
    pub number: u32,
    /// The barcode.
    pub barcode: String,
    /// When it arrived, in UTC.
    pub at: String,
    /// The Item, when one has the barcode.
    pub found: Option<ShelfItemRead>,
    /// What is wrong; empty when the book is where it should be.
    pub problems: Vec<InventoryProblem>,
    /// Where it belongs, when it was just read out of order.
    pub neighbors: Option<ShelfNeighbors>,
    /// The book was read before in this session, and the first reading counts.
    pub before: Option<ReadBefore>,
}

/// A page of a list of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfList<T> {
    /// The session.
    pub session: ShelfSession,
    /// How many lines the whole list has.
    pub total: usize,
    /// The lines of the page.
    pub lines: Vec<T>,
}

/// A book a session expects and nobody read in it (item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfMissing {
    /// The Item.
    pub item: ItemId,
    /// Its barcode; one without it could not be read.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// The day it was last seen, `YYYY-MM-DD`.
    pub last_seen: Option<String>,
    /// Whether it is on loan.
    pub on_loan: bool,
    /// Whether it is set aside for a hold.
    pub waiting: bool,
    /// The statuses it has, each with its number.
    pub statuses: Vec<(StatusKind, i64)>,
}

/// A reading that needs attention, with who made it (item 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfAttention {
    /// The reading.
    pub reading: ShelfReading,
    /// The login of who read it.
    pub by: Option<String>,
}

/// What a command answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShelfInventoryOutput {
    /// The session just opened.
    Opened(ShelfSessionId),
    /// The answer to a reading, and the counts of the session with it.
    Read(Box<ShelfReading>, ShelfCounts),
    /// The session that ended.
    Closed(ShelfSessionId),
}

/// The counts of a session (item 22).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShelfCounts {
    /// Books read, each once.
    pub read: u32,
    /// Readings with something wrong.
    pub attention: u32,
}

/// A session as the list shows it (item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfSession {
    /// The session.
    pub id: ShelfSessionId,
    /// What it counts.
    pub plan: ShelfPlan,
    /// The names of the branch, the shelving place and the collection it counts.
    pub places: Vec<String>,
    /// When it was opened, in UTC.
    pub opened_at: String,
    /// Who opened it; `None` when the account is gone.
    pub opened_by: Option<String>,
    /// When it ended, in UTC.
    pub closed_at: Option<String>,
    /// Its counts.
    pub counts: ShelfCounts,
}

/// A session with its latest readings, the last one first (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfSessionPage {
    /// The session.
    pub session: ShelfSession,
    /// The last [`SHOWN`] readings.
    pub latest: Vec<ShelfReading>,
}

/// Why the sessions could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShelfInventoryError {
    /// The command was refused.
    #[error(transparent)]
    Refused(#[from] ShelfInventoryRefusal),
    /// The writer queue is full; try again shortly.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed or the writer stopped.
    #[error("inventory sessions unavailable: {0}")]
    Unavailable(String),
}

/// Port: inventory sessions. Blocks: call it from a blocking context.
pub trait ShelfInventories: Send + Sync {
    /// The open sessions, then the last ones that ended, each group newest first.
    ///
    /// # Errors
    ///
    /// [`ShelfInventoryError::Unavailable`] when the database cannot be read.
    fn shelf_sessions(&self) -> Result<Vec<ShelfSession>, ShelfInventoryError>;

    /// A session with its latest readings.
    ///
    /// # Errors
    ///
    /// [`ShelfInventoryError::Unavailable`] when the database cannot be read.
    fn shelf_session(
        &self,
        id: ShelfSessionId,
    ) -> Result<Option<ShelfSessionPage>, ShelfInventoryError>;

    /// The books the session expects `on` a day and nobody read in it, in shelf order: `limit`
    /// of them from `offset`, and how many there are (item 27). One that stands in another
    /// place on that day is expected there.
    ///
    /// # Errors
    ///
    /// [`ShelfInventoryError::Unavailable`] when the database cannot be read.
    fn shelf_missing(
        &self,
        on: (ShelfSessionId, Date),
        offset: usize,
        limit: usize,
    ) -> Result<Option<ShelfList<ShelfMissing>>, ShelfInventoryError>;

    /// The readings of the session `id` that need attention, in reading order: `limit` of
    /// them from `offset`, and how many there are (item 28).
    ///
    /// # Errors
    ///
    /// [`ShelfInventoryError::Unavailable`] when the database cannot be read.
    fn shelf_attention(
        &self,
        id: ShelfSessionId,
        offset: usize,
        limit: usize,
    ) -> Result<Option<ShelfList<ShelfAttention>>, ShelfInventoryError>;

    /// Applies `command` as `actor`.
    ///
    /// # Errors
    ///
    /// [`ShelfInventoryError`] when it is refused or cannot be stored.
    fn change_shelf_inventory(
        &self,
        actor: StaffId,
        command: ShelfInventoryCommand,
    ) -> Result<ShelfInventoryOutput, ShelfInventoryError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(key: &str, barcode: &str) -> ShelfInventoryCommand {
        ShelfInventoryCommand::Read(ShelfScan {
            desk: None,
            session: ShelfSessionId(1),
            key: key.to_owned(),
            barcode: barcode.to_owned(),
            at: "2026-12-22T10:00[America/Bahia]".parse().unwrap(),
        })
    }

    fn plan(from: &str, to: &str) -> ShelfInventoryCommand {
        ShelfInventoryCommand::Open(Box::new(ShelfPlan {
            area: InventoryArea {
                call_number_from: Some(from.to_owned()),
                call_number_to: Some(to.to_owned()),
                ..InventoryArea::default()
            },
            scheme: ShelfScheme::Dewey,
            filters: InventoryFilters::default(),
        }))
    }

    #[test]
    fn a_reading_needs_a_barcode_and_a_key() {
        assert_eq!(scan("a", "0001").check(), Ok(()));
        let no_barcode = Err(ShelfInventoryRefusal::NotABarcode);
        assert_eq!(scan("a", "").check(), no_barcode);
        assert_eq!(scan("a", "0001\u{7}").check(), no_barcode);
        assert_eq!(scan("a", &"9".repeat(65)).check(), no_barcode);
        assert_eq!(scan("", "0001").check(), no_barcode);
        assert_eq!(scan(&"k".repeat(MAX_KEY + 1), "0001").check(), no_barcode);
    }

    #[test]
    fn a_range_that_ends_before_it_starts_is_refused() {
        assert_eq!(plan("860", "869").check(), Ok(()));
        assert_eq!(
            plan("869", "860").check(),
            Err(ShelfInventoryRefusal::RangeBackwards)
        );
    }
}
