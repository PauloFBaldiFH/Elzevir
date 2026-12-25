// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is kept once it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2b).

use serde::{Deserialize, Serialize};

use crate::catalog::{BranchId, SublocationId};
use crate::desk_status::DeskMoment;

/// The Items a rule is about, by where they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceHad {
    /// Every Item of the branch; the other rules of the branch at this moment do not count
    /// (Koha: `_ALL_`).
    Any,
    /// The Items without a location (Koha: `_BLANK_`).
    Nowhere,
    /// The Items of this location.
    At(SublocationId),
}

/// Where a rule sends them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceGiven {
    /// They have no location any more (Koha: `_BLANK_`).
    Nowhere,
    /// They go back to their own location (Koha: `_PERM_`).
    Own,
    /// This location, which is now their own.
    At(SublocationId),
    /// This location in passing: they keep their own to go back to (Koha: the locations
    /// `CART` and `PROC`).
    Passing(SublocationId),
}

impl PlaceGiven {
    /// The location it names.
    #[must_use]
    pub const fn place(self) -> Option<SublocationId> {
        match self {
            Self::At(place) | Self::Passing(place) => Some(place),
            Self::Nowhere | Self::Own => None,
        }
    }
}

/// What the desk of one branch does with the location of its Items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfRule {
    /// When.
    pub moment: DeskMoment,
    /// The home branch of the Items: a location belongs to a branch.
    pub branch: BranchId,
    /// Which Items.
    pub from: PlaceHad,
    /// Where they go.
    pub to: PlaceGiven,
}

/// Where an Item is, and which location is its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// In its own location, or without one.
    Own(Option<SublocationId>),
    /// In a location it only passes through.
    Passing {
        /// Where it is.
        at: SublocationId,
        /// Its own location, or none.
        own: Option<SublocationId>,
    },
}

impl Standing {
    /// Where it is.
    #[must_use]
    pub const fn at(self) -> Option<SublocationId> {
        match self {
            Self::Own(place) => place,
            Self::Passing { at, .. } => Some(at),
        }
    }

    /// Its own location.
    #[must_use]
    pub const fn own(self) -> Option<SublocationId> {
        match self {
            Self::Own(place) => place,
            Self::Passing { own, .. } => own,
        }
    }
}

/// The location the desk changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShelfMove {
    /// Where the Item was.
    pub from: Option<SublocationId>,
    /// Where it goes.
    pub to: Option<SublocationId>,
}

/// Where an Item of `branch` stands after it passes the desk at `moment`. A lent Item leaves
/// the location it passes through; the rules are still read by the location it was in. A
/// rule for every Item counts alone, and a rule that gives that location changes nothing
/// more.
///
/// Koha: `Koha::Item::location_update_trigger`, and `C4::Circulation::AddIssue`
/// (`CartToShelf`).
#[must_use]
pub fn after_the_desk(
    rules: &[ShelfRule],
    moment: DeskMoment,
    branch: BranchId,
    standing: Standing,
) -> Standing {
    let start = match moment {
        DeskMoment::CheckIn => standing,
        DeskMoment::CheckOut => Standing::Own(standing.own()),
    };
    let had = standing.at().map_or(PlaceHad::Nowhere, PlaceHad::At);
    let of = |from: PlaceHad| {
        rules
            .iter()
            .find(|rule| rule.moment == moment && rule.branch == branch && rule.from == from)
    };
    let Some(rule) = of(PlaceHad::Any).or_else(|| of(had)) else {
        return start;
    };
    let given = match rule.to {
        PlaceGiven::Nowhere => Standing::Own(None),
        PlaceGiven::Own => Standing::Own(start.own()),
        PlaceGiven::At(place) => Standing::Own(Some(place)),
        PlaceGiven::Passing(at) => Standing::Passing {
            at,
            own: start.own(),
        },
    };
    if given.at() == standing.at() {
        start
    } else {
        given
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: BranchId = BranchId(1);
    const STACKS: SublocationId = SublocationId(1);
    const CART: SublocationId = SublocationId(2);
    const NEW: SublocationId = SublocationId(3);

    const fn rule(moment: DeskMoment, from: PlaceHad, to: PlaceGiven) -> ShelfRule {
        ShelfRule {
            moment,
            branch: HOME,
            from,
            to,
        }
    }

    #[test]
    fn an_item_passes_through_the_cart_and_goes_back_when_it_is_lent() {
        let rules = [rule(
            DeskMoment::CheckIn,
            PlaceHad::Any,
            PlaceGiven::Passing(CART),
        )];
        let on_cart = Standing::Passing {
            at: CART,
            own: Some(STACKS),
        };
        let after = |moment, standing| after_the_desk(&rules, moment, HOME, standing);
        let shelved = Standing::Own(Some(STACKS));
        assert_eq!(after(DeskMoment::CheckIn, shelved), on_cart);
        // Returned again, it is still on the cart, and still belongs to the stacks.
        assert_eq!(after(DeskMoment::CheckIn, on_cart), on_cart);
        assert_eq!(after(DeskMoment::CheckOut, on_cart), shelved);
        // Another branch has its own rules.
        assert_eq!(
            after_the_desk(&rules, DeskMoment::CheckIn, BranchId(2), shelved),
            shelved
        );
    }

    /// The rules of a loan are read by the location the Item was in, not by its own.
    #[test]
    fn a_lent_item_follows_the_rule_of_where_it_was() {
        let on_cart = Standing::Passing {
            at: CART,
            own: Some(STACKS),
        };
        let shelved = Standing::Own(Some(STACKS));
        for (from, to, expected) in [
            (
                PlaceHad::At(CART),
                PlaceGiven::At(NEW),
                Standing::Own(Some(NEW)),
            ),
            (PlaceHad::At(STACKS), PlaceGiven::At(NEW), shelved),
            (PlaceHad::Any, PlaceGiven::Passing(CART), shelved),
        ] {
            let rules = [rule(DeskMoment::CheckOut, from, to)];
            assert_eq!(
                after_the_desk(&rules, DeskMoment::CheckOut, HOME, on_cart),
                expected
            );
        }
    }

    #[test]
    fn a_rule_for_every_item_counts_alone() {
        let rules = [
            rule(DeskMoment::CheckIn, PlaceHad::At(NEW), PlaceGiven::Nowhere),
            rule(DeskMoment::CheckIn, PlaceHad::Any, PlaceGiven::At(STACKS)),
        ];
        let after =
            |place| after_the_desk(&rules, DeskMoment::CheckIn, HOME, Standing::Own(place)).at();
        assert_eq!(after(Some(NEW)), Some(STACKS));
        assert_eq!(after(None), Some(STACKS));
    }

    #[test]
    fn an_item_moved_for_good_forgets_the_location_it_had() {
        let on_cart = Standing::Passing {
            at: CART,
            own: Some(STACKS),
        };
        for (to, expected) in [
            (PlaceGiven::At(NEW), Standing::Own(Some(NEW))),
            (PlaceGiven::Nowhere, Standing::Own(None)),
            (PlaceGiven::Own, Standing::Own(Some(STACKS))),
        ] {
            let rules = [rule(DeskMoment::CheckIn, PlaceHad::At(CART), to)];
            assert_eq!(
                after_the_desk(&rules, DeskMoment::CheckIn, HOME, on_cart),
                expected
            );
        }
    }
}
