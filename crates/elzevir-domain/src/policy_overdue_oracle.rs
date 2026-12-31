// SPDX-License-Identifier: GPL-3.0-or-later
//! The overdue-renewal row of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/overdue_renewals.pl` (docs/specs/circulation/desk-exceptions.md,
//! item 18): each value of `OverduesBlockRenewing`, saved in the institution row as the
//! switch from Koha reads it, with the loan and the patron's other loan overdue or not,
//! and with the staff override or without it, gives through the single resolution the
//! answer Koha gives.

use super::*;
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::renewal::{RenewalFacts, RenewalRefusal, can_renew};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-overdue-renewals-oracle.tsv");

/// Koha: `C4::Circulation::CanBookBeRenewed` (`overdue`, `override_limit`).
#[test]
fn the_overdue_row_renews_where_koha_renews() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // Three values, two loans overdue or not, with and without the override.
    assert_eq!(lines.len(), 24);
    let rules = [CirculationRule {
        kind: elzevir_data::RuleKind::Renewalsallowed,
        scope: RuleScopeKey::default(),
        value: "5".to_owned(),
    }];
    let now = jiff::civil::date(2026, 12, 21)
        .at(10, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let days = |days: i64| now.checked_add(jiff::Span::new().days(days)).unwrap();
    for fields in lines {
        let [value, this_overdue, other_overdue, staff_override, koha] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            overdues_block_renewing: Some(OverduesBlockRenewing::from_koha(value).unwrap()),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let facts = RenewalFacts {
            expired: false,
            automatic: None,
            rules: &rules,
            at: RuleScopeKey::default(),
            due: days(if this_overdue == "1" { -3 } else { 3 }),
            renewals: 0,
            on_site: false,
            restricted: false,
            other_overdue: other_overdue == "1",
            balance: Money(0),
            on_hold: false,
            recalled: false,
            left_out: None,
            wanted_back: None,
            now: now.clone(),
        };
        let answer = match can_renew(&facts, &policy.renewal(), staff_override == "1") {
            Ok(()) => "renews",
            Err(RenewalRefusal::Overdue { .. }) => "overdue",
            Err(other) => panic!("{fields:?}: {other:?}"),
        };
        assert_eq!(answer, koha, "{fields:?}");
    }
}
