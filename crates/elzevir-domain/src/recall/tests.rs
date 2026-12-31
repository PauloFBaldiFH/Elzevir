// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of a recall, against what the oracle recorded
//! (`tools/koha-parity/recalls.pl`; docs/specs/circulation/recall.md, section 11).

use std::collections::BTreeMap;

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{ToSpan, Zoned};

use super::*;
use crate::catalog::BranchId;

/// What the recording calls the case, its rules, and what it changes of the usual facts.
type Case = (&'static str, Vec<CirculationRule>, fn(&mut RecallFacts<'_>));

const RECORDING: &str = include_str!("../../tests/data/koha-recalls-oracle.tsv");

/// The recorded lines of the group `name`, without it.
fn recorded(name: &str) -> Vec<Vec<&'static str>> {
    let found: Vec<_> = RECORDING
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|line| line.first() == Some(&name))
        .map(|line| line.into_iter().skip(1).collect())
        .collect();
    assert!(!found.is_empty(), "{name}");
    found
}

fn now() -> Zoned {
    date(2026, 12, 31)
        .at(9, 17, 21, 0)
        .to_zoned(TimeZone::get("America/Sao_Paulo").unwrap())
        .unwrap()
}

/// `3 23:59` as that hour, three days from [`now`].
fn moment(text: &str) -> Zoned {
    let (days, hour) = text.split_once(' ').unwrap();
    let day = now()
        .date()
        .checked_add(days.parse::<i64>().unwrap().days())
        .unwrap();
    let hour: jiff::civil::Time = format!("{hour}:00").parse().unwrap();
    day.to_datetime(hour)
        .to_zoned(now().time_zone().clone())
        .unwrap()
}

fn rules(values: &[(RuleKind, Option<i64>, &str)]) -> Vec<CirculationRule> {
    values
        .iter()
        .filter(|(_, _, value)| *value != "-")
        .map(|(kind, branch, value)| CirculationRule {
            scope: RuleScopeKey {
                branch: branch.map(BranchId),
                category: None,
                policy: None,
            },
            kind: *kind,
            value: (*value).to_owned(),
        })
        .collect()
}

fn at(branch: i64) -> RuleScopeKey {
    RuleScopeKey {
        branch: Some(BranchId(branch)),
        category: None,
        policy: None,
    }
}

#[test]
fn the_new_due_date_is_the_one_the_oracle_gave() {
    let cases = recorded("due");
    assert_eq!(cases.len(), 10);
    for case in cases {
        let [interval_of_rule, before, collected, other, after, renewals] = case[..] else {
            panic!("{case:?}");
        };
        let rules = rules(&[
            (RuleKind::RecallDueDateInterval, Some(1), interval_of_rule),
            (RuleKind::RecallDueDateInterval, Some(2), other),
        ]);
        let pickup = if collected == "home" { 1 } else { 2 };
        let due = moment(before);
        let sooner = sooner_due(&now(), &due, interval(&rules, &at(pickup)));
        assert_eq!(sooner.unwrap_or(due), moment(after), "{case:?}");
        assert_eq!(renewals, "0", "a recall spends no renewal");
    }
}

/// The facts of a hold that may recall, with the rules of the recorder.
fn open_facts(rules: &[CirculationRule]) -> RecallFacts<'_> {
    RecallFacts {
        rules,
        at: at(1),
        hold: HoldStands::Behind(0),
        open: 0,
        open_on_record: 0,
        on_shelf: false,
        on_loan: true,
        recalled: false,
    }
}

#[test]
fn a_recall_is_allowed_where_the_oracle_allowed_it() {
    let recorded: BTreeMap<_, _> = recorded("allowed")
        .into_iter()
        .map(|case| (case[0], case[1] == "yes"))
        .collect();
    let set = |allowed, per_record, shelf| {
        rules(&[
            (RuleKind::RecallsAllowed, None, allowed),
            (RuleKind::RecallsPerRecord, None, per_record),
            (RuleKind::OnShelfRecalls, None, shelf),
        ])
    };
    let usual = set("10", "5", "any");
    let cases: [Case; 12] = [
        ("on loan", usual.clone(), |_| {}),
        ("on the shelf", usual.clone(), |facts| {
            facts.on_loan = false;
            facts.on_shelf = true;
        }),
        ("no rule of recalls", set("-", "5", "any"), |_| {}),
        ("recalls allowed 0", set("0", "5", "any"), |_| {}),
        ("no rule per record", set("10", "-", "any"), |_| {}),
        ("another copy on the shelf, any", usual.clone(), |facts| {
            facts.on_shelf = true;
        }),
        (
            "another copy on the shelf, all",
            set("10", "5", "all"),
            |facts| facts.on_shelf = true,
        ),
        ("every copy out, all", set("10", "5", "all"), |_| {}),
        ("own loan", usual.clone(), |facts| facts.on_loan = false),
        (
            "already recalled by the same patron",
            usual.clone(),
            |facts| {
                facts.open = 1;
                facts.open_on_record = 1;
                facts.recalled = true;
            },
        ),
        ("already recalled by another patron", usual, |_| {}),
        (
            "limit of the patron reached",
            set("1", "5", "any"),
            |facts| facts.open = 1,
        ),
    ];
    for (case, rules, change) in &cases {
        let mut facts = open_facts(rules);
        change(&mut facts);
        assert_eq!(
            can_recall(&facts, RecallOrder::RecallGoesFirst).is_ok(),
            recorded[case],
            "{case}"
        );
    }
}

