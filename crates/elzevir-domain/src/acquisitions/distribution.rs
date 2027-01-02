// SPDX-License-Identifier: GPL-3.0-or-later
//! How the copies of an order line are shared out among the branches of a network
//! (docs/specs/acquisitions/orders.md, item 18a): how many go to each, which are still to
//! be decided, and what remains to come once some arrive. Koha says it only in the Items
//! of the order, one block for each copy.

use serde::{Deserialize, Serialize};

use crate::catalog::BranchId;

/// The copies of a line that go to one branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchCopies {
    /// The branch.
    pub branch: BranchId,
    /// How many copies.
    pub copies: u16,
}

/// Why the copies are not shared out as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum DistributionRefusal {
    /// More copies go to the branches than there are.
    #[error("{shared} copies go to the branches and there are {copies}")]
    TooMany {
        /// The copies the branches would get.
        shared: u16,
        /// The copies there are.
        copies: u16,
    },
    /// A branch is named twice.
    #[error("branch {} is named twice", .0.0)]
    Repeated(BranchId),
}

/// The copies of a line shared out among branches: each branch once, each with a copy or
/// more. Copies beyond the sum are still to be decided.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Distribution(Vec<BranchCopies>);

impl Distribution {
    /// `shares` of `copies` copies; a branch with none is left out.
    ///
    /// # Errors
    /// [`DistributionRefusal`]: a branch twice, or more copies than there are, which is
    /// also what a line with fewer copies than branches meets.
    pub fn new(shares: &[BranchCopies], copies: u16) -> Result<Self, DistributionRefusal> {
        let mut kept: Vec<BranchCopies> = Vec::new();
        for share in shares.iter().filter(|share| share.copies > 0) {
            if kept.iter().any(|other| other.branch == share.branch) {
                return Err(DistributionRefusal::Repeated(share.branch));
            }
            kept.push(*share);
        }
        let given = total(&kept);
        if given > copies {
            return Err(DistributionRefusal::TooMany {
                shared: given,
                copies,
            });
        }
        Ok(Self(kept))
    }

    /// One copy, of `branch`.
    #[must_use]
    pub fn of_one(branch: BranchId) -> Self {
        Self(vec![BranchCopies { branch, copies: 1 }])
    }

    /// The branches and their copies, in the order given.
    #[must_use]
    pub fn shares(&self) -> &[BranchCopies] {
        &self.0
    }

    /// How many copies have a branch.
    #[must_use]
    pub fn shared(&self) -> u16 {
        total(&self.0)
    }

    /// Whether no copy has a branch.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What is still to come of `left` copies once `came` arrived: each branch owes what
    /// it got, copies of no branch of the plan take the place of the undecided ones, and
    /// when these are not enough the last branches lose theirs.
    #[must_use]
    pub fn after(&self, came: &Self, left: u16) -> Self {
        let mut room = left;
        let mut kept = Vec::with_capacity(self.0.len());
        for share in &self.0 {
            let owed = share.copies.saturating_sub(came.of(share.branch)).min(room);
            room -= owed;
            if owed > 0 {
                kept.push(BranchCopies {
                    copies: owed,
                    ..*share
                });
            }
        }
        Self(kept)
    }

    /// Both together: what a receipt undone gives back to the line it was split from.
    #[must_use]
    pub fn with(&self, other: &Self) -> Self {
        let mut all = self.0.clone();
        for share in &other.0 {
            match all.iter_mut().find(|kept| kept.branch == share.branch) {
                Some(kept) => kept.copies = kept.copies.saturating_add(share.copies),
                None => all.push(*share),
            }
        }
        Self(all)
    }

    /// The branches of the first `copies` copies, for copies that came without saying of
    /// which branch.
    #[must_use]
    pub fn first(&self, copies: u16) -> Self {
        self.after(&Self::default(), copies)
    }

