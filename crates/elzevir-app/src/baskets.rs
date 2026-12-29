// SPDX-License-Identifier: GPL-3.0-or-later
//! Baskets of orders, as commands and a read port (docs/specs/acquisitions/orders.md, items
//! 1 to 4).
//!
//! The rules of one basket and of who may manage it are pure, in
//! [`elzevir_domain::acquisitions::basket`]; the writer checks the vendor, the contract, the
//! branches, the people and the version read in the command's transaction.

use std::collections::BTreeMap;

use elzevir_domain::acquisitions::basket::{Basket, BasketDraft, BasketRefusal};
use elzevir_domain::catalog::BranchId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::SendId;
use crate::staff::StaffId;
use crate::vendors::{ContractId, VendorId};

/// Internal identifier of a basket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BasketId(pub i64);

/// A basket's header as staff filled it in: its fields and the contract it names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketHeader {
    /// Its fields.
    pub basket: BasketDraft,
    /// One of its vendor's contracts (item 1; Koha: `aqbasket.contractnumber`).
    pub contract: Option<ContractId>,
}

/// A change to the baskets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BasketCommand {
    /// Creates a basket for an active vendor, made by the staff member who sends it
    /// (item 1; Koha: `NewBasket`).
    Add {
        /// The vendor.
        vendor: VendorId,
        /// Its header.
        header: BasketHeader,
        /// The library's today, the day it is created on and the day a contract must not
        /// have ended by.
        today: Date,
        /// The sending of the form, so that the same one sent twice is done once
        /// (docs/specs/acquisitions/orders.md, item 29).
        #[serde(default)]
        send: Option<SendId>,
    },
    /// Saves a basket's header (item 1; Koha: `ModBasketHeader`).
    Edit {
        /// The basket.
        id: BasketId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        header: BasketHeader,
        /// The library's today, the day a newly named contract must not have ended by.
        today: Date,
    },
    /// Replaces the staff accounts that may manage the basket besides its creator (item 4;
    /// Koha: `ModBasketUsers`).
    SetUsers {
        /// The basket.
        id: BasketId,
        /// The version the person read.
        row_version: i64,
        /// Its users, without repeats.
        users: Vec<StaffId>,
    },
    /// Closes the basket on `today`, its lines that are neither complete nor cancelled
    /// becoming ordered (item 5; Koha: `Koha::Acquisition::Basket::close`).
    Close {
        /// The basket.
        id: BasketId,
        /// The version the person read.
        row_version: i64,
        /// The library's today, the closing day.
        today: Date,
        /// Whether the closed basket goes into a new closed group named as it is, billed
        /// to and delivered at its branches (item 9; Koha: `createbasketgroup`).
        group: bool,
    },
    /// Reopens a closed basket, its lines that are neither complete nor cancelled becoming
    /// new again (item 6; Koha: `ReopenBasket`).
    Reopen {
        /// The basket.
        id: BasketId,
        /// The version the person read.
        row_version: i64,
    },
    /// Records that the basket's order went to its vendor by e-mail (item 8; Koha logs
    /// `ACQUISITION ORDER`). It is sent after the e-mail went, so it checks no version.
    RecordOrderMail {
        /// The basket.
        id: BasketId,
        /// When the e-mail went.
        sent_at: jiff::Timestamp,
        /// The address it went to.
        to: String,
    },
    /// Deletes a basket, open or closed, after cancelling each of its lines that is not
    /// cancelled (item 7). Koha: `basket.pl`, `cud-delete`.
    Delete(BasketDeletion),
    /// Adds Koha's basket groups and baskets, groups first, leaving those an earlier switch
    /// brought (item 27).
    MigrateKoha(Box<crate::koha_migration::KohaBasketsBatch>),
}

/// A basket to delete (item 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasketDeletion {
    /// The basket.
    pub id: BasketId,
    /// The version the person read.
    pub row_version: i64,
    /// Whether each line's record goes too when nothing else uses it (item 19).
    pub delete_records: bool,
    /// Now in the library time zone, for the lines' cancelling.
    pub at: jiff::Zoned,
}

/// What deleting a basket did (item 7): what cancelling did to each line that was not
/// cancelled yet. Koha: `cannotdelbiblios`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketDeleted {
    /// The basket, now gone.
    pub id: BasketId,
    /// Its vendor.
    pub vendor: VendorId,
    /// Each line cancelled on the way, in line order.
    pub lines: Vec<crate::order_cancellations::Cancellation>,
}

