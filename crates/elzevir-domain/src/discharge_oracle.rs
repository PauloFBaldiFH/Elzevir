// SPDX-License-Identifier: GPL-3.0-or-later
//! The conditions of a discharge against Koha's own code, recorded by
//! `tools/koha-parity/discharges.pl` (docs/specs/circulation/discharge.md, items 1 to 6).

use super::*;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-discharges-oracle.tsv");

/// The facts a case and its steps so far leave, read from their words and not from what
/// Koha answered.
fn facts(given: &str, steps: &[&str]) -> DischargeFacts {
    let mut facts = DischargeFacts {
        loans: 0,
        owed: Money(0),
    };
    let mut words = given.split_whitespace();
    while let Some(word) = words.next() {
        let mut number = || words.next().unwrap().parse::<i64>().unwrap();
        match word {
            "loan" | "onsite" => facts.loans += 1,
            "debit" => facts.owed.0 += number(),
            "part" => facts.owed.0 += number() - number(),
            // None of these counts: what was paid, a credit not applied, a dependent's
            // debt, the day a restriction or the enrolment ends.
            "paid" | "credit" | "dependent" | "restricted" | "expires" => {
                words.next();
            }
            "returned" | "dependent-loan" | "queued" | "transit" | "waiting" => {}
            other => panic!("{other}"),
        }
    }
    facts.loans += steps.iter().filter(|step| **step == "lend").count();
    facts
}

/// Koha's words for `obstacles`.
fn problems(obstacles: &[DischargeObstacle]) -> String {
    let told: Vec<String> = obstacles
        .iter()
        .map(|obstacle| match obstacle {
            DischargeObstacle::Loans(loans) => format!("checkouts {loans}"),
            DischargeObstacle::Debt(owed) => format!("debt {}", owed.0),
        })
        .collect();
    if told.is_empty() {
        "-".to_owned()
    } else {
        told.join("; ")
    }
}

#[test]
fn a_discharge_is_stopped_by_what_stops_it_in_koha() {
    let (mut states, mut accepted, mut refused) = (0, 0, 0);
    let mut case = "";
    let mut steps: Vec<&str> = Vec::new();
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [of, step, done, told, ..] = fields[..] else {
            panic!("{line}");
        };
        if of != case {
            (case, steps) = (of, Vec::new());
        }
        steps.push(step);
        let (given, _) = case.split_once('|').unwrap();
        let obstacles = discharge_obstacles(&facts(given, &steps));
        assert_eq!(problems(&obstacles), told, "{line}");
        match done {
            "yes" => {
                assert!(obstacles.is_empty(), "{line}");
                accepted += 1;
            }
            "no" => {
                assert!(!obstacles.is_empty(), "{line}");
                refused += 1;
            }
            // A step that asks nothing, or one Koha had already answered.
            "-" | "already" => {}
            other => panic!("{other}"),
        }
        states += 1;
    }
    assert_eq!((states, accepted, refused), (68, 21, 15));
}
