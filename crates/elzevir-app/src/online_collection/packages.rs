// SPDX-License-Identifier: GPL-3.0-or-later
//! The packages of titles the library subscribes to
//! (docs/specs/acquisitions/electronic-resources.md, section 5).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::access::Audience;
use super::agreements::{AgreementId, has_words, named};
use super::platforms::PlatformId;
use super::{BadText, MAX_NAME_CHARS, MAX_TEXT_CHARS, PAGE_SIZE, TextField, text};
use crate::authority_duplicates::folded;
use crate::vendors::VendorId;

/// Most agreements a package is under.
pub const MAX_AGREEMENTS: usize = 20;

/// A package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PackageId(pub i64);

named! {
    /// What is in a package (item 18).
    ///
    /// Koha: `erm_eholdings_packages.content_type`, from `ERM_PACKAGE_CONTENT_TYPE`.
    PackageContent {
        /// Journals.
        #[default]
        Journals = "journals",
        /// Books.
        Books = "books",
        /// Journals and books.
        Both = "both",
        /// A database.
        Database = "database",
        /// Something else.
        Other = "other",
    }
}

named! {
    /// Whether the library took a package whole (item 18).
    ///
    /// Koha: `erm_eholdings_packages.package_type`, from `ERM_PACKAGE_TYPE`.
    PackageChoice {
        /// Whole.
        #[default]
        Whole = "whole",
        /// Title by title.
        TitleByTitle = "title_by_title",
    }
}

/// What the library says of a package (item 18).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageDetails {
    /// Its name.
    pub name: String,
    /// The platform it is read on.
    pub platform: Option<PlatformId>,
    /// The vendor.
    pub vendor: Option<VendorId>,
    /// The agreements it is under; `None` leaves them as they are, for who may not see them.
    pub agreements: Option<Vec<AgreementId>>,
    /// What is in it.
    pub content: PackageContent,
    /// Whether it was taken whole.
    pub choice: PackageChoice,
    /// A note for the staff.
    pub note: String,
    /// Whether the library has it.
    pub in_use: bool,
    /// Whom it is for (item 39).
    #[serde(default)]
    pub audience: Audience,
    /// Whether its titles without a record show in the public search (item 71).
    #[serde(default)]
    pub shows_loose: bool,
}

impl PackageDetails {
    /// The details as stored: the texts trimmed.
    ///
    /// # Errors
    /// The first [`PackageRefusal`] found, in the order of the form.
    pub fn checked(&self) -> Result<Self, PackageRefusal> {
        let name = text(TextField::Name, MAX_NAME_CHARS, &self.name)?;
        if name.is_empty() {
            return Err(PackageRefusal::NoName);
        }
        if matches!(&self.audience, Audience::Some(list) if list.is_nobody()) {
            return Err(PackageRefusal::ForNobody);
        }
        if let Some(agreements) = &self.agreements {
            let once: HashSet<&AgreementId> = agreements.iter().collect();
            if once.len() != agreements.len() {
                return Err(PackageRefusal::AgreementTwice);
            }
            if agreements.len() > MAX_AGREEMENTS {
                return Err(PackageRefusal::TooManyAgreements);
            }
        }
        Ok(Self {
            name,
            note: text(TextField::Note, MAX_TEXT_CHARS, &self.note)?,
            ..self.clone()
        })
    }
}

/// A change of the packages (item 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackageCommand {
    /// A new one.
    Add(PackageDetails),
    /// Everything about one, again.
    Change {
        /// Which.
        id: PackageId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: PackageDetails,
    },
    /// Deletes one.
    Delete {
        /// Which.
        id: PackageId,
        /// The version the person read.
        row_version: i64,
    },
}

impl PackageCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "online.add_package",
            Self::Change { .. } => "online.change_package",
            Self::Delete { .. } => "online.delete_package",
        }
    }
}

/// Why a package was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackageRefusal {
    /// It has a list of titles, so it is not deleted (item 34).
    #[error("it has {0} titles")]
    HasTitles(u64),
    /// There is no such package.
    #[error("no such package")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// It has no name.
    #[error("a package needs a name")]
    NoName,
    /// A text is not taken.
    #[error(transparent)]
    Text(#[from] BadText),
    /// Another package of the platform has the name.
    #[error("the package {0:?} of the same platform has this name")]
    Repeated(String),
    /// The platform is not there.
    #[error("no such platform")]
    UnknownPlatform,
    /// The platform is out of use, and the package was not on it before.
    #[error("the platform {0:?} is out of use")]
    PlatformOutOfUse(String),
    /// The vendor is not there.
    #[error("no such vendor")]
    UnknownVendor,
    /// An agreement is not there.
    #[error("no such agreement")]
    UnknownAgreement,
    /// An agreement is named twice.
    #[error("an agreement is named twice")]
    AgreementTwice,
    /// It names more agreements than [`MAX_AGREEMENTS`].
    #[error("a package is under at most {MAX_AGREEMENTS} agreements")]
    TooManyAgreements,
    /// It is not for everybody, and nobody was named (item 39).
    #[error("a package for some needs to say for whom")]
    ForNobody,
    /// A category or a branch it is for is not there.
    #[error("no such category or branch")]
    UnknownAudience,
    /// Who changes it may not say which agreements it is under (item 19).
    #[error("not permitted to say the agreements of a package")]
    AgreementsDenied,
}

