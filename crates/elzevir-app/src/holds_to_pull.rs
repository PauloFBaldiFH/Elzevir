// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of holds to pull, as the desk shows it (docs/specs/circulation/holds-to-pull.md).

use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

pub use elzevir_domain::hold_designation::Reason;
pub use elzevir_domain::holds_to_pull::{PullBy, PullFilter, PullLoss};

/// An Item of a row, with what the person at the shelf reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullListItem {
    /// Which.
    pub item: ItemId,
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
    /// Which.
    pub hold: HoldId,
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
    /// The volume the hold asks for (volume-holds.md, item 10).
    pub volume: Option<String>,
    /// Its note, when it has one (holds.md, item 7a).
    pub note: Option<String>,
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
    /// The name of the branch designated for the first hold, and what chose it; `None` when
    /// every branch pulls, or none was chosen yet (item 19).
    pub pulled_by: Option<(String, Reason)>,
    /// The Items that can fill the holds, in shelf order.
    pub items: Vec<PullListItem>,
}

/// Says that an Item of the list is not on the shelf (item 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotOnShelf {
    /// The Item.
    pub item: ItemId,
    /// The first hold of its row, as the page showed it.
    pub hold: HoldId,
    /// What the patron reads as the reason, when their hold ends and the library tells them.
    pub reason: String,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What saying it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotOnShelfDone {
    /// The hold that ended, and whose it was: only one that asked for this Item alone.
    pub ended: Option<(HoldId, PatronId)>,
    /// Whether the patron is told.
    pub told: bool,
    /// Whether the Item was marked as not found, and its holds go on to another copy: where
    /// one branch pulls for each hold (item 24).
    pub passed_on: bool,
}

/// An Item a branch looked for and did not find (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemNotFound {
    /// The Item.
    pub item: ItemId,
    /// Its barcode; empty when it has none.
    pub barcode: String,
    /// The title it is of.
    pub title: String,
    /// Its call number.
    pub call_number: Option<String>,
    /// The branch it should be at.
    pub branch: String,
    /// The location there.
    pub location: Option<String>,
    /// When it was not found, in UTC.
    pub noted_at: String,
    /// The login of who looked for it, when the account still exists.
    pub noted_by: Option<String>,
}

/// Why no branch can send the copy of a hold (item 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StuckReason {
    /// So many copies that were not found, and no other.
    NotFound(u32),
    /// No copy is left: each is lost, withdrawn or not for loan, or there is none.
    NoneLeft,
    /// There is a copy on a shelf, and the rules or a transfer limit keep it from the hold.
    Refused,
}

/// A hold no branch can send (item 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StuckHold {
    /// The hold.
    pub hold: HoldId,
    /// The Instance.
    pub instance: InstanceId,
    /// Its title.
    pub title: String,
    /// The branch where the patron picks it up.
    pub pickup: String,
    /// The day since which it counts.
    pub since: Date,
    /// Why.
    pub reason: StuckReason,
}

/// The Items not found and the holds nobody can send, of a branch or of all.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotFoundList {
    /// The Items, in the order of the shelves.
    pub items: Vec<ItemNotFound>,
    /// The holds, the oldest first.
    pub holds: Vec<StuckHold>,
}

/// Why it was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotOnShelfRefusal {
    /// The library's choice does not allow it.
    #[error("the library does not mark an Item lost from the list of holds to pull")]
    NotAllowed,
    /// The Item or the hold is not as the page showed it.
    #[error("the Item left the list, or its hold did, meanwhile")]
    Stale,
}

/// Why the order of the branches was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PullOrderRefusal {
    /// A branch comes twice, or is not registered.
    #[error("the order names a branch twice or one that is not registered")]
    UnknownBranch,
}

impl PullOrderRefusal {
    /// The Fluent key of the refusal.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownBranch => "pull-order-error-branch",
        }
    }
}

impl NotOnShelfRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NotAllowed => "pull-lost-error-choice",
            Self::Stale => "pull-lost-error-stale",
        }
    }
}

/// The order in which the branches are asked for the copy of a hold, the first one first; a
/// branch left out is asked after them (item 21).
///
/// Koha: `StaticHoldsQueueWeight`, where a branch left out is never asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullOrderChange {
    /// The branches.
    pub order: Vec<BranchId>,
}

/// Titles a page of the list shows.
pub const ROWS_PER_PAGE: usize = 50;

/// What the list is sorted by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PullOrder {
    /// The order of the shelves of each row's first Item, then the title.
    #[default]
    Shelf,
    /// By title, then the order of the shelves.
    Title,
}

/// How much of the list is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullPart {
    /// Every row, for the paper and for the comparison with Koha.
    Whole,
    /// Page `n`, from 1, of [`ROWS_PER_PAGE`] rows; the last page when it is past the end.
    Page(usize),
}

