// SPDX-License-Identifier: GPL-3.0-or-later
//! Which branch supplies the rules of a hold, through the store, replayed against the
//! recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, item 6).

use elzevir_app::holds::{GivingUp, HoldRefused};

use super::hold_fees::option;
use super::rule_branches::{Network, PLACES, recorded, whose};
use super::*;

/// Later on the day the holds are placed.
const AFTER: &str = "2026-11-20T12:00:00-03:00";

impl Network {
    /// Asks for a hold on the Item, or on any of its title, picked up at the desk's branch;
    /// Koha's name of the refusal, or "OK".
    fn hold(&self, barcode: Option<&str>) -> &'static str {
        let level = barcode.map_or(HoldLevel::Record, |_| HoldLevel::Item);
        match self.library.hold(
            self.library.patron,
            barcode.unwrap_or("0001"),
            level,
            self.at("desk"),
        ) {
            Ok(_) => "OK",
            Err(HoldRefused::Rules(refusal)) => refusal.code(),
            Err(other) => panic!("{other:?}"),
        }
    }

    /// Every place without the rule of its own.
    fn clear(&self, rule: &str) {
        for place in PLACES {
            self.rule(place, rule, None);
        }
        self.write("DELETE FROM holds");
    }
}

fn network(dir: &tempfile::TempDir, rules_of: &'static str) -> Network {
    let network = Network::new(dir);
    option(&network.library, ChoiceKey::HoldRulesOf, rules_of);
    network.library.rules(&[
        ("reservesallowed", "9"),
        ("holds_per_record", "9"),
        ("onshelfholds", "1"),
    ]);
    network
}

#[test]
fn a_hold_follows_the_branch_the_network_chose_as_in_koha() {
    for rules_of in ["PatronLibrary", "ItemHomeLibrary"] {
        let control = format!("ReservesControlBranch={rules_of}");
        let dir = tempfile::tempdir().unwrap();
        let network = network(&dir, rules_of);
        let cases = recorded("hold", &control);
        assert_eq!(cases.len(), 25);
        for (case, answer) in cases {
            let (rule, place) = case.split_once(" refuses at ").unwrap();
            let none = if rule == "holdallowed" {
                "not_allowed"
            } else {
                "0"
            };
            network.rule(place, rule, Some(none.to_owned()));
            assert_eq!(network.hold(Some("0001")), answer, "{control} {case}");
            network.clear(rule);
        }
        for (case, answer) in recorded("hold_limit", &control) {
            // The first Item of the recording at that branch, or any one of the title.
            let (kind, place) = case.rsplit_once(" of ").unwrap();
            let other = if place == "home" { "0002" } else { "0003" };
            let other = (!kind.contains("any Item")).then_some(other);
            assert_eq!(network.hold(other), "OK", "{control} {case}");
            for place in PLACES {
                network.rule(place, "reservesallowed", Some("1".to_owned()));
            }
            assert_eq!(network.hold(Some("0001")), answer, "{control} {case}");
            network.clear("reservesallowed");
        }
    }
}

#[test]
fn a_returned_item_and_the_fee_follow_the_same_branch() {
    for rules_of in ["PatronLibrary", "ItemHomeLibrary"] {
        let control = format!("ReservesControlBranch={rules_of}");
        let dir = tempfile::tempdir().unwrap();
        let network = network(&dir, rules_of);
        for (case, answer) in recorded("hold_caught", &control) {
            let place = case.strip_prefix("holdallowed refuses at ").unwrap();
            assert_eq!(network.hold(None), "OK");
            network.rule(place, "holdallowed", Some("not_allowed".to_owned()));
            let done = network
                .library
                .give_back("0001", network.at("desk"), AFTER)
                .unwrap();
            let ours = if done.hold.is_some() {
                "caught"
            } else {
                "passed"
            };
            assert_eq!(ours, answer, "{control} {case}");
            network.clear("holdallowed");
        }
        for (n, place) in (1..).zip(PLACES) {
            network.rule(place, "hold_fee", Some(format!("2.{n}0")));
        }
        let placed = "any_time_is_placed";
        option(&network.library, ChoiceKey::HoldFeeMode, placed);
        assert_eq!(network.hold(Some("0001")), "OK");
        let fee: i64 = network
            .library
            .read("SELECT amount FROM account_lines WHERE debit_type = 'RESERVE'");
        assert_eq!(
            [("desk", whose((fee - 210) / 10, 0))],
            recorded("hold_fee", &control)[..],
            "{control}"
        );
    }
}

/// The rest of what the rules decide about a hold follows the same branch: where it is picked
/// up, and whether the patron may ask to cancel one that waits.
#[test]
fn the_pickup_and_the_request_to_cancel_follow_the_same_branch() {
    for (rules_of, decides) in [("PatronLibrary", "patron"), ("ItemHomeLibrary", "home")] {
        let dir = tempfile::tempdir().unwrap();
        let network = network(&dir, rules_of);
        for place in ["patron", "home"] {
            let at_home = Some("homebranch".to_owned());
            network.rule(place, "hold_fulfillment_policy", at_home);
            let refused = network.hold(Some("0001")) != "OK";
            assert_eq!(refused, place == decides, "{rules_of} {place}");
            network.clear("hold_fulfillment_policy");
        }
        assert_eq!(network.hold(Some("0001")), "OK");
        network.write("UPDATE holds SET found = 'W', priority = 0");
        for place in ["patron", "home"] {
            network.rule(place, "waiting_hold_cancellation", Some("1".to_owned()));
            let holds = network
                .library
                .store
                .holds(network.library.patron, date(2026, 11, 20))
                .unwrap();
            let asks = holds.first().unwrap().giving_up == GivingUp::Ask;
            assert_eq!(asks, place == decides, "{rules_of} {place}");
            network.rule(place, "waiting_hold_cancellation", None);
        }
    }
}