/// A package as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Which.
    pub id: PackageId,
    /// What the library says of it; its agreements are always said here.
    pub details: PackageDetails,
    /// The name of its platform.
    pub platform_name: Option<String>,
    /// The name of its vendor.
    pub vendor_name: Option<String>,
    /// The version, for a change.
    pub row_version: i64,
}

/// What a person asks of the list of packages (item 20).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageQuery {
    /// Words of the name, of the platform, or of the vendor.
    pub words: String,
    /// Only those of this platform.
    pub platform: Option<PlatformId>,
    /// Only those with this in them.
    pub content: Option<PackageContent>,
    /// Only those under this agreement.
    pub agreement: Option<AgreementId>,
    /// Where the page starts.
    pub offset: usize,
}

/// A page of the list of packages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackagePage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub packages: Vec<Package>,
}

/// The page that `query` asks for of `packages`: those in use first, then by name.
#[must_use]
pub fn page_of(mut packages: Vec<Package>, query: &PackageQuery) -> PackagePage {
    packages.retain(|one| {
        let details = &one.details;
        let under = |agreement: AgreementId| {
            let agreements = details.agreements.as_deref().unwrap_or_default();
            agreements.contains(&agreement)
        };
        query
            .platform
            .is_none_or(|platform| details.platform == Some(platform))
            && query
                .content
                .is_none_or(|content| details.content == content)
            && query.agreement.is_none_or(under)
            && has_words(
                &query.words,
                &[
                    &details.name,
                    one.platform_name.as_deref().unwrap_or_default(),
                    one.vendor_name.as_deref().unwrap_or_default(),
                ],
            )
    });
    packages.sort_by_cached_key(|one| (!one.details.in_use, folded(&one.details.name), one.id));
    PackagePage {
        total: packages.len(),
        packages: packages
            .into_iter()
            .skip(query.offset)
            .take(PAGE_SIZE)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online_collection::access::AudienceList;

    fn package(id: i64, name: &str, details: PackageDetails) -> Package {
        Package {
            id: PackageId(id),
            details: PackageDetails {
                name: name.to_owned(),
                ..details
            },
            platform_name: Some("Plataforma".to_owned()),
            vendor_name: None,
            row_version: 1,
        }
    }

    #[test]
    fn a_package_needs_a_name_and_names_an_agreement_once() {
        let details = PackageDetails {
            name: " Pacote ".to_owned(),
            agreements: Some(vec![AgreementId(1), AgreementId(2)]),
            ..PackageDetails::default()
        };
        assert_eq!(details.checked().unwrap().name, "Pacote");
        let twice = PackageDetails {
            agreements: Some(vec![AgreementId(1); 2]),
            ..details
        };
        assert_eq!(twice.checked(), Err(PackageRefusal::AgreementTwice));
        assert_eq!(
            PackageDetails::default().checked(),
            Err(PackageRefusal::NoName)
        );
        let for_nobody = PackageDetails {
            name: "Pacote".to_owned(),
            audience: Audience::Some(AudienceList::default()),
            ..PackageDetails::default()
        };
        assert_eq!(for_nobody.checked(), Err(PackageRefusal::ForNobody));
    }

    #[test]
    fn those_in_use_come_first_and_the_filters_add_up() {
        let used = PackageDetails {
            in_use: true,
            agreements: Some(vec![AgreementId(7)]),
            ..PackageDetails::default()
        };
        let books = PackageDetails {
            content: PackageContent::Books,
            ..PackageDetails::default()
        };
        let all = vec![
            package(1, "Antigo", books),
            package(2, "Zoologia", used.clone()),
            package(3, "Botânica", used),
        ];
        let ask = |query: PackageQuery| {
            let page = page_of(all.clone(), &query);
            page.packages.iter().map(|one| one.id.0).collect::<Vec<_>>()
        };
        assert_eq!(ask(PackageQuery::default()), [3, 2, 1]);
        assert_eq!(
            ask(PackageQuery {
                words: "botanica plataforma".to_owned(),
                agreement: Some(AgreementId(7)),
                ..PackageQuery::default()
            }),
            [3]
        );
        assert_eq!(
            ask(PackageQuery {
                content: Some(PackageContent::Books),
                ..PackageQuery::default()
            }),
            [1]
        );
    }
}
