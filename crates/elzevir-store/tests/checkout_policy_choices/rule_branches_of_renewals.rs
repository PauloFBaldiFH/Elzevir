// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch a renewal of the patron is counted for, through the store, replayed against the
//! recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, item 10).

use elzevir_data::policy_choice::ChoiceType;

use super::hold_fees::option;
use super::rule_branches::{DAY, Network, PLACES, moment, recorded};
use super::*;

const DUE: &str = "2026-11-20T23:59:00-03:00";

/// The patron of the loan of the first Item renews it: the branch it is counted for and the
/// one whose reports have it.
fn renewed_by_patron(library: &Library, through_api: bool) -> (Option<i64>, i64) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: "0001".to_owned(),
            override_limit: false,
            exception: None,
            desk: None,
            at: moment(DAY),
            by_patron: Some(library.patron),
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api,
            chosen_due: None,
        })),
    )
    .unwrap();
    let last = "FROM loan_renewals ORDER BY id DESC LIMIT 1";
    (
        library.read(&format!("SELECT counted_id {last}")),
        library.read(&format!("SELECT branch_id {last}")),
    )
}

#[test]
fn a_renewal_of_the_patron_is_counted_for_the_branch_the_network_chose_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    let named = |branch: i64| {
        PLACES
            .into_iter()
            .find(|place| network.at(place).0 == branch)
            .unwrap()
    };
    let mut cases = 0;
    for (preference, choice, who) in [
        ("OpacRenewalBranch", ChoiceKey::OpacRenewalsFor, "opac"),
        ("RESTAPIRenewalBranch", ChoiceKey::ApiRenewalsFor, "api"),
    ] {
        let ChoiceType::Options { values, .. } = choice.info().value else {
            panic!("{preference}");
        };
        // Koha's default first, with no choice saved.
        for (n, value) in values.iter().enumerate() {
            if n > 0 {
                option(&network.library, choice, value);
            }
            network.write("DELETE FROM loan_renewals");
            network.lent(DUE);
            let (counted, of) = renewed_by_patron(&network.library, who == "api");
            let control = format!("{preference}={value}");
            let [(asked, answer)] = recorded("renewal_counted", &control)[..] else {
                panic!("{control}");
            };
            assert_eq!(asked, who);
            // The recording has the session of the API at the desk; here it is the patron's.
            let answer = answer.replace("desk", "patron");
            let ours = counted.map_or_else(
                || {
                    if who == "api" {
                        "APIRenew"
                    } else {
                        "OPACRenew"
                    }
                },
                named,
            );
            assert_eq!(ours, answer, "{control}");
            // One counted for no branch is still read where the Item was lent.
            assert_eq!(named(of), counted.map_or("loan", named), "{control}");
            cases += 1;
        }
    }
    assert_eq!(cases, 9);
}

/// With one branch no choice makes a difference.
#[test]
fn the_only_branch_counts_every_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let network = Network::new(&dir);
    let only = network.at("home").0;
    let library = &network.library;
    option(library, ChoiceKey::OpacRenewalsFor, "opacrenew");
    network.lent(DUE);
    network.write(&format!(
        "UPDATE loans SET branch_id = {only};
         UPDATE items SET home_branch = {only}, holding_branch = {only};
         UPDATE patrons SET branch_id = {only};
         PRAGMA foreign_keys = OFF;
         DELETE FROM branches WHERE id <> {only};"
    ));
    assert_eq!(renewed_by_patron(library, false), (Some(only), only));
}
