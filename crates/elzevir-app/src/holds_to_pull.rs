// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull, as the desk shows it (docs/specs/circulation/holds-to-pull.md).

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;

pub use elzevir_domain::holds_to_pull::PullFilter;

/// An Item of a row, with what the person at the shelf reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullListItem {
    /// Its barcode; empty when it has none.
    pub barcode: String,
    /// The name of the branch where it is.
    pub branch: String,
    /// The label of its shelving location.
    pub location: Option<String>,
    /// The label of its collection.
    pub collection: Option<String>,
    /// Its call number.
    pub call_number: Option<String>,
    /// Its copy number.
    pub copy_number: Option<String>,
}

/// The first hold of a row: the counted hold with the lowest queue position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullListHold {
    /// Its patron.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The day it was placed.
    pub placed_on: Date,
    /// The pickup branch's name.
    pub pickup: String,
    /// The barcode of the one Item it asks for; `None` when any Item fills it.
    pub only_item: Option<String>,
}

/// One row of the list: an Instance with Items to pull.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullListRow {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The heading of its Work's first contributor, the primary one first.
    pub author: Option<String>,
    /// Its edition statement.
    pub edition: Option<String>,
    /// Its date of publication.
    pub date: Option<String>,
    /// How many Items to pull.
    pub to_pull: u32,
    /// Distinct patrons with holds in the queue.
    pub patrons: u32,
    /// The first hold.
    pub first_hold: PullListHold,
    /// The Items that can fill the holds, in shelf order.
    pub items: Vec<PullListItem>,
}
