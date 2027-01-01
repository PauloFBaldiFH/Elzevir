// SPDX-License-Identifier: GPL-3.0-or-later
//! The registries a library keeps for its Items: branches with their contact data,
//! the shelving places and collections of each branch, and circulation policies
//! (docs/specs/catalog/complete-bibframe.md, items 23a to 23d and 23f), and the barcode
//! prefix of each branch (docs/specs/catalog/automatic-barcodes.md, item 6) and where its
//! new Items start (docs/specs/catalog/items.md, items 44 to 47), and the network its computers
//! are on (docs/specs/operations/staff-profiles.md, item 57).

use elzevir_data::policy_choice::TextFormat;
use elzevir_domain::barcode_format::BarcodePrefix;
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::work_network::WorkNetwork;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;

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
    /// Deletes a row that no other record names.
    Delete(RegistryEntry),
    /// Replaces the contact data of a branch.
    Contact {
        /// The branch.
        branch: BranchId,
        /// Its contact data.
        contact: BranchContact,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// Sets or removes the barcode prefix of a branch, for the branch, year and month
    /// format of automatic barcodes; empty removes it.
    BarcodePrefix {
        /// The branch.
        branch: BranchId,
        /// The prefix as typed, or `None` to remove it.
        prefix: Option<String>,
    },
    /// Whether who enrols on the OPAC may choose the branch; with none marked, any
    /// (docs/specs/opac/patron-account.md, item 35).
    Registration {
        /// The branch.
        branch: BranchId,
        /// It is offered.
        offered: bool,
    },
    /// Sets or removes the network the computers of a branch are on
    /// (docs/specs/operations/staff-profiles.md, item 57).
    WorkNetwork {
        /// The branch.
        branch: BranchId,
        /// Its addresses as typed, or `None` for no network.
        network: Option<String>,
    },
    /// Sets or removes the address a branch reads the messages about requests to other
    /// libraries at (docs/specs/circulation/interlibrary-loan.md, item 99).
    RequestsMail {
        /// The branch.
        branch: BranchId,
        /// Its address as typed, or `None` for no other than its e-mail.
        email: Option<String>,
    },
    /// Sets or removes the shelving place where the new Items of a branch start
    /// (docs/specs/catalog/items.md, item 44).
    NewItemPlace {
        /// The branch.
        branch: BranchId,
        /// One of its shelving places, or `None` for no first place.
        place: Option<SublocationId>,
    },
    /// Whether the public sees the branch in the OPAC (docs/specs/opac/branches.md, item 11).
    InTheOpac {
        /// The branch.
        branch: BranchId,
        /// Whether it shows.
        shown: bool,
    },
    /// Whether patrons pick up holds at the branch (docs/specs/circulation/holds.md, item
    /// 5b).
    HoldPickup {
        /// The branch.
        branch: BranchId,
        /// Whether they do.
        taken: bool,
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
    /// The network of a branch has a part that is not an address, or too many parts.
    BadNetwork,
    /// The address for requests to other libraries is not one e-mail address.
    BadRequestsMail,
    /// Someone else changed it since the form was opened.
    Stale,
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
            Self::BadNetwork => "registries-error-network",
            Self::BadRequestsMail => "registries-error-requests-mail",
            Self::Stale => "form-stale",
        }
    }
}

/// The change trimmed as it is stored: names trimmed and not empty, contact fields
/// trimmed and empty ones dropped, a barcode prefix trimmed and empty meaning none, and a
/// network written one way whatever way it was typed.
///
/// # Errors
///
/// [`RegistryRefusal::BadName`] when a name is empty or a text is too long, and
/// [`RegistryRefusal::BadPrefix`], [`RegistryRefusal::BadNetwork`] or
/// [`RegistryRefusal::BadRequestsMail`] when a typed prefix, network or address is not one.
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
        // Nothing was typed.
        change @ (RegistryChange::Delete(_)
        | RegistryChange::NewItemPlace { .. }
        | RegistryChange::Registration { .. }
        | RegistryChange::InTheOpac { .. }
        | RegistryChange::HoldPickup { .. }) => change,
        RegistryChange::KohaNewItemPlace { code } => {
            RegistryChange::KohaNewItemPlace { code: name(code)? }
        }
        RegistryChange::Contact {
            branch,
            contact,
            read,
        } => RegistryChange::Contact {
            branch,
            read,
            contact: BranchContact {
                address: field(contact.address)?,
                phone: field(contact.phone)?,
                email: field(contact.email)?,
                url: field(contact.url)?,
            },
        },
        RegistryChange::WorkNetwork { branch, network } => RegistryChange::WorkNetwork {
            branch,
            network: WorkNetwork::parse(network.as_deref().unwrap_or_default())
                .map_err(|_| RegistryRefusal::BadNetwork)?
                .map(|network| network.to_string()),
        },
        RegistryChange::RequestsMail { branch, email } => RegistryChange::RequestsMail {
            branch,
            email: crate::circulation_settings::text_value(
                TextFormat::Email,
                email.as_deref().unwrap_or_default(),
            )
            .map(|email| Some(email).filter(|email| !email.is_empty()))
            .ok_or(RegistryRefusal::BadRequestsMail)?,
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
            read: None,
        }) else {
            panic!("a valid contact")
        };
        assert_eq!(contact.address.as_deref(), Some("Rua A, 1"));
        assert_eq!(contact.phone, None);
        assert_eq!(contact.url.as_deref(), Some("https://biblioteca.example"));
    }

    #[test]
    fn an_address_for_requests_is_one_address_or_none() {
        let email = |typed: &str| {
            let change = checked(RegistryChange::RequestsMail {
                branch: BranchId(1),
                email: Some(typed.to_owned()),
            })?;
            match change {
                RegistryChange::RequestsMail { email, .. } => Ok(email),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            email(" pedidos@example.org "),
            Ok(Some("pedidos@example.org".to_owned()))
        );
        assert_eq!(email(" "), Ok(None));
        assert_eq!(
            email("a@example.org, b@example.org"),
            Err(RegistryRefusal::BadRequestsMail)
        );
    }

    #[test]
    fn a_network_is_written_one_way_checked_or_removed() {
        let network = |typed: Option<&str>| {
            checked(RegistryChange::WorkNetwork {
                branch: BranchId(1),
                network: typed.map(str::to_owned),
            })
        };
        let kept = |text: Option<&str>| {
            Ok(RegistryChange::WorkNetwork {
                branch: BranchId(1),
                network: text.map(str::to_owned),
            })
        };
        assert_eq!(network(Some(" 10.0.1.* ")), kept(Some("10.0.1.0/24")));
        assert_eq!(network(Some("  ")), kept(None));
        assert_eq!(network(None), kept(None));
        assert_eq!(network(Some("desk 1")), Err(RegistryRefusal::BadNetwork));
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