/// The rows read and the size of the whole list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullPage {
    /// How many titles the whole list has.
    pub titles: usize,
    /// How many Items the whole list asks to pull.
    pub to_pull: u64,
    /// The page of the rows, from 1; 1 for the whole list.
    pub page: usize,
    /// The rows of [`PullPart`], in [`PullOrder`].
    pub rows: Vec<PullListRow>,
    /// The titles this list leaves out because their holds are older than its first day.
    pub older: Option<OlderHolds>,
}

/// Holds with an Item on the shelf that the first day of the list leaves out
/// (docs/specs/circulation/holds-to-pull.md, item 8c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OlderHolds {
    /// The day of the oldest hold in the queue, from which the list has them all.
    pub since: Date,
    /// How many titles more the list would have.
    pub titles: usize,
}

/// One row of Koha's list of holds to pull, as `tools/holds-recorder/pull.py` records it
/// from `circ/pendingreserves.pl`, or one of the Elzevir's put in Koha's keys.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KohaPullRow {
    /// The record.
    pub biblionumber: u64,
    /// How many Items to pull.
    pub pull: u32,
    /// How many Items can fill the holds.
    pub available: u32,
    /// Distinct patrons with holds in the queue.
    pub patrons: u32,
    /// The patron of the first hold.
    pub borrowernumber: u64,
    /// The day the first hold was placed, `YYYY-MM-DD`.
    pub placed_on: String,
    /// The name of the first hold's pickup branch.
    pub pickup: String,
}

/// Koha's recorded list: its days and rows.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct KohaPullList {
    /// The first day, `YYYY-MM-DD`.
    pub first: String,
    /// The last day, `YYYY-MM-DD`.
    pub last: String,
    /// The rows, one per record.
    pub rows: Vec<KohaPullRow>,
}

/// How one record's row compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullCheck {
    /// Both lists have the same row.
    Same(KohaPullRow),
    /// Both have a row for the record, with other numbers or first hold.
    Differs {
        /// Koha's row.
        koha: KohaPullRow,
        /// The Elzevir's row.
        elzevir: KohaPullRow,
    },
    /// Only Koha lists the record.
    OnlyKoha(KohaPullRow),
    /// Only the Elzevir lists the record.
    OnlyElzevir(KohaPullRow),
}

impl PullCheck {
    /// Whether the record's rows agree.
    #[must_use]
    pub const fn agrees(&self) -> bool {
        matches!(self, Self::Same(_))
    }
}

/// Compares the two lists record by record, in `biblionumber` order
/// (docs/specs/circulation/holds-to-pull.md, section 4).
#[must_use]
pub fn compare_pull_lists(koha: &[KohaPullRow], elzevir: &[KohaPullRow]) -> Vec<PullCheck> {
    let mut by_record: std::collections::BTreeMap<
        u64,
        (Option<&KohaPullRow>, Option<&KohaPullRow>),
    > = std::collections::BTreeMap::new();
    for row in koha {
        by_record.entry(row.biblionumber).or_default().0 = Some(row);
    }
    for row in elzevir {
        by_record.entry(row.biblionumber).or_default().1 = Some(row);
    }
    by_record
        .into_values()
        .filter_map(|pair| match pair {
            (Some(koha), Some(ours)) if koha == ours => Some(PullCheck::Same(koha.clone())),
            (Some(koha), Some(ours)) => Some(PullCheck::Differs {
                koha: koha.clone(),
                elzevir: ours.clone(),
            }),
            (Some(koha), None) => Some(PullCheck::OnlyKoha(koha.clone())),
            (None, Some(ours)) => Some(PullCheck::OnlyElzevir(ours.clone())),
            (None, None) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(biblionumber: u64, pull: u32) -> KohaPullRow {
        KohaPullRow {
            biblionumber,
            pull,
            available: 2,
            patrons: 1,
            borrowernumber: 5034,
            placed_on: "2026-12-03".to_owned(),
            pickup: "Central".to_owned(),
        }
    }

    #[test]
    fn rows_pair_by_record_and_each_side_alone_is_a_difference() {
        let checks = compare_pull_lists(
            &[row(3, 1), row(1, 1), row(2, 1)],
            &[row(1, 1), row(2, 2), row(4, 1)],
        );
        assert_eq!(
            checks,
            vec![
                PullCheck::Same(row(1, 1)),
                PullCheck::Differs {
                    koha: row(2, 1),
                    elzevir: row(2, 2)
                },
                PullCheck::OnlyKoha(row(3, 1)),
                PullCheck::OnlyElzevir(row(4, 1)),
            ]
        );
        assert!(checks[0].agrees() && !checks[1].agrees());
        assert!(compare_pull_lists(&[], &[]).is_empty());
    }

    #[test]
    fn the_recording_of_the_oracle_reads_as_a_list() {
        let text = include_str!("../../../scenarios/circulacao/holds-to-pull-wide.koha.json");
        let list: KohaPullList = serde_json::from_str(text).unwrap();
        assert_eq!(
            (list.first.as_str(), list.last.as_str()),
            ("2026-12-09", "2026-12-19")
        );
        assert_eq!(list.rows.len(), 6);
        assert_eq!(
            list.rows.first().map(|row| (row.biblionumber, row.pull)),
            Some((16, 1))
        );
    }
}
