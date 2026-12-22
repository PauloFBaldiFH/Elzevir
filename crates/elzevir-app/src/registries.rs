// SPDX-License-Identifier: GPL-3.0-or-later
//! The registries a library keeps for its Items: branches with their contact data,
//! the shelving places and collections of each branch, and circulation policies
//! (docs/specs/catalog/complete-bibframe.md, items 23a to 23d and 23f), and the barcode
//! prefix of each branch (docs/specs/catalog/automatic-barcodes.md, item 6) and where its
//! new Items start (docs/specs/catalog/items.md, items 44 to 47).

use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use serde::{Deserialize, Serialize};

/// Longest name of a registry row.
pub const MAX_NAME: usize = 256;
/// Longest contact field of a branch.
pub const MAX_CONTACT: usize = 512;

/// A list a new row joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryList {
    /// Branches.
    Branches,
    /// The shelving places of a branch.
    Sublocations(BranchId),
    /// The collections of a branch.
    Collections(BranchId),
    /// Circulation policies.
    Policies,
}

/// One stored row of a registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryEntry {
    /// A branch.
    Branch(BranchId),
    /// A shelving place.
    Sublocation(SublocationId),
    /// A collection.
    Collection(CollectionId),
    /// A circulation policy.
    Policy(PolicyId),
}

/// How people reach a branch (`bf:Organization`); every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchContact {
    /// Postal address.
    pub address: Option<String>,
    /// Phone.
    pub phone: Option<String>,
    /// E-mail.
    pub email: Option<String>,
    /// Web page.
    pub url: Option<String>,
}

/// One change to the registries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryChange {
    /// Adds a row named `name` to `list`.
    Create {
        /// The list.
        list: RegistryList,
        /// Its name.
        name: String,
    },
    /// Renames a row.
    Rename {
        /// The row.
        entry: RegistryEntry,
        /// Its new name.
        name: String,
    },
    /// Deletes a row no Item, shelving place or collection uses.
    Delete(RegistryEntry),
    /// Replaces the contact data of a branch.
    Contact {
        /// The branch.
        branch: BranchId,
        /// Its contact data.
        contact: BranchContact,
    },
    /// Sets or removes the barcode prefix of a branch, for the branch, year and month
    /// format of automatic barcodes; empty removes it.
    BarcodePrefix {
        /// The branch.
        branch: BranchId,
        /// The prefix as typed, or `None` to remove it.
        prefix: Option<String>,
    },
    /// Sets or removes the shelving place where the new Items of a branch start
    /// (docs/specs/catalog/items.md, item 44).
    NewItemPlace {
        /// The branch.
        branch: BranchId,
        /// One of its shelving places, or `None` for no first place.
        place: Option<SublocationId>,
    },
    /// The switch: Koha's `NewItemsDefaultLocation`, one code for every branch (items.md,
    /// item 47).
    KohaNewItemPlace {
        /// The `LOC` code.
        code: String,
    },
}

/// Why a registry change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryRefusal {
    /// The name is empty or too long, or a contact field is too long.
    BadName,
    /// Another row of the same list has this name.
    NameTaken,
    /// The row is in use, so it stays.
    InUse,
    /// No row has this id.
    Unknown,
    /// The barcode prefix is not 1 to 10 ASCII letters or digits.
    BadPrefix,
    /// Another branch has this barcode prefix, case ignored.
    PrefixTaken,
}

impl RegistryRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadName => "registries-error-name",
            Self::NameTaken => "registries-error-taken",
            Self::InUse => "registries-error-in-use",
            Self::Unknown => "registries-error-unknown",
            Self::BadPrefix => "registries-error-prefix",
            Self::PrefixTaken => "registries-error-prefix-taken",
        }
    }
}

