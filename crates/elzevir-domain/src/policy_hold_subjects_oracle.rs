// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library leaves out of holds against Koha's own code, recorded by
//! `tools/koha-parity/hold_subjects.pl` (docs/specs/circulation/holds.md, item 6a), with each
//! value of `AllowHoldsOnDamagedItems` and `AllowHoldsOnPatronsPossessions` saved in the
//! institution row.

use elzevir_data::RuleKind;

use super::*;
use crate::catalog::{BranchId, InstanceId, ItemId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::hold::HoldsApart;
use crate::hold::{
    CurrentHold, HoldItem, HoldPatron, HoldRefusal, HoldRequestFacts, HoldShelf, HoldTarget,
    ShelvedItem, check_hold, kept_from_holds,
};
use crate::patron::PatronCategoryId;
use crate::rule_branch::HoldRules;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-hold-subjects-oracle.tsv");

const HERE: BranchId = BranchId(1);

fn shelved(item: i64, shelf: HoldShelf, kept_damaged: bool) -> ShelvedItem {
    ShelvedItem {
        item: HoldItem {
            id: ItemId(item),
            home: HERE,
            holding: HERE,
            policy: PolicyId(1),
        },
        shelf,
        kept_damaged,
    }
}

/// Koha: `CanBookBeReserved`, `CanItemBeReserved` and `CheckReserves`.
#[test]
fn a_damaged_item_and_a_title_on_loan_are_held_as_in_koha() {
    let rules = [
        (RuleKind::Reservesallowed, "5"),
        (RuleKind::HoldsPerRecord, "5"),
        (RuleKind::Onshelfholds, "1"),
    ]
    .map(|(kind, value)| CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    });
    let patron = HoldPatron {
        expired: false,
        branch: HERE,
        rules_of: HoldRules::Patron,
        apart: HoldsApart::No,
        category: PatronCategoryId(1),
        suspended: false,
        balance: Money(0),
    };
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 32);
    for fields in lines {
        let [
            on_damaged,
            on_own,
            damaged,
            lent,
            held,
            record,
            item,
            offered,
            fills,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            holds_on_damaged_items: Some(on_damaged == "1"),
            holds_on_own_loans: Some(on_own == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let on_damaged = policy.holds_on_damaged_items().value;
        let kept = kept_from_holds(0, &[], damaged == "1", on_damaged);
        assert_eq!(!kept, fills == "1", "{fields:?}");
        assert_eq!(!kept, offered == "1", "{fields:?}");
        let other = if lent == "1" {
            HoldShelf::Out
        } else {
            HoldShelf::OnShelf
        };
        let items = [
            shelved(1, HoldShelf::OnShelf, kept),
            shelved(2, other, false),
        ];
        let holds = if held == "1" {
            vec![CurrentHold {
                instance: InstanceId(1),
                item: Some(ItemId(1)),
                policy: Some(PolicyId(1)),
                home: None,
                placed_on: jiff::civil::date(2026, 12, 21),
                request: None,
            }]
        } else {
            Vec::new()
        };
        let facts = HoldRequestFacts {
            rules: &rules,
            patron: &patron,
            holds: &holds,
            instance: InstanceId(1),
            items: &items,
            branches: &[HERE],
            network: crate::branch_group::BranchNetwork::default(),
            today: jiff::civil::date(2026, 12, 22),
            placer: HoldPlacer::Staff,
            already_lent: lent == "1" && !policy.holds_on_own_loans().value,
            younger_than: None,
            closed: &[],
        };
        for (target, answer) in [
            (HoldTarget::Record, record),
            (HoldTarget::Item(ItemId(1)), item),
        ] {
            let said = check_hold(&facts, target, HERE, &policy.hold(HoldPlacer::Staff));
            assert_eq!(
                said.as_ref().map_or_else(HoldRefusal::code, |()| "OK"),
                answer,
                "{target:?} {fields:?}"
            );
        }
    }
}
