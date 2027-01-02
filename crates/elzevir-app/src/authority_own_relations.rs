// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related authorities the library writes
//! (docs/specs/catalog/authorities.md, items 118 to 124).

use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::SubjectKind;
use serde::{Deserialize, Serialize};

use crate::authority_unlink::LinkedAuthority;

/// Most relations the library writes of one authority (item 118).
pub const MAX_OWN_RELATIONS: usize = 200;
/// Most authorities offered for one name (item 119).
pub const MAX_NAMED: usize = 50;

/// What another authority is to this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnRelation {
    /// What the other is.
    pub relation: AuthorityRelation,
    /// The other.
    pub other: LinkedAuthority,
}

/// An authority with its heading, which the log keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadedAuthority {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its heading as read.
    pub heading: String,
}

/// `catalog.relate_authorities`, or `catalog.unrelate_authorities` when it removes: one
/// relation of two authorities (items 119 to 121).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityRelating {
    /// The authority whose page it is.
    pub one: HeadedAuthority,
    /// The `row_version` the page read.
    pub version: i64,
    /// What the other is to it.
    pub relation: AuthorityRelation,
    /// The other.
    pub other: HeadedAuthority,
    /// Whether the relation goes instead of coming.
    pub remove: bool,
}

/// A relation as the page of an authority shows it (item 118).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownRelation {
    /// What the other is to this one.
    pub relation: AuthorityRelation,
    /// The other.
    pub other: HeadedAuthority,
    /// Whether the library wrote it; a record came with the others.
    pub own: bool,
}

/// An authority that has the name asked for (item 119).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedAuthority {
    /// The authority, with its heading.
    pub named: HeadedAuthority,
    /// Its class.
    pub kind: SubjectKind,
    /// The thesaurus of a subject.
    pub thesaurus: Option<String>,
}