impl BasketCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add { .. } => "acquisitions.add_basket",
            Self::Edit { .. } => "acquisitions.edit_basket",
            Self::SetUsers { .. } => "acquisitions.set_basket_users",
            Self::Close { .. } => "acquisitions.close_basket",
            Self::Reopen { .. } => "acquisitions.reopen_basket",
            Self::RecordOrderMail { .. } => "acquisitions.mail_basket_order",
            Self::Delete(_) => "acquisitions.delete_basket",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_baskets",
        }
    }
}

/// What a basket write did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BasketOutput {
    /// The basket is saved, at this version.
    Saved {
        /// The basket.
        id: BasketId,
        /// Its version now.
        row_version: i64,
    },
    /// The order's e-mail is recorded on basket `0` (item 8).
    OrderMailed(BasketId),
    /// The basket is gone, its lines cancelled first (item 7).
    Deleted(Box<BasketDeleted>),
    /// Koha's groups and baskets were written (item 27).
    Switched(Box<BasketsSwitched>),
}

/// What writing Koha's basket groups and baskets did (item 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketsSwitched {
    /// Groups added.
    pub groups: usize,
    /// Groups an earlier switch brought, left as they are.
    pub groups_again: usize,
    /// Baskets added.
    pub baskets: usize,
    /// Baskets an earlier switch brought, left as they are.
    pub baskets_again: usize,
    /// Groups whose vendor did not come, by Koha number; left out.
    pub groups_left: Vec<u64>,
    /// Baskets whose vendor did not come, by Koha number; left out with their lines.
    pub baskets_left: Vec<u64>,
    /// Branches named that did not come, left off.
    pub branches_missing: usize,
    /// Contracts named that did not come, left off.
    pub contracts_missing: usize,
    /// Creators and users whose staff account is not here, left off.
    pub staff_missing: usize,
    /// Baskets that name a group that did not come, of another vendor, or while the
    /// basket is open, left out of it.
    pub groups_not_kept: usize,
}

/// Why a basket write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BasketChangeRefusal {
    /// The basket breaks a rule of item 1.
    #[error(transparent)]
    Invalid(#[from] BasketRefusal),
    /// No basket has this number.
    #[error("there is no basket {}", .0.0)]
    Unknown(BasketId),
    /// Someone changed the basket since it was read.
    #[error("the basket changed since it was read")]
    Stale,
    /// The staff member may not manage the basket (item 4).
    #[error("the basket is managed by others")]
    NotYours,
    /// No vendor has this number.
    #[error("there is no vendor {}", .0.0)]
    UnknownVendor(VendorId),
    /// The vendor is not active, so it takes no new basket (item 1).
    #[error("the vendor is not active")]
    InactiveVendor,
    /// The vendor has no such contract.
    #[error("the vendor has no contract {}", .0.0)]
    UnknownContract(ContractId),
    /// The contract has ended and the basket did not already name it (item 1).
    #[error("the contract has ended")]
    ContractEnded,
    /// No branch has this number.
    #[error("there is no branch {}", .0.0)]
    UnknownBranch(BranchId),
    /// No staff account has this number.
    #[error("there is no staff account {}", .0.0)]
    UnknownStaff(StaffId),
    /// The basket is closed already (item 5; Koha: `Basket::AlreadyClosed`).
    #[error("the basket is closed already")]
    AlreadyClosed,
    /// The basket is open, so there is nothing to reopen (item 6).
    #[error("the basket is open")]
    NotClosed,
    /// The basket is in a basket group, so it is not reopened (item 6; Koha's page
    /// disables the button).
    #[error("the basket is in a basket group")]
    Grouped,
    /// A standing basket is never closed (item 5).
    #[error("a standing basket is not closed")]
    Standing,
    /// The basket has no line, not even a cancelled one (item 5; Koha: `unclosable`).
    #[error("the basket has no line")]
    NoLines,
    /// A line that is not cancelled has an uncertain price (item 5).
    #[error("a line's price is uncertain")]
    UncertainPrice,
    /// No line is new or ordered, so the order would list nothing (item 8).
    #[error("no line to order")]
    NothingToOrder,
    /// The basket has documents, so it is not deleted (purchase-documents.md, item 7).
    #[error("the basket has {0} documents")]
    HasDocuments(u32),
    /// Lines of the basket were received, so it is not deleted (item 7). Koha: its basket
    /// page warns that the Items received are deleted.
    #[error("{0} lines of the basket were received")]
    HasReceived(u32),
    /// The form was already sent, and made this basket (item 29).
    #[error("the form was already sent")]
    AlreadySent(BasketId),
    /// No contact of the vendor receives orders (item 8; Koha: `no_email`).
    #[error("the vendor has no contact for orders")]
    NoOrdersContact,
    /// The address the order went to is empty or longer than an e-mail address can be.
    #[error("the order's address does not fit")]
    MailAddress,
}

