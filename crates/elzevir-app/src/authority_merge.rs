// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging two agents or two subjects of the same class (docs/specs/catalog/
//! authority-merge.md, items 1 to 12): the links of the one removed move to the one kept,
//! and its heading becomes a variant form of the one kept.

use elzevir_domain::catalog::{AgentId, SubjectId};
use serde::{Deserialize, Serialize};

use crate::authority_unlink::LinkedAuthority;

/// The two authorities of a merge, of one class: `from` is removed, `into` is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergedPair {
    /// Two agents (`bf:Agent`).
    Agents {
        /// The agent removed.
        from: AgentId,
        /// The agent kept.
        into: AgentId,
    },
    /// Two subjects.
    Subjects {
        /// The subject removed.
        from: SubjectId,
        /// The subject kept.
        into: SubjectId,
    },
}

impl MergedPair {
    /// The authority removed.
    #[must_use]
    pub const fn from(self) -> LinkedAuthority {
        match self {
            Self::Agents { from, .. } => LinkedAuthority::Agent(from),
            Self::Subjects { from, .. } => LinkedAuthority::Subject(from),
        }
    }

    /// The authority kept.
    #[must_use]
    pub const fn into(self) -> LinkedAuthority {
        match self {
            Self::Agents { into, .. } => LinkedAuthority::Agent(into),
            Self::Subjects { into, .. } => LinkedAuthority::Subject(into),
        }
    }
}

/// `catalog.merge_authorities`: merges `pair.from` into `pair.into` if both are still at
/// the versions the screen read (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityMerge {
    /// The authorities.
    pub pair: MergedPair,
    /// The `row_version` of the one removed, as read.
    pub from_version: i64,
    /// The `row_version` of the one kept, as read.
    pub into_version: i64,
}