/// The change trimmed as it is stored: names trimmed and not empty, contact fields
/// trimmed and empty ones dropped, a barcode prefix trimmed and empty meaning none.
///
/// # Errors
///
/// [`RegistryRefusal::BadName`] when a name is empty or a text is too long, and
/// [`RegistryRefusal::BadPrefix`] when a typed prefix is not one.
pub fn checked(change: RegistryChange) -> Result<RegistryChange, RegistryRefusal> {
    let name = |name: String| {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME {
            Err(RegistryRefusal::BadName)
        } else {
            Ok(trimmed.to_owned())
        }
    };
    let field = |text: Option<String>| -> Result<Option<String>, RegistryRefusal> {
        match text.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) if text.chars().count() > MAX_CONTACT => Err(RegistryRefusal::BadName),
            Some(text) => Ok(Some(text.to_owned())),
        }
    };
    Ok(match change {
        RegistryChange::Create { list, name: typed } => RegistryChange::Create {
            list,
            name: name(typed)?,
        },
        RegistryChange::Rename { entry, name: typed } => RegistryChange::Rename {
            entry,
            name: name(typed)?,
        },
        change @ (RegistryChange::Delete(_) | RegistryChange::NewItemPlace { .. }) => change,
        RegistryChange::KohaNewItemPlace { code } => {
            RegistryChange::KohaNewItemPlace { code: name(code)? }
        }
        RegistryChange::Contact { branch, contact } => RegistryChange::Contact {
            branch,
            contact: BranchContact {
                address: field(contact.address)?,
                phone: field(contact.phone)?,
                email: field(contact.email)?,
                url: field(contact.url)?,
            },
        },
        RegistryChange::BarcodePrefix { branch, prefix } => RegistryChange::BarcodePrefix {
            branch,
            prefix: match prefix.as_deref().map(str::trim) {
                None | Some("") => None,
                Some(typed) => Some(
                    BarcodePrefix::parse(typed)
                        .map_err(|_| RegistryRefusal::BadPrefix)?
                        .as_str()
                        .to_owned(),
                ),
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_empty_ones_refused() {
        assert_eq!(
            checked(RegistryChange::Create {
                list: RegistryList::Policies,
                name: "  Empréstimo normal ".to_owned(),
            }),
            Ok(RegistryChange::Create {
                list: RegistryList::Policies,
                name: "Empréstimo normal".to_owned(),
            })
        );
        assert_eq!(
            checked(RegistryChange::Rename {
                entry: RegistryEntry::Branch(BranchId(1)),
                name: "   ".to_owned(),
            }),
            Err(RegistryRefusal::BadName)
        );
    }

    #[test]
    fn empty_contact_fields_are_dropped() {
        let Ok(RegistryChange::Contact { contact, .. }) = checked(RegistryChange::Contact {
            branch: BranchId(1),
            contact: BranchContact {
                address: Some(" Rua A, 1 ".to_owned()),
                phone: Some(" ".to_owned()),
                email: None,
                url: Some("https://biblioteca.example".to_owned()),
            },
        }) else {
            panic!("a valid contact")
        };
        assert_eq!(contact.address.as_deref(), Some("Rua A, 1"));
        assert_eq!(contact.phone, None);
        assert_eq!(contact.url.as_deref(), Some("https://biblioteca.example"));
    }

    #[test]
    fn a_barcode_prefix_is_trimmed_checked_or_removed() {
        let prefix = |typed: Option<&str>| {
            checked(RegistryChange::BarcodePrefix {
                branch: BranchId(1),
                prefix: typed.map(str::to_owned),
            })
        };
        assert_eq!(
            prefix(Some(" NORTE ")),
            Ok(RegistryChange::BarcodePrefix {
                branch: BranchId(1),
                prefix: Some("NORTE".to_owned()),
            })
        );
        let removed = Ok(RegistryChange::BarcodePrefix {
            branch: BranchId(1),
            prefix: None,
        });
        assert_eq!(prefix(Some("  ")), removed);
        assert_eq!(prefix(None), removed);
        for bad in ["NOR TE", "NORTE-1", "Sé", "ABCDEFGHIJK"] {
            assert_eq!(prefix(Some(bad)), Err(RegistryRefusal::BadPrefix), "{bad}");
        }
    }
}