impl BasketChangeRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "basket-error-unknown",
            Self::Stale => "basket-error-stale",
            Self::NotYours => "basket-error-not-yours",
            Self::UnknownVendor(_) => "basket-error-unknown-vendor",
            Self::InactiveVendor => "basket-error-inactive-vendor",
            Self::UnknownContract(_) => "basket-error-unknown-contract",
            Self::ContractEnded => "basket-error-contract-ended",
            Self::UnknownBranch(_) => "basket-error-unknown-branch",
            Self::UnknownStaff(_) => "basket-error-unknown-staff",
            Self::AlreadyClosed => "basket-error-already-closed",
            Self::NotClosed => "basket-error-not-closed",
            Self::Grouped => "basket-error-grouped",
            Self::Standing => "basket-error-standing",
            Self::NoLines => "basket-error-no-lines",
            Self::UncertainPrice => "basket-error-uncertain-price",
            Self::NothingToOrder => "basket-error-nothing-to-order",
            Self::HasDocuments(_) => "basket-error-has-documents",
            Self::HasReceived(_) => "basket-error-has-received",
            Self::AlreadySent(_) => "form-already-sent",
            Self::NoOrdersContact => "basket-error-no-orders-contact",
            Self::MailAddress => "basket-error-mail-address",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing baskets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BasketsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] BasketChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("baskets unavailable: {0}")]
    Unavailable(String),
}

/// A basket as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBasket {
    /// The basket.
    pub id: BasketId,
    /// Its version, sent back with a change.
    pub row_version: i64,
    /// Its vendor.
    pub vendor: VendorId,
    /// Its fields.
    pub basket: Basket,
    /// The contract it names.
    pub contract: Option<ContractId>,
    /// Who created it; `None` when the account is gone or the command line made it.
    pub creator: Option<StaffId>,
    /// Its users, by account number.
    pub users: Vec<StaffId>,
    /// The day it was created (Koha: `creationdate`).
    pub created_on: Date,
    /// The day it was closed (Koha: `closedate`).
    pub closed_on: Option<Date>,
    /// The last time its order went to the vendor by e-mail (item 8).
    pub order_mail: Option<OrderMailed>,
    /// The basket group it is in (item 9).
    pub group: Option<crate::basket_groups::BasketInGroup>,
}

/// An order's e-mail as recorded on its basket (item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderMailed {
    /// When it went.
    pub sent_at: jiff::Timestamp,
    /// The address it went to.
    pub to: String,
}

/// One line of a vendor's list of baskets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketLine {
    /// The basket.
    pub id: BasketId,
    /// Its name.
    pub name: String,
    /// Whether it is standing.
    pub standing: bool,
    /// The day it was created.
    pub created_on: Date,
    /// The day it was closed.
    pub closed_on: Option<Date>,
}

/// How many baskets of a vendor are open and closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BasketCount {
    /// Baskets not closed, standing ones included.
    pub open: u64,
    /// Closed baskets.
    pub closed: u64,
}

/// The baskets, read and changed.
pub trait Baskets: Send + Sync {
    /// How many baskets each vendor with any has (item 24).
    ///
    /// # Errors
    /// [`BasketsError::Unavailable`] when storage fails.
    fn counts(&self) -> Result<BTreeMap<VendorId, BasketCount>, BasketsError>;

    /// The baskets of vendor `vendor`, newest first, then by number.
    ///
    /// # Errors
    /// [`BasketsError::Unavailable`] when storage fails.
    fn baskets(&self, vendor: VendorId) -> Result<Vec<BasketLine>, BasketsError>;

    /// One basket, or `None` when there is no such basket.
    ///
    /// # Errors
    /// [`BasketsError::Unavailable`] when storage fails.
    fn basket(&self, id: BasketId) -> Result<Option<StoredBasket>, BasketsError>;

    /// The library's text of the order e-mail, if it wrote one (item 8).
    ///
    /// # Errors
    /// [`BasketsError::Unavailable`] when storage fails.
    fn order_text(&self) -> Result<Option<elzevir_domain::notice_text::NoticeText>, BasketsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`BasketsError`] when it is refused or storage fails.
    fn change_baskets(
        &self,
        actor: StaffId,
        command: BasketCommand,
    ) -> Result<BasketOutput, BasketsError>;
}
