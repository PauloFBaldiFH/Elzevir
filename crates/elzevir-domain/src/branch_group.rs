// SPDX-License-Identifier: GPL-3.0-or-later
//! Groups of branches: which branches of the library act as one in holds and in returns
//! (docs/specs/operations/branch-groups.md).

use crate::catalog::BranchId;
use crate::hold::TransferLimit;

/// A set of branches and what they share.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchGroup {
    /// They share holds: the rules that ask for a group read it.
    pub holds: bool,
    /// They share returns: an Item of one stays where it is returned in another, when the
    /// rule of returns says so.
    pub returns: bool,
    /// The branches.
    pub branches: Vec<BranchId>,
}

impl BranchGroup {
    fn joins(&self, one: BranchId, other: BranchId) -> bool {
        self.branches.contains(&one) && self.branches.contains(&other)
    }
}

/// What joins and what separates the branches when an Item moves among them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BranchNetwork<'a> {
    /// The pairs of branches the Items may not travel between.
    pub limits: &'a [TransferLimit],
    /// The groups.
    pub groups: &'a [BranchGroup],
}

impl<'a> BranchNetwork<'a> {
    /// A network with these limits and no group.
    #[must_use]
    pub const fn limited(limits: &'a [TransferLimit]) -> Self {
        Self {
            limits,
            groups: &[],
        }
    }

    /// Whether the two branches share holds; a branch always does with itself.
    ///
    /// Koha: `Koha::Library::validate_hold_sibling`
    #[must_use]
    pub fn share_holds(&self, one: BranchId, other: BranchId) -> bool {
        one == other
            || self
                .groups
                .iter()
                .any(|group| group.holds && group.joins(one, other))
    }

    /// The branches of `branches`, in their order, that are in a group that shares holds with
    /// `branch`. A branch in no such group gets none, not even itself.
    ///
    /// Koha: `Koha::Library::get_hold_libraries`
    #[must_use]
    pub fn hold_group_of(&self, branch: BranchId, branches: &[BranchId]) -> Vec<BranchId> {
        branches
            .iter()
            .copied()
            .filter(|other| {
                self.groups
                    .iter()
                    .any(|group| group.holds && group.joins(branch, *other))
            })
            .collect()
    }
}

/// Whether an Item of `home` returned at `desk` stays there because the two share returns.
///
/// Koha: `Koha::Library::validate_float_sibling`
#[must_use]
pub fn share_returns(groups: &[BranchGroup], home: BranchId, desk: BranchId) -> bool {
    home == desk
        || groups
            .iter()
            .any(|group| group.returns && group.joins(home, desk))
}
