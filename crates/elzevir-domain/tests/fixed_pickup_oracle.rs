// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a hold is picked up when the patron does not choose, against Koha's own page,
//! recorded by `tools/koha-parity/fixed_pickup.pl` (docs/specs/circulation/holds.md, item 5a).

use elzevir_data::RuleKind;
use elzevir_domain::catalog::{BranchId, ItemId, Money, PolicyId};
use elzevir_domain::circulation_rules::{CirculationRule, RuleScopeKey};
use elzevir_domain::hold::{HoldItem, HoldPatron, fixed_pickup};
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::rule_branch::HoldRules;

const ORACLE: &str = include_str!("data/koha-fixed-pickup-oracle.tsv");

/// Koha: `opac/opac-reserve.pl`
#[test]
fn the_library_chooses_the_branch_koha_chooses() {
    let [own, home, holding, asked] = [1, 2, 3, 4].map(BranchId);
    let patron = HoldPatron {
        apart: elzevir_domain::hold::HoldsApart::No,
        branch: own,
        category: PatronCategoryId(1),
        expired: false,
        suspended: false,
        balance: Money(0),
        // As recorded: `ReservesControlBranch` with the patron's library.
        rules_of: HoldRules::Patron,
    };
    let item = HoldItem {
        id: ItemId(1),
        home,
        holding,
        policy: PolicyId(1),
    };
    let mut fixed = 0;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [chooses, delivered, level, branch] = fields[..] else {
            panic!("{line}");
        };
        let expected = match branch {
            "patron" => own,
            "home" => home,
            "holding" => holding,
            _ => asked,
        };
        // With the choice on, the branch is the one asked for and no rule decides it.
        if chooses == "1" {
            assert_eq!(expected, asked, "{line}");
            continue;
        }
        let rules: Vec<_> = (delivered != "-")
            .then(|| CirculationRule {
                kind: RuleKind::HoldFulfillmentPolicy,
                scope: RuleScopeKey::default(),
                value: delivered.to_owned(),
            })
            .into_iter()
            .collect();
        let held = (level == "item").then_some(&item);
        assert_eq!(fixed_pickup(&rules, &patron, held), expected, "{line}");
        fixed += 1;
    }
    assert_eq!(fixed, 12);
}
