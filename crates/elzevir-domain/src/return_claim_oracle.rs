// SPDX-License-Identifier: GPL-3.0-or-later
//! Claims against Koha's own code, recorded by `tools/koha-parity/return_claims.pl`
//! (docs/specs/circulation/return-claims.md, items 1 to 8, 11 and 13).

use super::*;
use crate::lost_item::{LostReturn, refund};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-return-claims-oracle.tsv");
/// The lost status of claims in the recording.
const CLAIMED: i64 = 4;

/// A line of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    kind: &'static str,
    amount: i64,
    outstanding: i64,
    status: &'static str,
}

/// The state Koha left after a step.
#[derive(Debug, Clone)]
struct State {
    step: &'static str,
    settings: &'static str,
    /// `None` when Koha refused the step.
    lost: Option<i64>,
    loan: &'static str,
    claims: Vec<&'static str>,
    lines: Vec<Line>,
}

impl State {
    fn has(&self, setting: &str) -> bool {
        self.settings.split(' ').any(|word| word == setting)
    }

    fn charged(&self) -> bool {
        self.lines.iter().any(|line| line.kind == "LOST")
    }

    fn of_kind(&self, kind: &str) -> Vec<&Line> {
        self.lines.iter().filter(|line| line.kind == kind).collect()
    }
}

fn line(text: &'static str) -> Line {
    let [kind, amount, outstanding, status] = text.split(' ').collect::<Vec<_>>()[..] else {
        panic!("{text}");
    };
    Line {
        kind,
        amount: amount.parse().unwrap(),
        outstanding: outstanding.parse().unwrap(),
        status,
    }
}

/// Each step of the recording with the state before it.
fn steps() -> Vec<(&'static str, State, State)> {
    let mut found = Vec::new();
    let mut before: Option<(&str, State)> = None;
    for text in ORACLE.lines().filter(|text| !text.starts_with('#')) {
        let fields: Vec<&str> = text.split('\t').collect();
        let [case, step, settings, lost, loan, claims, _, _, _, lines] = fields[..] else {
            panic!("{text}");
        };
        let refused = lost == "error";
        let after = State {
            step,
            settings,
            lost: lost.parse().ok(),
            loan,
            claims: claims
                .split("; ")
                .filter(|claim| !matches!(*claim, "-" | ""))
                .collect(),
            lines: lines
                .split("; ")
                .filter(|entry| !refused && !entry.is_empty())
                .map(line)
                .collect(),
        };
        let start = State {
            step: "",
            lost: Some(0),
            loan: "open",
            claims: Vec::new(),
            lines: Vec::new(),
            ..after.clone()
        };
        let previous = match before.take() {
            Some((of, state)) if of == case => state,
            _ => start,
        };
        found.push((case, previous, after.clone()));
        before = Some((case, after));
    }
    found
}

/// Koha: `Koha::Checkout::claim_returned`.
#[test]
fn a_claim_does_to_the_item_and_charges_what_koha_does() {
    let mut seen = (0, 0);
    for (case, before, after) in steps() {
        if !after.step.starts_with("claim") {
            continue;
        }
        let loan = ClaimedLoan {
            lost: before.lost.unwrap(),
            // A new loan of the same Item comes only after `relend`.
            claimed: before.claims.contains(&"open"),
            charged: before.charged(),
            processing_fee: Some(Money(300)),
            replacement_price: Some(Money(4_500)),
        };
        let charge = ClaimCharge::Ask.charges(after.step == "claim+charge");
        let made = claim(&loan, CLAIMED, charge);
        let Some(lost) = after.lost else {
            assert_eq!(made, Err(ClaimRefusal::AlreadyClaimed), "{case}");
            seen.1 += 1;
            continue;
        };
        let made = made.unwrap();
        assert_eq!(made.lost, lost, "{case}");
        let new: Vec<_> = after.lines[before.lines.len()..]
            .iter()
            .filter(|line| line.amount > 0)
            .map(|line| (line.kind, line.amount))
            .collect();
        let charges: Vec<_> = made
            .charges
            .iter()
            .map(|(kind, amount)| (kind.code(), amount.0))
            .collect();
        assert_eq!(new, charges, "{case}");
        for fine in after.of_kind("OVERDUE") {
            assert_eq!(fine.status == "LOST", made.fine_lost, "{case}");
        }
        // The loan ends only where the library asked Koha to (item 2).
        assert_eq!(after.loan == "open", !after.has("ends"), "{case}");
        seen.0 += 1;
    }
    assert_eq!(seen, (36, 1));
}

