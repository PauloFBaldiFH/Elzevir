// SPDX-License-Identifier: GPL-3.0-or-later
//! The part a request for any edition shares with Koha's hold groups: how it counts in the
//! limits, and which hold an Item answers once one of the request is set aside. The answers
//! were recorded on the oracle by `tools/koha-parity/hold_groups.pl`
//! (docs/specs/circulation/any-edition.md).

use std::collections::BTreeMap;

use elzevir_data::RuleKind;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::hold::{
    CurrentHold, Found, HoldId, HoldItem, HoldPatron, HoldRequestFacts, HoldShelf, HoldTarget,
    QueueState, QueuedHold, RequestId, ShelvedItem, check_hold, hold_for_item,
};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use elzevir_domain::rule_branch::HoldRules;
use jiff::civil::Date;

const RECORDED: &str = include_str!("data/koha-hold-groups-oracle.tsv");
const HOME: BranchId = BranchId(1);
const BOOK: PolicyId = PolicyId(1);

fn recorded() -> BTreeMap<(&'static str, &'static str), &'static str> {
    RECORDED
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (case, rest) = line.split_once('\t')?;
            let (step, answer) = rest.split_once('\t')?;
            Some(((case, step), answer))
        })
        .collect()
}

fn item(id: i64) -> HoldItem {
    HoldItem {
        id: ItemId(id),
        home: HOME,
        holding: HOME,
        policy: BOOK,
    }
}

fn rule(kind: RuleKind, value: &str) -> CirculationRule {
    CirculationRule {
        scope: RuleScopeKey {
            branch: None,
            category: None,
            policy: None,
        },
        kind,
        value: value.to_owned(),
    }
}

/// Whether a patron with two holds, of one request or not, may hold a third title where the
/// limit is two.
fn third_title(limited: RuleKind, request: Option<RequestId>) -> &'static str {
    let today = Date::constant(2026, 12, 24);
    let mut rules: Vec<CirculationRule> = [
        RuleKind::Reservesallowed,
        RuleKind::HoldsPerRecord,
        RuleKind::HoldsPerDay,
        RuleKind::MaxHolds,
    ]
    .into_iter()
    .map(|kind| rule(kind, if kind == limited { "2" } else { "" }))
    .collect();
    rules.push(rule(RuleKind::Onshelfholds, "1"));
    let holds = [1, 2].map(|instance| CurrentHold {
        instance: InstanceId(instance),
        item: None,
        policy: None,
        home: None,
        placed_on: today,
        request,
    });
    let patron = HoldPatron {
        branch: HOME,
        rules_of: HoldRules::Patron,
        apart: elzevir_domain::hold::HoldsApart::No,
        category: PatronCategoryId(1),
        expired: false,
        suspended: false,
        balance: Money(0),
    };
    let facts = HoldRequestFacts {
        rules: &rules,
        patron: &patron,
        holds: &holds,
        instance: InstanceId(3),
        items: &[ShelvedItem {
            item: item(3),
            shelf: HoldShelf::OnShelf,
            kept_damaged: false,
        }],
        branches: &[HOME],
        network: elzevir_domain::branch_group::BranchNetwork::default(),
        today,
        placer: HoldPlacer::Staff,
        already_lent: false,
        younger_than: None,
        closed: &[],
    };
    match check_hold(
        &facts,
        HoldTarget::Record,
        HOME,
        &CirculationPolicy::koha_defaults().hold(HoldPlacer::Staff),
    ) {
        Ok(()) => "OK",
        Err(refusal) => refusal.code(),
    }
}

#[test]
fn a_request_counts_as_one_hold_in_each_limit_as_a_group_does_in_koha() {
    let recorded = recorded();
    for (name, kind) in [
        ("reservesallowed", RuleKind::Reservesallowed),
        ("max_holds", RuleKind::MaxHolds),
        ("holds_per_day", RuleKind::HoldsPerDay),
    ] {
        for (which, request) in [("separate", None), ("group", Some(RequestId(1)))] {
            let case = format!("{name} {which}");
            let koha = recorded[&("limit", case.as_str())];
            assert_eq!(third_title(kind, request), koha, "{case}");
        }
    }
}

/// The hold the Item of one title answers: that of the group, first in the queue unless it
/// `ended`, or the one after it.
fn answered(found: Option<Found>, other_set_aside: bool, ended: bool) -> &'static str {
    let hold = |id: i64, priority: u32, state: QueueState| QueuedHold {
        id: HoldId(id),
        patron_branch: HOME,
        rules_of: HoldRules::Patron,
        pickup: HOME,
        priority,
        state,
        item: found.filter(|_| id == 1).map(|_| ItemId(1)),
    };
    let mut queue = Vec::new();
    if !ended {
        let position = u32::from(found.is_none());
        let state = QueueState::of(found, QueueState::Queued, other_set_aside);
        queue.push(hold(1, position, state));
    }
    queue.push(hold(2, 2, QueueState::Queued));
    match hold_for_item(
        &[],
        &elzevir_domain::branch_group::BranchNetwork::default(),
        &queue,
        &item(1),
        false,
    )
    .map(|answer| answer.hold().0)
    {
        Some(1) => "group",
        Some(_) => "other",
        None => "none",
    }
}

#[test]
fn an_item_answers_a_request_until_another_of_its_holds_is_set_aside() {
    let recorded = recorded();
    let waiting = Some(Found::Waiting);
    // What each title's hold of the group is after each step, as the recording lists them.
    for (step, first, second) in [
        ("queued", (None, false, false), (None, false, false)),
        ("set aside", (waiting, false, false), (None, true, false)),
        (
            "back to the queue",
            (None, false, false),
            (None, false, false),
        ),
        (
            "set aside and cancelled",
            (None, false, true),
            (None, false, false),
        ),
        (
            "lent the Item set aside",
            (None, false, true),
            (None, false, true),
        ),
        (
            "lent the other title",
            (None, false, true),
            (None, false, true),
        ),
        (
            "lent with none set aside",
            (None, false, true),
            (None, false, true),
        ),
    ] {
        for (title, (found, other, ended)) in [("first", first), ("second", second)] {
            let case = format!("Item of the {title} title answers");
            let koha = recorded[&(step, case.as_str())];
            assert_eq!(answered(found, other, ended), koha, "{step}: {case}");
        }
    }
}
