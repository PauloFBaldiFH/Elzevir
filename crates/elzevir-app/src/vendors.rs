// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor registry, as commands and a read port (docs/specs/acquisitions/vendors.md,
//! items 1 to 8 and 14 to 20).
//!
//! The rules of one vendor are pure, in [`elzevir_domain::acquisitions::vendor`]; the writer
//! checks the version read and replaces the contacts in the command's transaction.

use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::vendor::{Vendor, VendorRefusal};
use serde::{Deserialize, Serialize};

/// Internal identifier of a vendor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VendorId(pub i64);

/// A change to the vendors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VendorCommand {
    /// Adds a vendor with its contacts.
    Add(Vendor),
    /// Saves a vendor and replaces its contacts with the ones sent (item 5).
    Edit {
        /// The vendor.
        id: VendorId,
        /// The version the person read.
        row_version: i64,
        /// What it becomes.
        vendor: Vendor,
    },
    /// Deletes a vendor and its contacts (item 7).
    Delete {
        /// The vendor.
        id: VendorId,
        /// The version the person read.
        row_version: i64,
    },
    /// Adds a Koha vendor with its contacts, fitted by the switch (item 13). A vendor an
    /// earlier switch brought, still there, is left as it is.
    MigrateKoha(Box<crate::koha_migration::KohaVendor>),
}

impl VendorCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "acquisitions.add_vendor",
            Self::Edit { .. } => "acquisitions.edit_vendor",
            Self::Delete { .. } => "acquisitions.delete_vendor",
            Self::MigrateKoha(_) => "acquisitions.migrate_koha_vendor",
        }
    }
}

/// What a vendor write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorOutput {
    /// The vendor is saved, at this version.
    Saved {
        /// The vendor.
        id: VendorId,
        /// Its version now.
        row_version: i64,
    },
    /// The vendor and its contacts are gone.
    Deleted(VendorId),
    /// A Koha vendor came (item 13).
    Switched {
        /// The vendor.
        id: VendorId,
        /// Whether an earlier switch had brought it, so it was left as it is.
        again: bool,
    },
}

/// Why a vendor write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VendorChangeRefusal {
    /// The vendor breaks a rule of items 1 to 4.
    #[error(transparent)]
    Invalid(#[from] VendorRefusal),
    /// No vendor has this number.
    #[error("there is no vendor {}", .0.0)]
    Unknown(VendorId),
    /// Someone changed the vendor since it was read (item 5).
    #[error("the vendor changed since it was read")]
    Stale,
    /// Subscriptions name the vendor, so it cannot be deleted (items 7 and 11).
    #[error("{subscriptions} subscriptions name the vendor")]
    InUse {
        /// How many subscriptions name it.
        subscriptions: usize,
    },
    /// The currency registry has no such currency (item 15).
    #[error("there is no currency {0}")]
    UnknownCurrency(CurrencyCode),
    /// The currency is archived and the vendor did not already name it (item 15).
    #[error("the currency {0} is archived")]
    ArchivedCurrency(CurrencyCode),
}

impl VendorChangeRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "vendor-error-unknown",
            Self::Stale => "vendor-error-stale",
            Self::InUse { .. } => "vendor-error-in-use",
            Self::UnknownCurrency(_) => "vendor-error-unknown-currency",
            Self::ArchivedCurrency(_) => "vendor-error-archived-currency",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing vendors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VendorsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] VendorChangeRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("vendors unavailable: {0}")]
    Unavailable(String),
}

/// A vendor as stored, with its version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredVendor {
    /// The vendor.
    pub id: VendorId,
    /// Its version, sent back with a change (item 5).
    pub row_version: i64,
    /// Its fields, contacts, payment methods and other names, each list in its order.
    pub vendor: Vendor,
}

/// One line of the vendor list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorLine {
    /// The vendor.
    pub id: VendorId,
    /// Its name.
    pub name: String,
    /// Whether it is active.
    pub active: bool,
    /// How many contacts it has.
    pub contacts: u32,
}

/// The vendors, read and changed.
pub trait Vendors: Send + Sync {
    /// Every vendor, by name without regard to case, then by number.
    ///
    /// # Errors
    /// [`VendorsError::Unavailable`] when storage fails.
    fn vendors(&self) -> Result<Vec<VendorLine>, VendorsError>;

    /// One vendor with its contacts, or `None` when there is no such vendor.
    ///
    /// # Errors
    /// [`VendorsError::Unavailable`] when storage fails.
    fn vendor(&self, id: VendorId) -> Result<Option<StoredVendor>, VendorsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`VendorsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: VendorCommand,
    ) -> Result<VendorOutput, VendorsError>;
}
