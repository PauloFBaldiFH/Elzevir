// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works that name an agent or a subject, as its Works dialog lists them
//! (docs/specs/catalog/authorities.md, items 28 to 32).

use elzevir_domain::catalog::HubId;

use crate::authority_unlink::{UnlinkingKind, UnlinkingWork};

/// How many Works the dialog lists at most; the catalog search shows the rest (item 30).
pub const MAX_SHOWN_WORKS: usize = 50;

/// An authority and the Works that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityWorks {
    /// Its class and kind.
    pub kind: UnlinkingKind,
    /// Its heading.
    pub heading: String,
    /// How many Works name it, shown or not.
    pub total: usize,
    /// Up to [`MAX_SHOWN_WORKS`] of them, by title as the listing sorts titles.
    pub works: Vec<AuthorityWork>,
}

/// A Work that names the authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityWork {
    /// Its title, how it names the authority and how many records it has.
    pub work: UnlinkingWork,
    /// The publication date of its first Instance that has one, as catalogued.
    pub date: Option<String>,
    /// The Hub whose family it belongs to, with the Hub's title.
    pub hub: Option<(HubId, String)>,
}
