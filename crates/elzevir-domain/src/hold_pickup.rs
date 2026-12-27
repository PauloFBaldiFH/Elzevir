// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron moving their own hold to another pickup branch: in which states the library
//! lets them, and which branches serve (docs/specs/opac/patron-account.md, item 25b;
//! evolution item W2-26).

use crate::branch_group::BranchNetwork;
use crate::catalog::BranchId;
use crate::circulation_rules::CirculationRule;
use crate::hold::{Found, HoldItem, HoldPatron, may_travel, pickup_locations};

/// Where a hold stands, as `OPACAllowUserToChangeBranch` tells holds apart. A hold waiting
/// for its patron is none of these: its Item is already on the hold shelf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovableStatus {
    /// `pending`: in the queue, not suspended.
    Pending,
    /// `intransit`: its Item is on the way to the pickup branch.
    InTransit,
    /// `suspended`: in the queue, suspended.
    Suspended,
}

impl MovableStatus {
    /// Every status, in the order Koha's preference lists them.
    pub const ALL: [Self; 3] = [Self::Pending, Self::InTransit, Self::Suspended];

    /// The status for Koha's name; `const` so the registry's default resolves at compile
    /// time.
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        match value.as_bytes() {
            b"pending" => Some(Self::Pending),
            b"intransit" => Some(Self::InTransit),
            b"suspended" => Some(Self::Suspended),
            _ => None,
        }
    }

    /// Koha's name of the status.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InTransit => "intransit",
            Self::Suspended => "suspended",
        }
    }

    /// The status of a hold, or `None` when it already waits for its patron.
    #[must_use]
    pub const fn of(found: Option<Found>, suspended: bool) -> Option<Self> {
        match (found, suspended) {
            (Some(Found::Waiting), _) => None,
            (Some(Found::InTransit), _) => Some(Self::InTransit),
            (None, true) => Some(Self::Suspended),
            (None, false) => Some(Self::Pending),
        }
    }

    const fn bit(self) -> u8 {
        match self {
            Self::Pending => 1,
            Self::InTransit => 2,
            Self::Suspended => 4,
        }
    }
}

/// The statuses in which the patron may move a hold: a set, so that the settings stay
/// `Copy` and a status is never listed twice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MovableStatuses(u8);

impl MovableStatuses {
    /// No status: Koha's default, only the desk moves a hold.
    pub const NONE: Self = Self(0);

    /// The set with `status` added.
    #[must_use]
    pub const fn with(self, status: MovableStatus) -> Self {
        Self(self.0 | status.bit())
    }

    /// Whether `status` is in the set.
    #[must_use]
    pub const fn contains(self, status: MovableStatus) -> bool {
        self.0 & status.bit() != 0
    }

    /// Whether the patron may move a hold that stands at `found`, suspended or not.
    ///
    /// Koha: `Koha::Hold::can_update_pickup_location_opac`
    #[must_use]
    pub const fn lets(self, found: Option<Found>, suspended: bool) -> bool {
        match MovableStatus::of(found, suspended) {
            Some(status) => self.contains(status),
            None => false,
        }
    }

    /// The statuses of the set, in Koha's order.
    pub fn iter(self) -> impl Iterator<Item = MovableStatus> {
        MovableStatus::ALL
            .into_iter()
            .filter(move |status| self.contains(*status))
    }

    /// The set of Koha's `names`, one each; a name Koha does not know is left out.
    #[must_use]
    pub const fn from_names(names: &[&str]) -> Self {
        let mut set = Self::NONE;
        let mut rest = names;
        while let [name, others @ ..] = rest {
            if let Some(status) = MovableStatus::from_koha(name) {
                set = set.with(status);
            }
            rest = others;
        }
        set
    }

    /// The set for Koha's text, names joined by commas; a name Koha does not know is left
    /// out.
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        value
            .split(',')
            .filter_map(MovableStatus::from_koha)
            .fold(Self::NONE, Self::with)
    }
}

