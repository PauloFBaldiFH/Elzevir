// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal of a loan whose record has holds, when other Items can fill them, against
//! Koha's own code, recorded by `tools/koha-parity/renewal_other_copies.pl`
//! (docs/specs/circulation/renewal.md, item 2a), with each value of
//! `AllowRenewalIfOtherItemsAvailable` saved in the institution row.

use elzevir_data::RuleKind;

use super::*;
use crate::catalog::{BranchId, ItemId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::hold::HoldsApart;
use crate::hold::{
    HoldItem, HoldPatron, HoldShelf, ShelvedItem, WaitingPatron, kept_from_holds, others_fill_queue,
};
use crate::patron::PatronCategoryId;
use crate::rule_branch::HoldRules;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-renewal-other-copies-oracle.tsv");

const HERE: BranchId = BranchId(1);

/// The other Item that the recorder writes as `letter`.
fn other(id: i64, letter: char, holds_on_damaged_items: bool) -> ShelvedItem {
    let shelf = match letter {
        's' | 'd' => HoldShelf::OnShelf,
        'l' | 'o' | 'a' => HoldShelf::Out,
        'x' | 'w' | 'n' => HoldShelf::OutOfCirculation,
        _ => panic!("{letter}"),
    };
    ShelvedItem {
        item: HoldItem {
            id: ItemId(id),
            home: HERE,
            holding: HERE,
            policy: PolicyId(1),
        },
        shelf,
        kept_damaged: kept_from_holds(0, &[], letter == 'd', holds_on_damaged_items),
    }
}

/// Koha: `CanBookBeRenewed`.
#[test]
fn a_loan_renews_when_the_other_copies_fill_the_queue_as_in_koha() {
    let waiting = |already_lent| WaitingPatron {
        patron: HoldPatron {
            expired: false,
            branch: HERE,
            rules_of: HoldRules::Patron,
            apart: HoldsApart::No,
            category: PatronCategoryId(1),
            suspended: false,
            balance: Money(0),
        },
        already_lent,
    };
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 258);
    for fields in lines {
        let [value, on_shelf, others, waits, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let rules = [
            (RuleKind::Reservesallowed, "9"),
            (RuleKind::HoldsPerRecord, "9"),
            (RuleKind::Onshelfholds, on_shelf),
        ]
        .map(|(kind, value)| CirculationRule {
            kind,
            scope: RuleScopeKey::default(),
            value: value.to_owned(),
        });
        let row = CirculationRow {
            holds_on_damaged_items: Some(true),
            holds_on_own_loans: Some(false),
            renew_when_copies_fill_holds: Some(value == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let others: Vec<ShelvedItem> = others
            .trim_matches('-')
            .chars()
            .zip(2..)
            .map(|(letter, id)| other(id, letter, policy.holds_on_damaged_items().value))
            .collect();
        // A hold on the Item to renew waits for that one alone; a suspended hold and one on
        // another Item never stop the renewal.
        let queue = match waits {
            "1" => vec![waiting(false)],
            "2" => vec![waiting(false), waiting(false)],
            "borrower" => vec![waiting(!policy.holds_on_own_loans().value)],
            "this" | "suspended" | "other" => Vec::new(),
            _ => panic!("{fields:?}"),
        };
        let filled = policy.renew_when_copies_fill_holds().value
            && others_fill_queue(
                &rules,
                &crate::branch_group::BranchNetwork::default(),
                &others,
                &queue,
            );
        let on_hold = waits == "this" || (!queue.is_empty() && !filled);
        assert_eq!(
            if on_hold { "on_reserve" } else { "ok" },
            answer,
            "{fields:?}"
        );
    }
}
