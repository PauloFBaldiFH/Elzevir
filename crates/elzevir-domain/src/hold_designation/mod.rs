// SPDX-License-Identifier: GPL-3.0-or-later
//! Which branch pulls the Item of each hold of a title (docs/adr/0033-which-branch-pulls-a-hold.md;
//! docs/specs/circulation/holds-to-pull.md, items 11 to 15).
//!
//! In a network the copies of a title stand at several branches, and only one of them should
//! go to the shelf for a hold. [`designate`] answers for the whole title at once, so no Item
//! counts for two holds. The answer never stops a desk: any branch that reads an Item fills
//! the first hold it can, and the title is asked again.

use std::collections::BTreeSet;

use crate::catalog::{BranchId, InstanceId};
use crate::rule_branch::ItemPlaces;

/// A hold in the queue, with what the choice of the branch reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingHold {
    /// The patron's branch.
    pub patron: BranchId,
    /// Where the patron picks it up.
    pub pickup: BranchId,
    /// The one Item it asks for, as an index in the Items given; `None` for any.
    pub item: Option<usize>,
    /// The branch designated by the last answer.
    pub designated: Option<BranchId>,
}

/// The branches of the network, as the choice reads them today.
#[derive(Debug, Clone, Copy)]
pub struct Branches<'a> {
    /// The order in which they are asked. One that is missing comes last.
    pub order: &'a [BranchId],
    /// Those left out today for being closed; empty when the network does not leave them out.
    pub left_out: &'a BTreeSet<BranchId>,
}

/// What chose the branch, for the list to say why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The hold asks for that Item.
    AskedItem,
    /// It was designated before and still has a copy that serves: somebody may be at the
    /// shelf.
    Kept,
    /// The patron picks it up there.
    Pickup,
    /// A copy of the pickup branch stands there, and so goes home.
    GoesHome,
    /// It comes first in the order of the network.
    Order,
}

/// `order` shuffled for `title`: always the same for a title, so that asking again changes
/// nothing, and spread among the titles, so that the work is too.
///
/// Koha: `RandomizeHoldsQueueWeight`, which draws another order each time.
#[must_use]
pub fn shuffled_for(order: &[BranchId], title: InstanceId) -> Vec<BranchId> {
    let mut shuffled = order.to_vec();
    shuffled.sort_by_key(|branch| {
        // The finalizer of SplitMix64, of the two numbers together.
        let mut mixed = title
            .0
            .cast_unsigned()
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(branch.0.cast_unsigned());
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31), *branch)
    });
    shuffled
}

impl Reason {
    const ALL: [Self; 5] = [
        Self::AskedItem,
        Self::Kept,
        Self::Pickup,
        Self::GoesHome,
        Self::Order,
    ];

    /// The name it is kept by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AskedItem => "asked_item",
            Self::Kept => "kept",
            Self::Pickup => "pickup",
            Self::GoesHome => "goes_home",
            Self::Order => "order",
        }
    }

    /// The one of a name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// The branch that pulls for a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Designation {
    /// The branch.
    pub branch: BranchId,
    /// The Item counted for the hold, as an index in the Items given. The list names it
    /// first; any other copy of the branch that serves does as well.
    pub item: usize,
    /// What chose the branch.
    pub reason: Reason,
}

/// Why no branch pulls for a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undesignated {
    /// No copy on a shelf serves it.
    NoCopy,
    /// Every branch with a copy that serves is closed today.
    Closed,
    /// The copies that serve it go to the holds before it.
    Taken,
}

impl Undesignated {
    /// The name it is kept by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoCopy => "no_copy",
            Self::Closed => "closed",
            Self::Taken => "taken",
        }
    }
}

/// The kept name of what chose a branch, or of why there is none.
#[must_use]
pub fn reason_from_name(name: &str) -> Option<&'static str> {
    let none = [
        Undesignated::NoCopy,
        Undesignated::Closed,
        Undesignated::Taken,
    ];
    Reason::from_name(name).map(Reason::name).or_else(|| {
        none.into_iter()
            .map(Undesignated::name)
            .find(|one| *one == name)
    })
}

/// The branch that pulls for each hold, in the order given: the queue of one title, with the
/// Items on the shelf and whether an Item serves a hold (its rules, and the limits of
/// transfer to the pickup branch), both by their indexes.
///
/// The holds that ask for one Item take it first, when enough copies are left for the holds
/// before them. The others go in queue order: the branch designated before, the pickup
/// branch, a branch where a copy of the pickup branch stands, and the others in the order of
/// the network. A designation is kept only while keeping it leaves nobody without a copy who
/// would have one.
///
/// Koha: `C4::HoldsQueue::MapItemsToHoldRequests`, without `LocalHoldsPriority` and the
/// matrix of costs. Koha keeps nothing between two answers, and asks for a copy that belongs
/// to the pickup branch before the others that are already there.
#[must_use]
pub fn designate(
    holds: &[WaitingHold],
    items: &[ItemPlaces],
    serves: impl Fn(usize, usize) -> bool,
    branches: Branches<'_>,
) -> Vec<Result<Designation, Undesignated>> {
    let shelf = Shelf {
        items,
        serves: &serves,
        branches,
    };
    let anew = shelf.answer(holds, false);
    let kept = shelf.answer(holds, true);
    let nobody_loses = anew
        .iter()
        .zip(&kept)
        .all(|(anew, kept)| anew.is_none() || kept.is_some());
    let chosen = if nobody_loses { kept } else { anew };
    holds
        .iter()
        .enumerate()
        .zip(chosen)
        .map(|(hold, chosen)| chosen.ok_or_else(|| shelf.why_none(hold)))
        .collect()
}