/// Items 4 and 5: while the claim is open, neither time nor the daily run adds to the
/// account, and declaring the Item lost charges only an open loan not charged before.
#[test]
fn nothing_grows_while_the_claim_is_open() {
    let (mut idle, mut lost) = (0, 0);
    for (case, before, after) in steps() {
        if !before.claims.contains(&"open") {
            continue;
        }
        match after.step.split(' ').next() {
            Some("late" | "night") => {
                assert_eq!(before.lines, after.lines, "{case}");
                idle += 1;
            }
            Some("lost") => {
                let expected = if before.loan == "open" && !before.charged() {
                    lost_charges(Some(Money(300)), Some(Money(4_500)))
                } else {
                    Vec::new()
                };
                let new: Vec<_> = after.lines[before.lines.len()..]
                    .iter()
                    .map(|line| (line.kind, line.amount))
                    .collect();
                let expected: Vec<_> = expected
                    .iter()
                    .map(|(kind, amount)| (kind.code(), amount.0))
                    .collect();
                assert_eq!(new, expected, "{case}");
                assert_eq!(after.loan, "ended", "{case}");
                lost += 1;
            }
            _ => {}
        }
    }
    assert_eq!((idle, lost), (12, 8));
}

/// Items 8 and 13: the finding clears the lost status, ends the loan, and gives back what
/// the policy says of each charge; a fine posted before the claim is not touched.
///
/// Koha: `C4::Circulation::AddReturn`, `Koha::Item::_set_found_trigger`.
#[test]
fn a_finding_gives_back_what_koha_gives_back() {
    let mut refunds = 0;
    for (case, before, after) in steps() {
        if before.lost == Some(0) || !matches!(after.step, "checkin" | "lend") {
            continue;
        }
        assert_eq!(after.lost, Some(0), "{case}");
        assert_ne!(after.loan, "open", "{case}");
        let rule = if after.has("none") {
            Some("0")
        } else {
            ["restore", "charge", "refund_unpaid"]
                .into_iter()
                .find(|rule| after.has(rule))
        };
        let policy = LostReturn::from_rule(rule);
        let written_off = !before.of_kind("WRITEOFF").is_empty();
        for (kind, credit) in [("LOST", "LOST_FOUND"), ("PROCESSING", "PROCESSING_FOUND")] {
            let given: i64 = after.of_kind(credit).iter().map(|line| -line.amount).sum();
            let expected: i64 = before
                .of_kind(kind)
                .iter()
                .map(|charge| {
                    let paid = charge.amount - charge.outstanding;
                    let paid = if written_off { 0 } else { paid };
                    let (amount, left) = (Money(charge.amount), Money(charge.outstanding));
                    refund(policy, amount, left, Money(paid)).0
                })
                .sum();
            assert_eq!(given, expected, "{case}, {kind}");
            refunds += i64::from(given > 0);
        }
        for (old, new) in before
            .of_kind("OVERDUE")
            .iter()
            .zip(after.of_kind("OVERDUE"))
        {
            assert_eq!(
                (old.amount, old.outstanding),
                (new.amount, new.outstanding),
                "{case}"
            );
        }
        // Only the rule `charge` counts the days up to the finding.
        let fines = after.of_kind("OVERDUE").len() - before.of_kind("OVERDUE").len();
        assert_eq!(fines, usize::from(after.has("charge")), "{case}");
    }
    assert_eq!(refunds, 22);
}
