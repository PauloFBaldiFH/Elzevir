// SPDX-License-Identifier: GPL-3.0-or-later
//! What the groups of branches decide in holds and returns, against the answers of Koha that
//! `tools/koha-parity/library_groups.pl` recorded (docs/specs/operations/branch-groups.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_data::RuleKind;
use elzevir_domain::branch_group::{BranchGroup, BranchNetwork, share_returns};
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::checkin::{ReturnPolicy, return_branch};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::hold::{
    HoldId, HoldItem, HoldPatron, HoldsApart, QueueState, QueuedHold, hold_for_item,
    holdable_ignoring_counts, pickup_locations, serves_from_shelf,
};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::rule_branch::HoldRules;

const BRANCHES: [BranchId; 4] = [BranchId(1), BranchId(2), BranchId(3), BranchId(4)];

fn branch(letter: &str) -> BranchId {
    BRANCHES["abcd".find(letter).unwrap()]
}

/// The groups Koha was given, as the switch flattens them: each tree is one group, with the
/// purposes of its root.
fn groups(name: &str) -> Vec<BranchGroup> {
    let group = |letters: &str, holds, returns| BranchGroup {
        holds,
        returns,
        branches: letters
            .split("")
            .filter(|l| !l.is_empty())
            .map(branch)
            .collect(),
    };
    match name {
        "none" => vec![],
        "pair" => vec![group("ab", true, true)],
        "without_purpose" => vec![group("ab", false, false)],
        "only_float" => vec![group("ab", false, true)],
        "subgroup" => vec![group("abc", true, true)],
        "purpose_of_subgroup" => vec![group("abc", false, false)],
        "in_two_groups" => vec![group("ab", true, true), group("bc", true, true)],
        "alone" => vec![group("a", true, true)],
        _ => panic!("unknown grouping {name}"),
    }
}

fn rule(kind: RuleKind, value: &str) -> CirculationRule {
    CirculationRule {
        kind,
        scope: RuleScopeKey {
            branch: None,
            category: None,
            policy: None,
        },
        value: value.to_owned(),
    }
}

/// What Elzevir answers to one line of the recording.
fn answer(question: &str, network: &BranchNetwork<'_>, line: &[&str]) -> String {
    let [value, home, patron_of, pickup] = line else {
        panic!("a line of the recording: {line:?}")
    };
    let home = branch(home);
    let other = branch(patron_of);
    let kind = if *value == "from_local_hold_group" {
        RuleKind::Holdallowed
    } else {
        RuleKind::HoldFulfillmentPolicy
    };
    let rules = [rule(kind, value), rule(RuleKind::Reservesallowed, "")];
    let item = HoldItem {
        id: ItemId(1),
        policy: PolicyId(1),
        home,
        holding: home,
    };
    let patron = HoldPatron {
        branch: other,
        rules_of: HoldRules::ItemHome,
        apart: HoldsApart::No,
        category: PatronCategoryId(1),
        expired: false,
        suspended: false,
        balance: Money(0),
    };
    let hold = |pickup| QueuedHold {
        id: HoldId(1),
        priority: 1,
        item: None,
        pickup,
        patron_branch: other,
        state: QueueState::Queued,
        rules_of: HoldRules::ItemHome,
    };
    let yes = |holds: bool| if holds { "yes" } else { "no" }.to_owned();
    let refused = if kind == RuleKind::Holdallowed {
        "branchNotInHoldGroup"
    } else {
        "pickupNotInHoldGroup"
    };
    let ok = |holds: bool| if holds { "OK" } else { refused }.to_owned();
    match question {
        "hold" => ok(holdable_ignoring_counts(&rules, network, &patron, &item)),
        "listed" => {
            yes(pickup_locations(&rules, &patron, &item, network, &BRANCHES)
                .contains(&branch(pickup)))
        }
        "pickup" => ok(match *value {
            "from_local_hold_group" => network.share_holds(home, other),
            "holdgroup" => network.share_holds(home, branch(pickup)),
            _ => network.share_holds(other, branch(pickup)),
        }),
        "fills" => {
            yes(hold_for_item(&rules, network, &[hold(branch(pickup))], &item, false).is_some())
        }
        "queue" => yes(serves_from_shelf(
            &rules,
            network,
            &hold(branch(pickup)),
            &item,
        )),
        "return" => {
            let policy =
                ReturnPolicy::from_rule(Some(value), share_returns(network.groups, home, other));
            let to = return_branch(policy, other, home, home);
            if to == other {
                "-".to_owned()
            } else {
                ["a", "b", "c", "d"][BRANCHES.iter().position(|b| *b == to).unwrap()].to_owned()
            }
        }
        _ => panic!("unknown question {question}"),
    }
}

#[test]
fn the_groups_decide_as_in_koha() {
    let recording = include_str!("data/koha-library-groups-oracle.tsv");
    let mut read = 0;
    for line in recording.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let groups = groups(fields[1]);
        let network = BranchNetwork {
            limits: &[],
            groups: &groups,
        };
        assert_eq!(
            answer(fields[0], &network, &fields[2..6]),
            fields[6],
            "{line}"
        );
        read += 1;
    }
    assert_eq!(read, 4800);
}
