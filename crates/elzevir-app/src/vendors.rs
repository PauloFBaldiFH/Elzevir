// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor registry, as commands and a read port (docs/specs/acquisitions/vendors.md,
//! items 1 to 8 and 14 to 20), the library's list of payment methods (item 18), and the
//! vendors' contracts (items 21 and 22).
//!
//! The rules of one vendor are pure, in [`elzevir_domain::acquisitions::vendor`]; the writer
//! checks the version read and replaces the contacts in the command's transaction.

use elzevir_domain::acquisitions::contract::{Contract, ContractDraft, ContractRefusal};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::purchasing::MAX_PAYMENT_METHOD;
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
    /// Writes the vendors' names in the Items Koha gave their numbers, once the switch
    /// brought both (docs/specs/catalog/items.md, item 51).
    NameItemSources,
    /// Adds, renames or removes a payment method of the library's list (item 18).
    ChangePaymentMethod(PaymentMethodChange),
    /// Adds a contract to a vendor (item 22).
    AddContract {
        /// The vendor.
        vendor: VendorId,
        /// The contract as typed.
        contract: ContractDraft,
    },
    /// Saves a contract (item 22).
    EditContract {
        /// The contract.
        id: ContractId,
        /// What it becomes.
        contract: ContractDraft,
    },
    /// Deletes a contract (item 22).
    DeleteContract(ContractId),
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
            Self::NameItemSources => "acquisitions.name_item_sources",
            Self::ChangePaymentMethod(_) => "acquisitions.change_payment_method",
            Self::AddContract { .. } => "acquisitions.add_contract",
            Self::EditContract { .. } => "acquisitions.edit_contract",
            Self::DeleteContract(_) => "acquisitions.delete_contract",
        }
    }

    /// Whether it changes a contract, which needs the contracts permission instead of the
    /// vendors permission (item 22).
    #[must_use]
    pub const fn changes_a_contract(&self) -> bool {
        matches!(
            self,
            Self::AddContract { .. } | Self::EditContract { .. } | Self::DeleteContract(_)
        )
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
        /// Whether an earlier switch had brought it, so only its empty acquisitions fields
        /// were filled (item 25).
        again: bool,
        /// What the writer fitted.
        fitted: VendorSwitched,
    },
    /// How many Items have a vendor's name in the place of its Koha number.
    ItemSourcesNamed(usize),
    /// The list of payment methods changed (item 18).
    PaymentMethodChanged,
    /// The contract is saved (item 22).
    ContractSaved(ContractId),
    /// The contract is gone (item 22).
    ContractDeleted(ContractId),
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
    /// Baskets name the vendor, so it cannot be deleted (item 7;
    /// docs/specs/acquisitions/orders.md, item 1).
    #[error("{baskets} baskets name the vendor")]
    HasBaskets {
        /// How many baskets name it.
        baskets: usize,
    },
    /// Periods of agreements about electronic resources name the contract
    /// (docs/specs/acquisitions/electronic-resources.md, item 8).
    #[error("{periods} periods of agreements name the contract")]
    ContractOfAgreement {
        /// How many periods name it.
        periods: u64,
    },
    /// Invoices name the vendor, so it cannot be deleted (item 7;
    /// docs/specs/acquisitions/receiving.md, item 5).
    #[error("{invoices} invoices name the vendor")]
    HasInvoices {
        /// How many invoices name it.
        invoices: usize,
    },
    /// Agreements, platforms, or packages of the online collection name the vendor, so it
    /// cannot be deleted (docs/specs/acquisitions/electronic-resources.md, item 14).
    #[error("{count} of the online collection name the vendor")]
    HasOnline {
        /// How many name it.
        count: u64,
    },
    /// Connections by EDIFACT are with the vendor, so it cannot be deleted
    /// (docs/specs/acquisitions/edifact.md, item 27).
    #[error("{count} connections are with the vendor")]
    HasEdi {
        /// How many are.
        count: u64,
    },
    /// The currency registry has no such currency (item 15).
    #[error("there is no currency {0}")]
    UnknownCurrency(CurrencyCode),
    /// The currency is archived and the vendor did not already name it (item 15).
    #[error("the currency {0} is archived")]
    ArchivedCurrency(CurrencyCode),
    /// A payment method is neither on the library's list nor already named by the vendor
    /// (item 18).
    #[error("a payment method is not on the library's list")]
    UnlistedPaymentMethod,
    /// A payment method's name is empty, longer than 100 characters or holds a control
    /// character (item 18).
    #[error("a payment method needs a name of 1 to 100 characters")]
    BadPaymentMethodName,
    /// Another payment method has the name, ignoring case (item 18).
    #[error("another payment method has this name")]
    PaymentMethodTaken,
    /// No payment method has this number.
    #[error("the payment method is no longer on the list")]
    UnknownPaymentMethod,
    /// The contract breaks a rule of item 21.
    #[error(transparent)]
    Contract(#[from] ContractRefusal),
    /// No contract has this number.
    #[error("there is no contract {}", .0.0)]
    UnknownContract(ContractId),
    /// Baskets name the contract, so it cannot be deleted (item 22).
    #[error("{baskets} baskets name the contract")]
    ContractInUse {
        /// How many baskets name it.
        baskets: usize,
    },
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
            Self::HasBaskets { .. } => "vendor-error-has-baskets",
            Self::HasInvoices { .. } => "vendor-error-has-invoices",
            Self::HasOnline { .. } => "vendor-error-has-online",
            Self::HasEdi { .. } => "vendor-error-has-edi",
            Self::UnknownCurrency(_) => "vendor-error-unknown-currency",
            Self::ArchivedCurrency(_) => "vendor-error-archived-currency",
            Self::UnlistedPaymentMethod => "vendor-error-unlisted-payment-method",
            Self::BadPaymentMethodName => "payment-methods-error-name",
            Self::PaymentMethodTaken => "payment-methods-error-taken",
            Self::UnknownPaymentMethod => "payment-methods-error-unknown",
            Self::Contract(refusal) => refusal.message_key(),
            Self::UnknownContract(_) => "contract-error-unknown",
            Self::ContractInUse { .. } => "contract-error-in-use",
            Self::ContractOfAgreement { .. } => "contract-error-of-agreement",
        }
    }
}