#[test]
fn each_reason_is_said_with_what_decided() {
    let usual = rules(&[
        (RuleKind::RecallsAllowed, None, "2"),
        (RuleKind::RecallsPerRecord, None, "1"),
    ]);
    let refused = |change: fn(&mut RecallFacts<'_>)| {
        let mut facts = open_facts(&usual);
        change(&mut facts);
        can_recall(&facts, RecallOrder::FirstRecalls).unwrap_err()
    };
    assert_eq!(
        refused(|facts| facts.hold = HoldStands::NotNow),
        RecallRefusal::NotNow
    );
    assert_eq!(
        refused(|facts| facts.open = 2),
        RecallRefusal::TooMany {
            open: 2,
            rule: Box::new(usual[0].clone())
        }
    );
    assert_eq!(
        refused(|facts| facts.open_on_record = 1),
        RecallRefusal::TooManyOnRecord {
            open: 1,
            rule: Some(Box::new(usual[1].clone()))
        }
    );
    assert_eq!(
        refused(|facts| facts.recalled = true),
        RecallRefusal::AlreadyRecalled
    );
}

#[test]
fn only_the_first_recalls_unless_a_recall_goes_first() {
    let rules = rules(&[
        (RuleKind::RecallsAllowed, None, "2"),
        (RuleKind::RecallsPerRecord, None, "1"),
    ]);
    let mut facts = open_facts(&rules);
    facts.hold = HoldStands::Behind(3);
    assert_eq!(
        can_recall(&facts, RecallOrder::FirstRecalls),
        Err(RecallRefusal::NotFirst { ahead: 3 })
    );
    assert_eq!(can_recall(&facts, RecallOrder::RecallGoesFirst), Ok(()));
}

#[test]
fn an_interval_past_the_calendar_keeps_the_date() {
    assert_eq!(sooner_due(&now(), &moment("12 23:59"), u32::MAX), None);
}

/// Four days late, by the daily fine of 1.00 of the recorder. Koha charges every copy of the
/// record while one is asked back; here the loan asked back alone is (DEV-0099).
#[test]
fn a_late_loan_asked_back_is_charged_as_the_oracle_charged_it() {
    let calendar = crate::calendar::Calendar::default();
    let cases = recorded("fine");
    assert_eq!(cases.len(), 10);
    for case in cases {
        let [state, _, which, fine, cap, amount] = case[..] else {
            panic!("{case:?}");
        };
        if which == "sibling" {
            continue;
        }
        let rules = rules(&[
            (RuleKind::Fine, None, "1.00"),
            (RuleKind::Chargeperiod, None, "1"),
            (RuleKind::RecallOverdueFine, None, fine),
            (RuleKind::Overduefinescap, None, cap),
        ]);
        let rule = crate::account::fine_rule(&rules, &at(1), crate::due_date::LengthUnit::Days);
        let settings = crate::policy::CirculationPolicy::koha_defaults().fine();
        let charged = crate::fine::calc_fine(
            &moment("-4 23:59"),
            &moment("0 23:59"),
            &crate::fine::FineContext {
                rule: &rule,
                calendar: &calendar,
                fines_calendar: settings.calendar,
                include_grace: settings.include_grace,
                replacement_price: None,
                default_replacement_cost: None,
                overdue_recall: state == "overdue",
            },
        );
        assert_eq!(
            Some(charged.amount),
            crate::account::rule_money(amount),
            "{case:?}"
        );
    }
}

#[test]
fn a_hold_that_asked_a_loan_back_waits_the_days_the_oracle_gave() {
    let cases = recorded("shelf");
    assert_eq!(cases.len(), 3);
    for case in cases {
        let [days, last] = case[..] else {
            panic!("{case:?}");
        };
        let rules = rules(&[(RuleKind::RecallShelfTime, None, days)]);
        let waits = crate::hold::recalled_pickup_days(&rules, &at(1));
        assert_eq!(waits.to_string(), last, "{case:?}");
    }
    // Without a value it waits like any other hold of the library.
    let usual = rules(&[(RuleKind::HoldsPickupPeriod, None, "4")]);
    assert_eq!(crate::hold::recalled_pickup_days(&usual, &at(1)), 4);
}
