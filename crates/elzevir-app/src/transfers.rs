// SPDX-License-Identifier: GPL-3.0-or-later
//! Transfers between branches sent by hand, the list of transfers to receive, and their
//! cancelling (docs/specs/circulation/transfers.md).

use std::collections::BTreeSet;

use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::holds::CheckinHold;
use crate::read_mark::ReadMark;

/// An open transfer, by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TransferId(pub i64);

/// Why an Item travels, for the lists that name it (docs/specs/circulation/transfers.md,
/// item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferWhy {
    /// The staff sent it.
    Manual,
    /// Back to its home branch.
    ToHome,
    /// Back to the branch that held it.
    ToHolding,
    /// To the pickup branch of a hold.
    ForHold,
    /// The hold that had set it aside was cancelled past its pickup days.
    HoldCancelled,
    /// Its days at a stage of its rotation are over (docs/specs/circulation/rotation.md).
    NextStage,
    /// To the stage of its rotation, for it stood somewhere else.
    ToStage,
    /// To the branch with the fewest Items for its limit (the same, item 21).
    ItemLimit,
}

impl TransferWhy {
    /// Every reason the interface names.
    pub const ALL: &[Self] = &[
        Self::Manual,
        Self::ToHome,
        Self::ToHolding,
        Self::ForHold,
        Self::HoldCancelled,
        Self::NextStage,
        Self::ToStage,
        Self::ItemLimit,
    ];

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::ToHome => "to-home",
            Self::ToHolding => "to-holding",
            Self::ForHold => "for-hold",
            Self::HoldCancelled => "hold-cancelled",
            Self::NextStage => "next-stage",
            Self::ToStage => "to-stage",
            Self::ItemLimit => "item-limit",
        }
    }

    /// The name stored with the transfer, which is Koha's.
    #[must_use]
    pub const fn stored(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::ToHome => "ReturnToHome",
            Self::ToHolding => "ReturnToHolding",
            Self::ForHold => "Reserve",
            Self::HoldCancelled => "CancelReserve",
            Self::NextStage => "StockrotationAdvance",
            Self::ToStage => "StockrotationRepatriation",
            Self::ItemLimit => "LibraryFloatLimit",
        }
    }

    /// The reason stored under this name; `None` for one this version does not know.
    #[must_use]
    pub fn from_stored(name: &str) -> Option<Self> {
        (Self::ALL.iter().copied()).find(|why| why.stored() == name)
    }

    /// The number a report has for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Manual => 1,
            Self::ToHome => 2,
            Self::ToHolding => 3,
            Self::ForHold => 4,
            Self::HoldCancelled => 5,
            Self::NextStage => 6,
            Self::ToStage => 7,
            Self::ItemLimit => 8,
        }
    }
}

/// An Item sent by hand from the desk's branch to another (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRequest {
    /// The Item's barcode, as typed or scanned.
    pub barcode: String,
    /// The branch of the desk, where the Item leaves from (Koha: the logged-in library).
    pub from: BranchId,
    /// Where it goes.
    pub to: BranchId,
    /// The staff send it although a hold would take it (Koha: `IgnoreHold`).
    pub ignore_hold: bool,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What a transfer did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferOutcome {
    /// The Item is in transit (Koha: `WasTransfered`); with the hold the staff chose to
    /// ignore, which Koha still reports (`ResFound`).
    Sent {
        /// The hold found and ignored.
        ignored: Option<CheckinHold>,
    },
    /// A hold would take the Item, so it stays until the staff decide (Koha: `ResFound`).
    HoldFound(CheckinHold),
}

/// A transfer at the desk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transferred {
    /// The Item.
    pub item: ItemId,
    /// The patron whose loan the transfer ended first (Koha: `WasReturned`).
    pub returned_from: Option<PatronId>,
    /// Sent, or held back by a hold.
    pub outcome: TransferOutcome,
    /// Whether the hold that had the Item went back to the head of the queue
    /// (docs/specs/circulation/holds.md, item 16b).
    pub hold_back: bool,
}