/// The branches where the hold may be picked up, in the order of `branches`: those where at
/// least one of `items` may be picked up by the patron and may travel to from where it is.
/// `items` is the Item of the hold, or every Item of the record for a hold on the next one.
///
/// Koha: `Koha::Hold::is_pickup_location_valid`, `Koha::Item::pickup_locations`,
/// `Koha::Biblio::pickup_locations`
#[must_use]
pub fn serving_branches(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    patron: &HoldPatron,
    items: &[HoldItem],
    branches: &[BranchId],
) -> Vec<BranchId> {
    let offered: Vec<(&HoldItem, Vec<BranchId>)> = items
        .iter()
        .map(|item| {
            (
                item,
                pickup_locations(rules, patron, item, network, branches),
            )
        })
        .collect();
    branches
        .iter()
        .copied()
        .filter(|branch| {
            offered.iter().any(|(item, pickups)| {
                pickups.contains(branch)
                    && may_travel(network.limits, item.policy, item.holding, *branch)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{ItemId, Money, PolicyId};
    use crate::circulation_rules::RuleScopeKey;
    use crate::hold::HoldsApart;
    use crate::hold::TransferLimit;
    use crate::patron::PatronCategoryId;
    use crate::rule_branch::HoldRules;
    use elzevir_data::RuleKind;

    /// Koha: `t/db_dependent/Koha/Hold.t`, `can_update_pickup_location_opac() tests`.
    #[test]
    fn a_hold_moves_only_in_the_statuses_of_the_choice() {
        let transit = Some(Found::InTransit);
        let waiting = Some(Found::Waiting);
        let none = MovableStatuses::from_koha("");
        assert_eq!(none, MovableStatuses::NONE);
        let all = MovableStatuses::from_koha("pending,intransit,suspended");
        for (found, suspended) in [(None, false), (None, true), (transit, false)] {
            assert!(!none.lets(found, suspended));
            assert!(all.lets(found, suspended));
        }
        assert!(!all.lets(waiting, false));
        let pending = MovableStatuses::from_koha("pending");
        assert!(pending.lets(None, false));
        assert!(!pending.lets(None, true));
        assert!(!pending.lets(transit, false));
        assert!(MovableStatuses::from_koha("suspended").lets(None, true));
        assert!(MovableStatuses::from_koha("intransit").lets(transit, false));
    }

    #[test]
    fn kohas_names_are_read_back_and_others_left_out() {
        let set = MovableStatuses::from_koha("suspended,processing,pending,pending");
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [MovableStatus::Pending, MovableStatus::Suspended]
        );
        for status in MovableStatus::ALL {
            assert_eq!(MovableStatus::from_koha(status.koha_name()), Some(status));
        }
    }

    const CENTRAL: BranchId = BranchId(1);
    const NORTH: BranchId = BranchId(2);
    const SOUTH: BranchId = BranchId(3);
    const ALL: [BranchId; 3] = [CENTRAL, NORTH, SOUTH];

    const PATRON: HoldPatron = HoldPatron {
        expired: false,
        branch: CENTRAL,
        rules_of: HoldRules::Patron,
        apart: HoldsApart::No,
        category: PatronCategoryId(1),
        suspended: false,
        balance: Money(0),
    };

    const fn item(id: i64, holding: BranchId) -> HoldItem {
        HoldItem {
            id: ItemId(id),
            home: holding,
            holding,
            policy: PolicyId(1),
        }
    }

    #[test]
    fn a_branch_serves_when_one_of_the_items_may_travel_there() {
        let limits = [TransferLimit {
            policy: PolicyId(1),
            from: CENTRAL,
            to: SOUTH,
        }];
        let central = item(1, CENTRAL);
        let north = item(2, NORTH);
        assert_eq!(
            serving_branches(
                &[],
                &BranchNetwork::limited(&limits),
                &PATRON,
                &[central],
                &ALL
            ),
            [CENTRAL, NORTH]
        );
        assert_eq!(
            serving_branches(
                &[],
                &BranchNetwork::limited(&limits),
                &PATRON,
                &[central, north],
                &ALL
            ),
            ALL
        );
        assert_eq!(
            serving_branches(&[], &BranchNetwork::limited(&limits), &PATRON, &[], &ALL),
            []
        );
    }

    #[test]
    fn the_rule_that_keeps_items_at_home_leaves_only_that_branch() {
        let rules = [CirculationRule {
            scope: RuleScopeKey::default(),
            kind: RuleKind::HoldFulfillmentPolicy,
            value: "homebranch".to_owned(),
        }];
        assert_eq!(
            serving_branches(
                &rules,
                &BranchNetwork::default(),
                &PATRON,
                &[item(1, NORTH)],
                &ALL
            ),
            [NORTH]
        );
    }
}
