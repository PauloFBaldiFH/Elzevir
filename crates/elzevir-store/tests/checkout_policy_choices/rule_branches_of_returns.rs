// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is returned and where it goes then, through the store, replayed against the
//! recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, items 7 and 8).

use super::hold_end::choose;
use super::hold_fees::option;
use super::rule_branches::{DAY, Network, PLACES, recorded};
use super::*;

/// No day of the loan is late.
const DUE: &str = "2026-11-20T23:59:00-03:00";

impl Network {
    /// The recording's name of a branch.
    fn named(&self, branch: BranchId) -> &'static str {
        PLACES
            .into_iter()
            .find(|place| self.at(place) == branch)
            .unwrap()
    }

    /// The return of the first Item, lent, at the desk of `place`.
    fn returned(&self, place: &str) -> Result<CheckedIn, CheckinRefusal> {
        self.write("DELETE FROM transfers");
        self.lent(DUE);
        self.library.give_back("0001", self.at(place), DAY)
    }

    fn on_loan(&self) -> bool {
        self.library.read::<i64>("SELECT count(*) FROM loans") == 1
    }
}

#[test]
fn a_return_is_taken_where_the_network_chose_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    for at in [
        "anywhere",
        "homebranch",
        "holdingbranch",
        "homeorholdingbranch",
    ] {
        option(&network.library, ChoiceKey::ReturnAt, at);
        let cases = recorded("return_taken", &format!("AllowReturnToBranch={at}"));
        assert_eq!(cases.len(), 3);
        for (place, answer) in cases {
            let ours = match network.returned(place) {
                Ok(_) => "taken".to_owned(),
                Err(CheckinRefusal::ReturnElsewhere(right)) => {
                    // Nothing changed: the loan goes on.
                    assert!(network.on_loan(), "{at} {place}");
                    format!("refused, right branch {}", network.named(right))
                }
                Err(other) => panic!("{other:?}"),
            };
            assert_eq!(ours, answer, "{at} {place}");
        }
    }
}

#[test]
fn a_returned_item_goes_by_the_rule_of_the_branch_the_network_chose_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    for rules_of in ["ItemHomeLibrary", "ItemHoldingLibrary", "CheckInLibrary"] {
        option(&network.library, ChoiceKey::ReturnRulesOf, rules_of);
        for at_once in [true, false] {
            choose(
                &network.library,
                ChoiceKey::SendBackAtOnce,
                ChoiceValue::Boolean(at_once),
            );
            let control = format!(
                "AutomaticItemReturn={},CircControlReturnsBranch={rules_of}",
                u8::from(at_once)
            );
            let cases = recorded("return_to", &control);
            assert_eq!(cases.len(), 5);
            for (case, answer) in cases {
                let place = case.strip_prefix("stays by the rule of ").unwrap();
                network.rule(place, "returnbranch", Some("noreturn".to_owned()));
                let done = network.returned("desk").unwrap();
                network.rule(place, "returnbranch", None);
                let ours = match done.destination {
                    Destination::Stays => "stays".to_owned(),
                    Destination::Sent { to, .. } => format!("sent to {}", network.named(to)),
                    Destination::Needs { to, .. } => {
                        format!("asked to send to {}", network.named(to))
                    }
                    other => panic!("{other:?}"),
                };
                assert_eq!(ours, answer, "{control} {case}");
                let open: i64 = network.library.read("SELECT count(*) FROM transfers");
                assert_eq!(open == 1, ours.starts_with("sent"), "{control} {case}");
            }
        }
    }
}

/// An Item somebody else has is not lent where its return is not taken, whatever the desk
/// confirms (Koha: `CanBookBeIssued`, `RETURN_IMPOSSIBLE`).
#[test]
fn an_item_on_loan_is_not_lent_where_its_return_is_not_taken() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    // The desk of the suite is the annex, the branch called "holding" here.
    let other = network
        .library
        .another_patron("000009", network.at("patron"));
    network.library.rules(&[("maxissueqty", "9")]);
    let refused = |confirmed: bool| {
        network.lent(DUE);
        network.library.lend_to(other, "0001", DAY, confirmed)
    };
    let asks = CheckoutRefusal::NeedsConfirmation(vec![Confirm::IssuedToAnother]);
    assert_eq!(refused(false).unwrap_err(), asks);
    option(&network.library, ChoiceKey::ReturnAt, "homebranch");
    let version = network.library.store.circulation_row().unwrap().row_version;
    for confirmed in [false, true] {
        assert_eq!(
            refused(confirmed).unwrap_err(),
            CheckoutRefusal::Impossible(vec![Impossible::ReturnElsewhere {
                return_to: network.at("home"),
                origin: Source::Institution {
                    row_version: version
                },
            }])
        );
        assert!(network.on_loan());
    }
}
