// SPDX-License-Identifier: GPL-3.0-or-later
//! The groups of branches of a network (docs/specs/operations/branch-groups.md).

use elzevir_domain::catalog::BranchId;
use serde::{Deserialize, Serialize};

/// Characters the name of a group may have.
pub const MAX_NAME_CHARS: usize = 100;

/// Identifies a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BranchGroupId(pub i64);

/// What a group is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one purpose of the group, chosen apart from the others"
)]
pub struct GroupContent {
    /// Its name, no other group's.
    pub name: String,
    /// Whether its branches share holds.
    pub holds: bool,
    /// Whether an Item of one stays where it is returned in another.
    pub returns: bool,
    /// Whether the public may look for titles in it.
    pub public_search: bool,
    /// Whether the staff may.
    pub staff_search: bool,
    /// Whether who works at one sees the patrons of all.
    pub patrons_seen: bool,
    /// Whether who works at one changes the Items of all, and of no other branch.
    pub items_changed: bool,
    /// Its branches.
    pub branches: Vec<BranchId>,
}

/// A group on record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredGroup {
    /// Which.
    pub id: BranchGroupId,
    /// What it is.
    pub content: GroupContent,
}

/// A change to the groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BranchGroupChange {
    /// A new group.
    Create(GroupContent),
    /// Another content for a group.
    Update {
        /// Which.
        group: BranchGroupId,
        /// What it becomes.
        content: GroupContent,
    },
    /// The group ends; its branches stay as they are.
    Delete(BranchGroupId),
}

impl BranchGroupChange {
    /// The branches the change names.
    #[must_use]
    pub fn branches(&self) -> &[BranchId] {
        match self {
            Self::Create(content) | Self::Update { content, .. } => &content.branches,
            Self::Delete(_) => &[],
        }
    }
}

/// Why a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchGroupRefusal {
    /// The name is empty, too long or has control characters.
    #[error("the name of the group is empty or too long")]
    BadName,
    /// Another group has the name.
    #[error("another group is called {0}")]
    NameTaken(String),
    /// No branch was chosen.
    #[error("the group has no branch")]
    NoBranch,
    /// A branch is not registered.
    #[error("the group names a branch that is not registered")]
    UnknownBranch,
    /// The group is not there any more.
    #[error("the group is not on record")]
    UnknownGroup,
}

impl BranchGroupRefusal {
    /// The Fluent key of the refusal.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::BadName => "branch-groups-error-name",
            Self::NameTaken(_) => "branch-groups-error-taken",
            Self::NoBranch => "branch-groups-error-no-branch",
            Self::UnknownBranch => "branch-groups-error-branch",
            Self::UnknownGroup => "branch-groups-error-gone",
        }
    }
}

/// The content as it is stored: the name without spaces around it, each branch once.
///
/// # Errors
///
/// [`BranchGroupRefusal::BadName`] or [`BranchGroupRefusal::NoBranch`].
pub fn checked(content: &GroupContent) -> Result<GroupContent, BranchGroupRefusal> {
    let name = content.name.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(BranchGroupRefusal::BadName);
    }
    let mut branches = content.branches.clone();
    branches.sort_unstable();
    branches.dedup();
    if branches.is_empty() {
        return Err(BranchGroupRefusal::NoBranch);
    }
    Ok(GroupContent {
        name: name.to_owned(),
        branches,
        ..*content
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(name: &str, branches: &[i64]) -> GroupContent {
        GroupContent {
            name: name.to_owned(),
            holds: true,
            returns: false,
            public_search: true,
            staff_search: false,
            patrons_seen: false,
            items_changed: false,
            branches: branches.iter().copied().map(BranchId).collect(),
        }
    }

    #[test]
    fn a_group_has_a_name_and_each_branch_once() {
        assert_eq!(
            checked(&content("  Downtown ", &[2, 1, 2])),
            Ok(content("Downtown", &[1, 2]))
        );
        let long = "a".repeat(MAX_NAME_CHARS + 1);
        for name in ["", "  ", "a\nb", long.as_str()] {
            assert_eq!(
                checked(&content(name, &[1])),
                Err(BranchGroupRefusal::BadName)
            );
        }
        assert_eq!(
            checked(&content("Downtown", &[])),
            Err(BranchGroupRefusal::NoBranch)
        );
    }
}