/// The Items of the title and what decides among them.
struct Shelf<'a, S> {
    items: &'a [ItemPlaces],
    serves: &'a S,
    branches: Branches<'a>,
}

impl<S: Fn(usize, usize) -> bool> Shelf<'_, S> {
    /// The Items that serve `hold` today, by index, the ones in `taken` left out.
    fn free<'t>(
        &'t self,
        (n, hold): (usize, &'t WaitingHold),
        taken: &'t BTreeSet<usize>,
    ) -> impl Iterator<Item = (usize, ItemPlaces)> + 't {
        self.items
            .iter()
            .copied()
            .enumerate()
            .filter(move |(index, item)| {
                hold.item.is_none_or(|asked| asked == *index)
                    && !taken.contains(index)
                    && !self.branches.left_out.contains(&item.holding)
                    && (self.serves)(n, *index)
            })
    }

    /// One answer for the queue; with `keeping`, the branches designated before come first.
    fn answer(&self, holds: &[WaitingHold], keeping: bool) -> Vec<Option<Designation>> {
        let mut taken = BTreeSet::new();
        let mut chosen = vec![None; holds.len()];
        self.asked_items(holds, &mut chosen, &mut taken);
        let any = || holds.iter().enumerate().filter(|(_, h)| h.item.is_none());
        if keeping {
            for (n, hold) in any() {
                let kept = hold.designated.and_then(|branch| {
                    self.best_at((n, hold), &taken, branch)
                        .map(|item| designation(branch, item, Reason::Kept))
                });
                settle(&mut chosen, &mut taken, n, kept);
            }
        }
        for (n, hold) in any() {
            if chosen.get(n).is_some_and(Option::is_none) {
                let found = self.first_branch((n, hold), &taken);
                settle(&mut chosen, &mut taken, n, found);
            }
        }
        chosen
    }

    /// The holds that ask for one Item, each when a copy is left for every hold before it.
    fn asked_items(
        &self,
        holds: &[WaitingHold],
        chosen: &mut [Option<Designation>],
        taken: &mut BTreeSet<usize>,
    ) {
        let on_shelf = |item: &&ItemPlaces| !self.branches.left_out.contains(&item.holding);
        let mut left = self.items.iter().filter(on_shelf).count();
        for (n, hold) in holds.iter().enumerate() {
            if left == 0 {
                return;
            }
            if hold.item.is_none() {
                left -= 1;
                continue;
            }
            let found = self
                .free((n, hold), taken)
                .next()
                .map(|(item, places)| designation(places.holding, item, Reason::AskedItem));
            if found.is_some() {
                left -= 1;
            }
            settle(chosen, taken, n, found);
        }
    }

    /// The copy at `branch` that `hold` takes: one of the patron's branch, which goes home
    /// with the patron, or one of the pickup branch, or the first.
    fn best_at(
        &self,
        (n, hold): (usize, &WaitingHold),
        taken: &BTreeSet<usize>,
        branch: BranchId,
    ) -> Option<usize> {
        self.free((n, hold), taken)
            .filter(|(_, item)| item.holding == branch)
            .min_by_key(|(index, item)| {
                let rank = if item.home == hold.patron {
                    0
                } else if item.home == hold.pickup {
                    1
                } else {
                    2
                };
                (rank, *index)
            })
            .map(|(index, _)| index)
    }

    /// The branch of a hold that has none: ADR 0033, item 3, steps 2 to 4.
    fn first_branch(
        &self,
        (n, hold): (usize, &WaitingHold),
        taken: &BTreeSet<usize>,
    ) -> Option<Designation> {
        if let Some(item) = self.best_at((n, hold), taken, hold.pickup) {
            return Some(designation(hold.pickup, item, Reason::Pickup));
        }
        let first = |home: bool| {
            self.free((n, hold), taken)
                .filter(|(_, item)| !home || item.home == hold.pickup)
                .min_by_key(|(index, item)| (self.place(item.holding), *index))
        };
        let (reason, (item, places)) = first(true)
            .map(|found| (Reason::GoesHome, found))
            .or_else(|| first(false).map(|found| (Reason::Order, found)))?;
        Some(designation(places.holding, item, reason))
    }

    /// The place of a branch in the order; the ones missing come after all, by their number.
    fn place(&self, branch: BranchId) -> (usize, i64) {
        let order = self.branches.order;
        let place = order.iter().position(|one| *one == branch);
        (place.unwrap_or(order.len()), branch.0)
    }

    /// Why `hold` has no branch.
    fn why_none(&self, (n, hold): (usize, &WaitingHold)) -> Undesignated {
        let mut serve = self
            .items
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                hold.item.is_none_or(|asked| asked == *index) && (self.serves)(n, *index)
            })
            .peekable();
        if serve.peek().is_none() {
            Undesignated::NoCopy
        } else if serve.all(|(_, item)| self.branches.left_out.contains(&item.holding)) {
            Undesignated::Closed
        } else {
            Undesignated::Taken
        }
    }
}

const fn designation(branch: BranchId, item: usize, reason: Reason) -> Designation {
    Designation {
        branch,
        item,
        reason,
    }
}

/// Writes the answer of the hold `n`, whose Item no other hold may count.
fn settle(
    chosen: &mut [Option<Designation>],
    taken: &mut BTreeSet<usize>,
    n: usize,
    found: Option<Designation>,
) {
    if let (Some(place), Some(found)) = (chosen.get_mut(n), found) {
        taken.insert(found.item);
        *place = Some(found);
    }
}

#[cfg(test)]
mod tests;
