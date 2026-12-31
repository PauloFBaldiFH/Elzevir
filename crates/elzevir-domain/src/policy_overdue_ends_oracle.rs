// SPDX-License-Identifier: GPL-3.0-or-later
//! The end of an overdue restriction and the automatic renewal of who owes against Koha's
//! own code, recorded by `tools/koha-parity/overdue_restrictions.pl`
//! (docs/specs/circulation/notices.md, item 17a; automatic-renewal.md, item 5a), with each
//! value of the choices saved in the institution row.

use elzevir_data::RuleKind;
use jiff::Zoned;
use jiff::civil::{DateTime, Weekday};

use super::*;
use crate::auto_renewal::{AutoRenewal, auto_renewal};
use crate::calendar::Calendar;
use crate::catalog::{BranchId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::notice::{
    NoticeLevel, OtherLoan, OverdueLevel, RestrictionEndFacts, Transports, ends_overdue_restriction,
};
use crate::patron::PatronCategoryId;
use crate::renewal::RenewalFacts;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-overdue-restrictions-oracle.tsv");

fn cases(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .collect()
}

fn moment(text: &str) -> Zoned {
    text.replace(' ', "T")
        .parse::<DateTime>()
        .unwrap()
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

fn resolved(row: &CirculationRow) -> CirculationPolicy {
    CirculationPolicy::resolve(&CirculationFile::default(), row)
}

/// The recorder's rule: six and ten days, and whether the second level restricts.
fn levels(restricts: bool) -> Vec<OverdueLevel> {
    [
        (NoticeLevel::First, 6, false),
        (NoticeLevel::Second, 10, restricts),
    ]
    .into_iter()
    .map(|(level, delay, restrict)| OverdueLevel {
        level,
        delay,
        transports: Transports {
            email: true,
            print: false,
        },
        restrict,
    })
    .collect()
}

/// Koha: `C4::Circulation::MarkIssueReturned`.
#[test]
fn a_return_ends_the_restriction_where_koha_ends_it() {
    let calendar = Calendar::always_open().closed_every(Weekday::Sunday);
    let now = moment("2026-12-15 12:00:00");
    let cases = cases("lift");
    assert_eq!(cases.len(), 180);
    for fields in cases {
        let [_, choice, counts_open_days, rule, due, lifted] = fields[..] else {
            panic!("{fields:?}");
        };
        let policy = resolved(&CirculationRow {
            overdue_restriction_end: OverdueRestrictionEnd::from_koha(choice),
            overdue_notice_calendar: Some(counts_open_days == "1"),
            ..CirculationRow::EMPTY
        });
        let levels = (rule != "none").then(|| levels(rule == "second"));
        let due = (due != "-").then(|| moment(due));
        let others: Vec<OtherLoan<'_>> = (due.iter())
            .map(|due| OtherLoan {
                due,
                levels: levels.as_deref(),
                calendar: &calendar,
            })
            .collect();
        let facts = RestrictionEndFacts {
            others: &others,
            now: &now,
        };
        assert_eq!(
            ends_overdue_restriction(
                policy.overdue_restriction_end().value,
                &facts,
                policy.notice()
            ),
            lifted == "1",
            "{fields:?}"
        );
    }
}

/// Koha: `C4::Circulation::CanBookBeRenewed` as the cron asks it.
#[test]
fn the_automatic_renewal_refuses_a_debt_where_koha_refuses_it() {
    let now = moment("2026-12-15 12:00:00");
    let at = RuleScopeKey {
        branch: Some(BranchId(1)),
        category: Some(PatronCategoryId(1)),
        policy: Some(PolicyId(1)),
    };
    let cases = cases("auto");
    assert_eq!(cases.len(), 72);
    for fields in cases {
        let [_, first, limit, debt, early, allowed, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        // Koha reads an empty limit and a limit of 0 as no limit at the desk.
        let limit = match limit {
            "-" | "0" => MoneyLimit::NoLimit,
            amount => MoneyLimit::Above(Money(amount.parse::<i64>().unwrap() * 100)),
        };
        let policy = resolved(&CirculationRow {
            debt_blocks_automatic_renewal: Some(first == "1"),
            renewal_debt_limit: Some(limit),
            ..CirculationRow::EMPTY
        });
        let rules = [
            (RuleKind::Renewalsallowed, allowed),
            (RuleKind::Noautorenewalbefore, "3"),
            (RuleKind::Lengthunit, "days"),
        ]
        .map(|(kind, value)| CirculationRule {
            kind,
            scope: RuleScopeKey::default(),
            value: value.to_owned(),
        });
        let facts = RenewalFacts {
            expired: false,
            automatic: None,
            rules: &rules,
            at,
            due: moment(if early == "1" {
                "2026-12-25 23:59:00"
            } else {
                "2026-12-16 23:59:00"
            }),
            renewals: 0,
            on_site: false,
            restricted: false,
            other_overdue: false,
            balance: Money(debt.parse::<i64>().unwrap() * 100),
            on_hold: false,
            recalled: false,
            left_out: None,
            wanted_back: None,
            now: now.clone(),
        };
        let decided = auto_renewal(&facts, &policy.renewal(), &moment("2026-11-01 10:00:00"));
        let decided = match decided {
            AutoRenewal::Renewed { .. } => "ok",
            AutoRenewal::Refused(why) => why.code(),
        };
        assert_eq!(decided, answer, "{fields:?}");
    }
}