    /// Whether `made` copies, already in their branches, fit in the plan of `copies`
    /// copies: what a branch has beyond its share fits only among the undecided ones.
    #[must_use]
    pub fn holds(&self, made: &Self, copies: u16) -> bool {
        let beyond = made.0.iter().fold(0_u16, |sum, share| {
            sum.saturating_add(share.copies.saturating_sub(self.of(share.branch)))
        });
        beyond <= copies.saturating_sub(self.shared())
    }

    /// How many go to `branch`.
    #[must_use]
    pub fn of(&self, branch: BranchId) -> u16 {
        self.0
            .iter()
            .find(|share| share.branch == branch)
            .map_or(0, |share| share.copies)
    }
}

/// The sum of the copies.
fn total(shares: &[BranchCopies]) -> u16 {
    shares
        .iter()
        .fold(0, |sum: u16, share| sum.saturating_add(share.copies))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn shares(list: &[(i64, u16)]) -> Vec<BranchCopies> {
        list.iter()
            .map(|&(branch, copies)| BranchCopies {
                branch: BranchId(branch),
                copies,
            })
            .collect()
    }

    fn plan(list: &[(i64, u16)], copies: u16) -> Distribution {
        Distribution::new(&shares(list), copies).unwrap()
    }

    #[test]
    fn a_line_with_fewer_copies_than_branches_is_refused() {
        assert_eq!(
            Distribution::new(&shares(&[(1, 1), (2, 1), (3, 1)]), 2),
            Err(DistributionRefusal::TooMany {
                shared: 3,
                copies: 2
            })
        );
        assert_eq!(
            Distribution::new(&shares(&[(1, 1), (1, 2)]), 9),
            Err(DistributionRefusal::Repeated(BranchId(1)))
        );
        let some = plan(&[(1, 0), (2, 2)], 5);
        assert_eq!(some.shares(), shares(&[(2, 2)]));
        assert_eq!(some.shared(), 2);
    }

    #[test]
    fn a_part_that_arrives_leaves_the_rest_to_come() {
        let ordered = plan(&[(1, 2), (2, 2), (3, 1)], 5);
        let came = plan(&[(1, 1), (3, 1)], 2);
        assert_eq!(ordered.after(&came, 3), plan(&[(1, 1), (2, 2)], 3));
        assert_eq!(ordered.after(&came, 3).with(&came).shared(), 5);
        // Two copies went to a branch out of the plan: the last ones lose theirs.
        let elsewhere = plan(&[(9, 2)], 2);
        assert_eq!(ordered.after(&elsewhere, 3), plan(&[(1, 2), (2, 1)], 3));
        assert_eq!(ordered.first(3), plan(&[(1, 2), (2, 1)], 3));
    }

    #[test]
    fn what_was_made_must_fit_in_the_plan() {
        let made = plan(&[(1, 2)], 2);
        assert!(plan(&[(1, 2), (2, 1)], 3).holds(&made, 3));
        assert!(!plan(&[(1, 1), (2, 2)], 3).holds(&made, 3));
        assert!(plan(&[(1, 1)], 3).holds(&made, 3));
        assert!(Distribution::default().holds(&made, 2));
    }

    proptest! {
        #[test]
        fn what_is_to_come_never_passes_what_is_left(
            ordered in proptest::collection::btree_map(1_i64..6, 0_u16..9, 0..5),
            came in proptest::collection::btree_map(1_i64..6, 0_u16..9, 0..5),
            left in 0_u16..30,
        ) {
            let of = |map: std::collections::BTreeMap<i64, u16>| {
                plan(&map.into_iter().collect::<Vec<_>>(), u16::MAX)
            };
            let (ordered, came) = (of(ordered), of(came));
            let rest = ordered.after(&came, left);
            prop_assert!(rest.shared() <= left);
            for share in rest.shares() {
                prop_assert!(share.copies <= ordered.of(share.branch));
            }
        }
    }
}
