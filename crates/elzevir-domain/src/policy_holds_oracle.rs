// SPDX-License-Identifier: GPL-3.0-or-later
//! The total of holds of the group "Holds" against Koha's own code, recorded by
//! `tools/koha-parity/total_holds.pl` (docs/specs/operations/policy-choices.md, item 31):
//! each preference text, saved in the institution row as the switch from Koha reads it,
//! gives through the single resolution the answer Koha gives.

use super::*;
use crate::catalog::BranchId;
use crate::hold::HoldsApart;
use crate::hold::{HoldPatron, HoldRefusal, check_patron};
use crate::patron::PatronCategoryId;
use crate::rule_branch::HoldRules;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-total-holds-oracle.tsv");

/// `maxreserves`: Koha answers `hold_limit` exactly when the resolved total refuses the
/// hold, from the patron and from the desk; empty and `0` are no limit.
///
/// Koha: `Koha::Patron::can_place_holds`.
#[test]
fn the_total_of_holds_refuses_where_koha_refuses() {
    let lines: Vec<_> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect();
    assert_eq!(lines.len(), 20);
    for fields in lines {
        let [text, holds, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            total_holds_limit: Some(if text.is_empty() {
                0
            } else {
                text.parse().unwrap()
            }),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let patron = HoldPatron {
            expired: false,
            branch: BranchId(1),
            rules_of: HoldRules::Patron,
            apart: HoldsApart::No,
            category: PatronCategoryId(1),
            suspended: false,
            balance: Money(0),
        };
        for placer in [HoldPlacer::Patron, HoldPlacer::Staff] {
            let refused = matches!(
                check_patron(&patron, holds.parse().unwrap(), &policy.hold(placer)),
                Err(HoldRefusal::HoldLimit { .. })
            );
            assert_eq!(refused, answer == "hold_limit", "{fields:?}");
        }
    }
}