/// A payment method of the library's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PaymentMethodId(pub i64);

/// A payment method as the library named it (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentMethod {
    /// Which method.
    pub id: PaymentMethodId,
    /// Its name.
    pub name: String,
}

/// A change to the list of payment methods (item 18), as the suggestion reasons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentMethodChange {
    /// A new method.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a method; vendors keep the name they had.
    Rename {
        /// The method.
        id: PaymentMethodId,
        /// Its new name.
        name: String,
    },
    /// The method is no longer offered; vendors keep its name.
    Remove {
        /// The method.
        id: PaymentMethodId,
    },
}

impl PaymentMethodChange {
    /// The change with its name trimmed.
    ///
    /// # Errors
    /// [`VendorChangeRefusal::BadPaymentMethodName`] for an empty or too long name, or one
    /// with a control character.
    pub fn checked(self) -> Result<Self, VendorChangeRefusal> {
        let name_of = |name: &str| {
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > MAX_PAYMENT_METHOD
                || name.chars().any(char::is_control)
            {
                Err(VendorChangeRefusal::BadPaymentMethodName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: name_of(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: name_of(&name)?,
            },
            Self::Remove { id } => Self::Remove { id },
        })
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

/// Internal identifier of a contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ContractId(pub i64);

/// A contract as stored (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredContract {
    /// The contract.
    pub id: ContractId,
    /// Its vendor.
    pub vendor: VendorId,
    /// Its name, description and days.
    pub contract: Contract,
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
    /// Its other names, in their order (item 24).
    pub other_names: Vec<String>,
}

/// What the writer fitted of one Koha vendor (item 25).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VendorSwitched {
    /// Currency names the currency switch did not keep, or kept archived, left empty.
    pub currencies_left: usize,
    /// Payment methods added to the library's list.
    pub methods_added: usize,
    /// Contracts brought (item 25.6).
    pub contracts_added: usize,
    /// For a vendor an earlier switch brought: whether Koha filled empty fields.
    pub filled: bool,
    /// For such a vendor: Koha contacts with a fax or acquisitions flags, whose contacts
    /// stayed as they were.
    pub contacts_kept: usize,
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

    /// The library's payment methods, by name without regard to case (item 18).
    ///
    /// # Errors
    /// [`VendorsError::Unavailable`] when storage fails.
    fn payment_methods(&self) -> Result<Vec<PaymentMethod>, VendorsError>;

    /// The contracts of vendor `vendor`, by start day, then name, then number (item 23).
    ///
    /// # Errors
    /// [`VendorsError::Unavailable`] when storage fails.
    fn contracts(&self, vendor: VendorId) -> Result<Vec<StoredContract>, VendorsError>;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payment_method_name_is_trimmed_and_checked() {
        let add = |name: &str| {
            PaymentMethodChange::Add {
                name: name.to_owned(),
            }
            .checked()
        };
        assert_eq!(
            add("  Boleto "),
            Ok(PaymentMethodChange::Add {
                name: "Boleto".to_owned()
            })
        );
        for bad in ["", "   ", "a\u{7}b"] {
            assert_eq!(
                add(bad),
                Err(VendorChangeRefusal::BadPaymentMethodName),
                "{bad:?}"
            );
        }
        assert_eq!(
            add(&"x".repeat(MAX_PAYMENT_METHOD + 1)),
            Err(VendorChangeRefusal::BadPaymentMethodName)
        );
        assert!(add(&"x".repeat(MAX_PAYMENT_METHOD)).is_ok());
    }
}