/// Why a transfer was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransferRefusal {
    /// No Item has this barcode (Koha: `BadBarcode`).
    #[error("no item has this barcode")]
    UnknownBarcode,
    /// The branch does not exist.
    #[error("no such branch")]
    UnknownBranch,
    /// The Item would go to the branch it leaves (Koha: `DestinationEqualsHolding`).
    #[error("the item is already at that branch")]
    SameBranch,
    /// The loan the transfer would end could not end: the Item is withdrawn and may not be
    /// returned.
    #[error("the item is withdrawn")]
    Withdrawn,
    /// The loan the transfer would end goes on: the Item is lost, and the library keeps a lost
    /// Item on loan when it is read (`circulation.desk_blocks.block_lost_returns`).
    #[error("the item is lost and stays on loan")]
    KeptLost,
    /// No open transfer has this number.
    #[error("no such transfer")]
    NoTransfer,
    /// A branch transfer limit forbids the Item's policy to go between the two branches
    /// (Koha: `NotAllowed`).
    #[error("a transfer limit forbids this")]
    NotAllowed,
    /// The library lets only an account that works at every branch send Items (Koha:
    /// `IndependentBranchesTransfers`; docs/specs/operations/staff-profiles.md, item 42d).
    #[error("only an account of every branch sends items to another")]
    OnlyEveryBranch,
}

impl TransferRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::UnknownBarcode => "transfer-error-barcode",
            Self::UnknownBranch => "transfer-error-branch",
            Self::SameBranch => "transfer-error-same-branch",
            Self::Withdrawn => "transfer-error-withdrawn",
            Self::KeptLost => "transfer-error-kept-lost",
            Self::NoTransfer => "transfer-error-none",
            Self::NotAllowed => "transfer-error-not-allowed",
            Self::OnlyEveryBranch => "transfer-error-only-every-branch",
        }
    }
}

/// A transfer on its way to a branch (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingTransfer {
    /// The transfer.
    pub id: TransferId,
    /// The Item.
    pub item: ItemId,
    /// The Item's barcode.
    pub barcode: Option<String>,
    /// The Instance's title.
    pub title: String,
    /// The Item's call number.
    pub call_number: Option<String>,
    /// The branch it comes from.
    pub from: String,
    /// When it was sent.
    pub sent_at: Zoned,
    /// Why it travels, as stored (`Manual`, `ReturnToHome`, `Reserve`, ...).
    pub reason: String,
}

/// What waits at a branch, in numbers (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchWork {
    /// The branch.
    pub branch: BranchId,
    /// Its name.
    pub name: String,
    /// The holds it is to pull the copy of, where one branch pulls for each.
    pub to_pull: u32,
    /// The Items that left from it, or are about to, on no shipment.
    pub unlisted: u32,
    /// When each Item on its way here was sent.
    pub coming: Vec<Zoned>,
}

/// The branch transfer limits of one policy, which replace its former ones (item 10).
///
/// Koha: `admin/branch_transfer_limits.pl`, with `BranchTransferLimitsType` `itemtype`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferLimitsChange {
    /// The policy.
    pub policy: PolicyId,
    /// The pairs of branches, from and to, between which its Items may not travel.
    pub blocked: Vec<(BranchId, BranchId)>,
    /// What the form had read, so that someone else's change is not undone.
    #[serde(default)]
    pub read: Option<ReadMark>,
}

/// The mark of the limits of a policy, in whatever order they come.
#[must_use]
pub fn limits_mark(blocked: &[(BranchId, BranchId)]) -> ReadMark {
    ReadMark::of(&blocked.iter().collect::<BTreeSet<_>>())
}

/// Most pairs in one change: every pair of 100 branches.
pub const MAX_LIMIT_PAIRS: usize = 100 * 99;

/// Whether a transfer sent at `sent_at` is late on `today`, when it may travel `days` (item 7).
#[must_use]
pub fn is_late(sent_at: &Zoned, days: u32, today: jiff::civil::Date) -> bool {
    use jiff::ToSpan;
    /// Ten years: more is never.
    const MOST_DAYS: i64 = 3_650;
    // Koha: the day it was sent plus the days of the warning, passed.
    sent_at
        .date()
        .checked_add(i64::from(days).min(MOST_DAYS).days())
        .is_ok_and(|last| today > last)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_transfer_is_late_after_three_days() {
        let sent: Zoned = "2026-11-20T18:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        assert!(!is_late(&sent, 3, date(2026, 11, 23)));
        assert!(is_late(&sent, 3, date(2026, 11, 24)));
        assert!(!is_late(&sent, 3, date(2026, 11, 19)));
        assert!(is_late(&sent, 0, date(2026, 11, 21)));
        assert!(!is_late(&sent, u32::MAX, date(2030, 1, 1)));
    }
}
