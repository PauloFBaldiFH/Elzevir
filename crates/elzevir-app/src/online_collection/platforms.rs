// SPDX-License-Identifier: GPL-3.0-or-later
//! The platforms where the titles are read
//! (docs/specs/acquisitions/electronic-resources.md, section 4).

use serde::{Deserialize, Serialize};

use super::agreements::has_words;
use super::{BadText, MAX_ADDRESS_CHARS, MAX_NOTE_CHARS, PAGE_SIZE, TextField, is_address, text};
use crate::authority_duplicates::folded;
use crate::vendors::VendorId;

/// Most characters of the name of a platform, and of the one patrons read.
pub const MAX_PLATFORM_NAME: usize = 200;

/// A platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PlatformId(pub i64);

/// What the library says of a platform (item 16).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformDetails {
    /// Its name.
    pub name: String,
    /// The name patrons read; empty when it is the same.
    pub public_name: String,
    /// Its address.
    pub address: String,
    /// The vendor.
    pub vendor: Option<VendorId>,
    /// Whether its links go through the proxy of the institution.
    pub needs_proxy: bool,
    /// A note for the staff.
    pub note: String,
    /// Whether it is offered for a new package.
    pub in_use: bool,
}

impl PlatformDetails {
    /// The details as stored: the texts trimmed.
    ///
    /// # Errors
    /// The first [`PlatformRefusal`] found, in the order of the form.
    pub fn checked(&self) -> Result<Self, PlatformRefusal> {
        let name = text(TextField::Name, MAX_PLATFORM_NAME, &self.name)?;
        if name.is_empty() {
            return Err(PlatformRefusal::NoName);
        }
        let address = text(TextField::Address, MAX_ADDRESS_CHARS, &self.address)?;
        if !is_address(&address) {
            return Err(PlatformRefusal::Address);
        }
        Ok(Self {
            name,
            public_name: text(TextField::PublicName, MAX_PLATFORM_NAME, &self.public_name)?,
            address,
            note: text(TextField::Note, MAX_NOTE_CHARS, &self.note)?,
            ..self.clone()
        })
    }
}

/// A change of the platforms (item 17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlatformCommand {
    /// A new one.
    Add(PlatformDetails),
    /// Everything about one, again.
    Change {
        /// Which.
        id: PlatformId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: PlatformDetails,
    },
    /// Deletes one.
    Delete {
        /// Which.
        id: PlatformId,
        /// The version the person read.
        row_version: i64,
    },
}

impl PlatformCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "online.add_platform",
            Self::Change { .. } => "online.change_platform",
            Self::Delete { .. } => "online.delete_platform",
        }
    }
}

/// Why a platform was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformRefusal {
    /// There is no such platform.
    #[error("no such platform")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// It has no name.
    #[error("a platform needs a name")]
    NoName,
    /// A text is not taken.
    #[error(transparent)]
    Text(#[from] BadText),
    /// It has no address, or one that is not of the web.
    #[error("the address is not one of the web")]
    Address,
    /// Another platform has the name.
    #[error("the platform {0:?} has this name")]
    Repeated(String),
    /// The vendor is not there.
    #[error("no such vendor")]
    UnknownVendor,
    /// Packages are on it.
    #[error("{0} packages are on it")]
    HasPackages(u64),
    /// Its usage is kept (item 52).
    #[error("the usage of {0} months is kept")]
    HasUsage(u64),
}

/// A platform as the pages show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    /// Which.
    pub id: PlatformId,
    /// What the library says of it.
    pub details: PlatformDetails,
    /// How many packages are on it.
    pub packages: u64,
    /// The version, for a change.
    pub row_version: i64,
}

/// A page of the list of platforms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformPage {
    /// How many there are in all.
    pub total: usize,
    /// Those of the page.
    pub platforms: Vec<Platform>,
}

/// The page at `offset` of the platforms that match `asked`: those in use first, then by
/// name.
#[must_use]
pub fn page_of(mut platforms: Vec<Platform>, asked: &str, offset: usize) -> PlatformPage {
    platforms.retain(|one| {
        let details = &one.details;
        has_words(
            asked,
            &[&details.name, &details.public_name, &details.address],
        )
    });
    platforms.sort_by_cached_key(|one| (!one.details.in_use, folded(&one.details.name), one.id));
    PlatformPage {
        total: platforms.len(),
        platforms: platforms.into_iter().skip(offset).take(PAGE_SIZE).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_platform_needs_a_name_and_an_address_of_the_web() {
        let details = |name: &str, address: &str| PlatformDetails {
            name: name.to_owned(),
            address: address.to_owned(),
            ..PlatformDetails::default()
        };
        let kept = details(" Plataforma ", " https://plataforma.example/ ")
            .checked()
            .unwrap();
        assert_eq!(kept.name, "Plataforma");
        assert_eq!(kept.address, "https://plataforma.example/");
        assert_eq!(
            details("", "https://a.example").checked(),
            Err(PlatformRefusal::NoName)
        );
        for odd in ["", "plataforma", "javascript:alert(1)"] {
            assert_eq!(
                details("A", odd).checked(),
                Err(PlatformRefusal::Address),
                "{odd:?}"
            );
        }
    }
}
