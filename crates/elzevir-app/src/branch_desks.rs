// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks inside a branch (docs/specs/circulation/branch-desks.md).

use elzevir_domain::catalog::BranchId;
use serde::{Deserialize, Serialize};

/// Characters the name of a desk may have (Koha: `desks.desk_name`).
pub const MAX_NAME_CHARS: usize = 100;

/// Identifies one desk of a branch. Elsewhere "the desk" is the branch where somebody works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BranchDeskId(pub i64);

/// A desk on record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchDesk {
    /// Which.
    pub id: BranchDeskId,
    /// Its branch.
    pub branch: BranchId,
    /// Its name, no other desk's of the branch.
    pub name: String,
    /// How many holds wait there to be picked up.
    pub waiting: u64,
}

/// A change to the desks (branch-desks.md, items 1 to 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BranchDeskChange {
    /// A new desk.
    Create {
        /// Of which branch.
        branch: BranchId,
        /// Its name.
        name: String,
    },
    /// Another name for a desk.
    Rename {
        /// Which.
        desk: BranchDeskId,
        /// What it is called from now on.
        name: String,
    },
    /// The desk ends; the holds that wait there go on waiting at the branch.
    Delete(BranchDeskId),
}

/// What a change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BranchDeskChanged {
    /// Which desk.
    pub desk: BranchDeskId,
    /// Of which branch.
    pub branch: BranchId,
    /// How many holds were left waiting without a desk.
    pub left_without: u64,
}

/// Why a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchDeskRefusal {
    /// The name is empty, too long or has control characters.
    #[error("the name of the desk is empty or too long")]
    BadName,
    /// Another desk of the branch has the name.
    #[error("another desk of the branch is called {0}")]
    NameTaken(String),
    /// The branch is not registered.
    #[error("the branch is not registered")]
    UnknownBranch,
    /// The desk is not there any more.
    #[error("the desk is not on record")]
    UnknownDesk,
}

impl BranchDeskRefusal {
    /// The Fluent key of the refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::BadName => "branch-desks-error-name",
            Self::NameTaken(_) => "branch-desks-error-taken",
            Self::UnknownBranch => "branch-desks-error-branch",
            Self::UnknownDesk => "branch-desks-error-gone",
        }
    }
}

/// The name as it is stored, without spaces around it.
///
/// # Errors
///
/// [`BranchDeskRefusal::BadName`].
pub fn checked_name(name: &str) -> Result<&str, BranchDeskRefusal> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(BranchDeskRefusal::BadName);
    }
    Ok(name)
}

/// Whether two names are the same to who reads them (item 1).
#[must_use]
pub fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desk_has_a_name() {
        assert_eq!(checked_name("  Ground floor "), Ok("Ground floor"));
        let longest = "é".repeat(MAX_NAME_CHARS);
        assert_eq!(checked_name(&longest), Ok(longest.as_str()));
        let long = "a".repeat(MAX_NAME_CHARS + 1);
        for name in ["", "  ", "a\nb", long.as_str()] {
            assert_eq!(checked_name(name), Err(BranchDeskRefusal::BadName));
        }
        assert!(same_name("TÉRREO", "Térreo"));
        assert!(!same_name("Terreo", "Térreo"));
    }
}
