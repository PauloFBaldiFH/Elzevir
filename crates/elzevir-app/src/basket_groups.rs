// SPDX-License-Identifier: GPL-3.0-or-later
//! Basket groups, as commands and a read port (docs/specs/acquisitions/orders.md, item 9).
//!
//! The rules of one group are pure, in [`elzevir_domain::acquisitions::basket_group`]; the
//! writer checks the vendor, the branches, the baskets and the version read in the
//! command's transaction. Koha: `acqui/basketgroup.pl`, with `acquisition.group_manage`.

use elzevir_domain::acquisitions::basket_group::{BasketGroup, GroupDraft, GroupRefusal};
use elzevir_domain::catalog::BranchId;
use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
use crate::staff::StaffId;
use crate::vendors::VendorId;

/// Most baskets one group holds, a bound on what one form sends.
pub const MAX_GROUP_BASKETS: usize = 500;

/// Internal identifier of a basket group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GroupId(pub i64);

/// A change to the basket groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupCommand {
    /// Makes a group of closed baskets of vendor `vendor`, open or already closed. Koha:
    /// `NewBasketgroup`.
    Add {
        /// The vendor.
        vendor: VendorId,
        /// Its fields.
        group: GroupDraft,
        /// Its baskets, each closed and of the vendor; one in another group moves here.
        baskets: Vec<BasketId>,
        /// Whether it is closed at once (Koha: `closedbg`).
        closed: bool,
    },
    /// Saves an open group with new fields and its whole list of baskets, which replaces
    /// the list it had. Koha: `ModBasketgroup`.
    Edit {
        /// The group.
        id: GroupId,
        /// The version the person read.
        row_version: i64,
        /// Its fields.
        group: GroupDraft,
        /// Its baskets.
        baskets: Vec<BasketId>,
    },
    /// Closes an open group, ready to be printed. Koha: `CloseBasketgroup`.
    Close {
        /// The group.
        id: GroupId,
        /// The version the person read.
        row_version: i64,
    },
    /// Reopens a closed group. Koha: `ReOpenBasketgroup`.
    Reopen {
        /// The group.
        id: GroupId,
        /// The version the person read.
        row_version: i64,
    },
    /// Deletes a group; its baskets stay, in no group. Koha: `DelBasketgroup`.
    Delete {
        /// The group.
        id: GroupId,
        /// The version the person read.
        row_version: i64,
    },
}

impl GroupCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "acquisitions.add_basket_group",
            Self::Edit { .. } => "acquisitions.edit_basket_group",
            Self::Close { .. } => "acquisitions.close_basket_group",
            Self::Reopen { .. } => "acquisitions.reopen_basket_group",
            Self::Delete { .. } => "acquisitions.delete_basket_group",
        }
    }
}

/// What a basket group write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupOutput {
    /// The group is saved, at this version.
    Saved {
        /// The group.
        id: GroupId,
        /// Its version now.
        row_version: i64,
    },
    /// The group is gone.
    Deleted(GroupId),
}

/// Why a basket group write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GroupChangeRefusal {
    /// The group breaks a rule of its fields.
    #[error(transparent)]
    Invalid(#[from] GroupRefusal),
    /// No group has this number.
    #[error("there is no basket group {}", .0.0)]
    Unknown(GroupId),
    /// No vendor has this number.
    #[error("there is no vendor {}", .0.0)]
    UnknownVendor(VendorId),
    /// No branch has this number.
    #[error("there is no branch {}", .0.0)]
    UnknownBranch(BranchId),
    /// No basket has this number.
    #[error("there is no basket {}", .0.0)]
    UnknownBasket(BasketId),
    /// The basket belongs to another vendor.
    #[error("basket {} belongs to another vendor", .0.0)]
    OtherVendor(BasketId),
    /// The basket is not closed. Koha lists only closed baskets to group.
    #[error("basket {} is not closed", .0.0)]
    BasketOpen(BasketId),
    /// The form sends more baskets than a group holds.
    #[error("a basket group holds at most 500 baskets")]
    TooManyBaskets,
    /// The group is closed: it is reopened before it changes. Koha shows a closed group
    /// read-only.
    #[error("the basket group is closed")]
    Closed,
    /// The group is open, so it is not reopened.
    #[error("the basket group is open")]
    NotClosed,
    /// Someone changed the group since it was read.
    #[error("the basket group changed since it was read")]
    Stale,
}

impl GroupChangeRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "basket-group-error-unknown",
            Self::UnknownVendor(_) => "basket-group-error-unknown-vendor",
            Self::UnknownBranch(_) => "basket-group-error-unknown-branch",
            Self::UnknownBasket(_) => "basket-group-error-unknown-basket",
            Self::OtherVendor(_) => "basket-group-error-other-vendor",
            Self::BasketOpen(_) => "basket-group-error-basket-open",
            Self::TooManyBaskets => "basket-group-error-too-many",
            Self::Closed => "basket-group-error-closed",
            Self::NotClosed => "basket-group-error-not-closed",
            Self::Stale => "basket-group-error-stale",
        }
    }
}

/// A basket group read or write that failed.
#[derive(Debug, thiserror::Error)]
pub enum GroupsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] GroupChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("basket groups unavailable: {0}")]
    Unavailable(String),
}

/// A basket group as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredGroup {
    /// The group.
    pub id: GroupId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its vendor.
    pub vendor: VendorId,
    /// Its fields.
    pub group: BasketGroup,
    /// Whether it is closed.
    pub closed: bool,
    /// Its baskets, by number.
    pub baskets: Vec<BasketId>,
}

/// The group a basket is in, as the basket's page names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketInGroup {
    /// The group.
    pub id: GroupId,
    /// Its name.
    pub name: String,
    /// Whether it is closed.
    pub closed: bool,
}

/// The basket groups, read and changed.
pub trait BasketGroups: Send + Sync {
    /// The groups of vendor `vendor`, open ones first, then by name.
    ///
    /// # Errors
    /// [`GroupsError::Unavailable`] when storage fails.
    fn groups(&self, vendor: VendorId) -> Result<Vec<StoredGroup>, GroupsError>;

    /// One group, or `None` when there is no such group.
    ///
    /// # Errors
    /// [`GroupsError::Unavailable`] when storage fails.
    fn group(&self, id: GroupId) -> Result<Option<StoredGroup>, GroupsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`GroupsError`] when it is refused or storage fails.
    fn change_groups(
        &self,
        actor: StaffId,
        command: GroupCommand,
    ) -> Result<GroupOutput, GroupsError>;
}
