// SPDX-License-Identifier: GPL-3.0-or-later
//! What the staff API reads that no screen does: the Item of a barcode with its queue, and the
//! patrons of a page by branch, category and end of enrolment
//! (docs/specs/operations/staff-api.md, section 4).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::{Found, HoldId};
use elzevir_domain::patron::{Cpf, PatronCategoryId, PatronId};
use jiff::civil::Date;

use crate::holds::Suspension;
use crate::staff::StaffId;

/// The most lines of a list (item 17).
pub const MOST_PER_PAGE: usize = 100;

/// How another system names an Item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemNamed {
    /// By its number.
    Id(ItemId),
    /// By its barcode.
    Barcode(String),
}

/// How another system names a patron, compared whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatronNamed {
    /// By the card number, or one they had before.
    Card(String),
    /// By the number the institution knows them by.
    ExternalId(String),
    /// By the ID number.
    IdNumber(Cpf),
}

/// The holds that wait for the Items of a record, and whether the public sees it (item 23).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    /// Those that any Item of the record serves.
    pub any: u32,
    /// Those of one Item only.
    pub of_items: BTreeMap<ItemId, u32>,
    /// Whether the OPAC does not show the record.
    pub hidden: bool,
}

impl Waiting {
    /// How many wait for `item`: its own, and those that any Item serves.
    #[must_use]
    pub fn of(&self, item: ItemId) -> u32 {
        self.any
            .saturating_add(self.of_items.get(&item).copied().unwrap_or(0))
    }
}

/// Which patrons a page lists; every one, with nothing asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronsAsked {
    /// Of this home branch.
    pub branch: Option<BranchId>,
    /// Of this category.
    pub category: Option<PatronCategoryId>,
    /// Whose enrolment ends on this day or after.
    pub ends_from: Option<Date>,
    /// Whose enrolment ends on this day or before.
    pub ends_until: Option<Date>,
}

/// A patron of the list, with what is needed to find who is who and no more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronLine {
    /// The patron.
    pub id: PatronId,
    /// The card number.
    pub cardnumber: String,
    /// The number the institution knows them by.
    pub external_id: Option<String>,
    /// The home branch.
    pub branch: BranchId,
    /// Its name.
    pub branch_name: String,
    /// The category.
    pub category: PatronCategoryId,
    /// Its name.
    pub category_name: String,
    /// The last day of the enrolment.
    pub expires: Date,
}

/// A page of patrons.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronsFound {
    /// The patrons, by their number.
    pub lines: Vec<PatronLine>,
    /// How many there are in every page.
    pub total: u64,
}

/// Where a hold stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldState {
    /// In the queue.
    Pending,
    /// Set aside, waiting for the patron or on its way to the pickup branch.
    SetAside(Found),
}

/// Which holds a page lists: those of a patron, of a record or of a pickup branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldsAsked {
    /// This one alone.
    pub hold: Option<HoldId>,
    /// Of this patron.
    pub patron: Option<PatronId>,
    /// On this record.
    pub instance: Option<InstanceId>,
    /// To pick up at this branch.
    pub pickup: Option<BranchId>,
    /// Standing so.
    pub state: Option<HoldState>,
}

/// A hold of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldLine {
    /// The hold.
    pub id: HoldId,
    /// Whose it is.
    pub patron: PatronId,
    /// The record held.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The Item it asks for, or that is set aside for it.
    pub item: Option<ItemId>,
    /// Whether it asks for that Item, and not for any of the record.
    pub item_only: bool,
    /// The pickup branch.
    pub pickup: BranchId,
    /// Its name.
    pub pickup_name: String,
    /// The day it was placed.
    pub placed_on: Date,
    /// The day it enters the queue, when that was asked for.
    pub starts_on: Option<Date>,
    /// Where it stands.
    pub state: HoldState,
    /// Its place in the queue; 0 when set aside.
    pub position: u32,
    /// The last day to pick it up, while it is set aside.
    pub expires_on: Option<Date>,
    /// Whether it is suspended, and until when.
    pub suspended: Option<Suspension>,
}

/// A page of holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldsFound {
    /// The holds, by record and place in the queue.
    pub lines: Vec<HoldLine>,
    /// How many there are in every page.
    pub total: u64,
}

/// Why a read failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the staff API cannot read: {0}")]
pub struct StaffApiReadError(pub String);

/// What the staff API reads.
pub trait StaffApiReads: Send + Sync {
    /// The record and the number of an Item; `None` when there is none, or its record is in
    /// the recycle bin.
    ///
    /// # Errors
    /// When storage fails.
    fn item(&self, named: &ItemNamed) -> Result<Option<(InstanceId, ItemId)>, StaffApiReadError>;

    /// What waits for the Items of `instance`; `None` when there is no such record, or it is
    /// in the recycle bin.
    ///
    /// # Errors
    /// When storage fails.
    fn waiting(&self, instance: InstanceId) -> Result<Option<Waiting>, StaffApiReadError>;

    /// The patron named so, when `actor` sees them; nothing says that one exists elsewhere.
    ///
    /// # Errors
    /// When storage fails.
    fn patron_named(
        &self,
        actor: StaffId,
        named: &PatronNamed,
    ) -> Result<Option<PatronId>, StaffApiReadError>;

    /// Up to `limit` of the patrons asked for that `actor` sees, after the first `offset`.
    ///
    /// # Errors
    /// When storage fails.
    fn patrons(
        &self,
        actor: StaffId,
        asked: &PatronsAsked,
        page: (usize, usize),
    ) -> Result<PatronsFound, StaffApiReadError>;

    /// Up to `limit` of the holds asked for whose patrons `actor` sees, after the first
    /// `offset`.
    ///
    /// # Errors
    /// When storage fails.
    fn holds(
        &self,
        actor: StaffId,
        asked: &HoldsAsked,
        page: (usize, usize),
    ) -> Result<HoldsFound, StaffApiReadError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_on_the_record_waits_for_each_of_its_items() {
        let waiting = Waiting {
            any: 2,
            of_items: [(ItemId(7), 1)].into(),
            hidden: false,
        };
        assert_eq!(waiting.of(ItemId(7)), 3);
        assert_eq!(waiting.of(ItemId(8)), 2);
    }
}
