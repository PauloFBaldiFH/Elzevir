// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans and holds in a network that keeps its branches apart, through the store, replayed
//! against the recording of `tools/koha-parity/which_branch_rules.pl`
//! (docs/specs/circulation/branch-rules.md, item 11).

use elzevir_app::circulation_rules::RuleBook as _;
use elzevir_app::commands::StaffCommand;
use elzevir_app::loan_simulator::{Answer, Borrower, Lent, SimulatedLoan};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{ProfileCommand, Reach, StaffProfiles};

use super::hold_fees::option;
use super::rule_branches::{DAY, Network, moment, recorded};
use super::*;

/// The network, with an account that works at every branch and one that works at `reach`.
struct Apart {
    network: Network,
    everywhere: StaffId,
    limited: StaffId,
}

impl Apart {
    fn new(dir: &tempfile::TempDir, reach: &[&str]) -> Self {
        let network = Network::new(dir);
        network.library.rules(&[("maxissueqty", "9")]);
        let account = |login: &str, permissions: &[Permission]| {
            let created = submit(
                &network.library.store,
                WriteCommand::Staff(StaffCommand::Create {
                    login: login.to_owned(),
                    password_hash: String::new(),
                    permissions: permissions.iter().copied().collect(),
                }),
            );
            let Ok(WriteOutput::StaffCreated(id)) = created else {
                panic!("expected an account, got {created:?}")
            };
            id
        };
        let desk = [
            Permission::StaffInterface,
            Permission::OperateDesk,
            Permission::Holds,
            Permission::SeePatrons,
            Permission::SeeOtherBranchPatrons,
        ];
        let everywhere = account(
            "gestora",
            &[&desk[..], &[Permission::StaffAccounts]].concat(),
        );
        let limited = account("balcao", &desk);
        let branches = reach.iter().map(|place| network.at(place)).collect();
        let command = ProfileCommand::SetReach {
            staff: limited,
            reach: Reach::Only(branches),
        };
        StaffProfiles::change(&network.library.store, everywhere, command).unwrap();
        network.write("UPDATE staff_settings SET branches_kept_apart = 1");
        Self {
            network,
            everywhere,
            limited,
        }
    }

    fn send(
        &self,
        staff: StaffId,
        command: CirculationCommand,
    ) -> Result<CirculationOutput, CirculationRefusal> {
        let store = &self.network.library.store;
        let sent = store.submit_as(staff.0, WriteCommand::Circulation(command));
        match sent.unwrap().wait() {
            Ok(WriteOutput::Circulation(done)) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// The first Item lent at `desk` by `staff`.
    fn lend(&self, staff: StaffId, desk: &str, confirmed: bool) -> Result<(), CheckoutRefusal> {
        let request = CheckoutRequest {
            patron: self.network.library.patron,
            barcode: "0001".to_owned(),
            desk: self.network.at(desk),
            on_site: false,
            confirmed,
            exception: None,
            keep_loan_period: false,
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
            at: moment(DAY),
        };
        match self.send(staff, CirculationCommand::Checkout(request)) {
            Ok(CirculationOutput::CheckedOut(_)) => Ok(()),
            Err(CirculationRefusal::Checkout(refusal)) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// What the simulator tells `staff` of the same loan at `desk`.
    fn simulated(&self, staff: StaffId, desk: &str) -> Answer {
        (self.network.library.store)
            .simulate(&SimulatedLoan {
                borrower: Borrower::Patron(self.network.library.patron),
                lent: Lent::Item("0001".to_owned()),
                desk: self.network.at(desk),
                by: Some(staff),
                at: moment(DAY),
            })
            .unwrap()
            .unwrap()
            .answer
    }

    /// The Item `barcode` asked for by `staff`, or by the patron, for pickup at `pickup`;
    /// Koha's name of the refusal, or "OK". Nothing stays placed.
    fn hold(&self, staff: Option<StaffId>, barcode: &str, pickup: &str) -> &'static str {
        let command = CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: self.network.library.patron,
            barcode: barcode.to_owned(),
            level: HoldLevel::Item,
            pickup: self.network.at(pickup),
            from: None,
            until: None,
            note: None,
            at: moment(DAY),
            send: None,
            by_patron: staff.is_none(),
        });
        let answer = match staff {
            Some(staff) => self.send(staff, command).map(drop),
            None => match submit(
                &self.network.library.store,
                WriteCommand::Circulation(command),
            ) {
                Ok(_) => Ok(()),
                Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
                other => panic!("{other:?}"),
            },
        };
        self.network.write("DELETE FROM holds");
        match answer {
            Ok(()) => "OK",
            Err(CirculationRefusal::Hold(HoldRefused::Rules(refusal))) => refusal.code(),
            Err(other) => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_item_is_lent_only_at_its_branch_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let apart = Apart::new(&dir, &["home", "holding", "desk"]);
    let patron = apart.network.at("patron");
    let origin = Source::Institution { row_version: 1 };
    for item in ["homebranch", "holdingbranch"] {
        option(&apart.network.library, ChoiceKey::ItemBranch, item);
        let cases = recorded(
            "lend_apart",
            &format!("HomeOrHoldingBranch={item},IndependentBranches=1"),
        );
        assert_eq!(cases.len(), 3);
        for (desk, answer) in cases {
            let refusal = apart.lend(apart.limited, desk, false).unwrap_err();
            let expected = match answer.strip_prefix("refused, Item of ") {
                Some(place) => CheckoutRefusal::Impossible(vec![Impossible::OtherBranchItem {
                    branch: apart.network.at(place),
                    origin,
                }]),
                // The recording leaves out what Koha asks to confirm: the patron's branch.
                None => CheckoutRefusal::NeedsConfirmation(vec![Confirm::OtherBranchPatron {
                    branch: patron,
                    origin,
                }]),
            };
            assert_eq!(refusal, expected, "{item} {desk}");
            let stops = Answer::Stops(CirculationRefusal::Checkout(expected));
            assert_eq!(apart.simulated(apart.limited, desk), stops, "{item} {desk}");
        }
    }
    // The last choice is where the Item is at.
    assert_eq!(apart.lend(apart.limited, "holding", true), Ok(()));
    apart.network.write("DELETE FROM loans");
    // Koha's superlibrarian is the account that works at every branch.
    assert_eq!(apart.simulated(apart.everywhere, "desk"), Answer::Lends);
    assert_eq!(apart.lend(apart.everywhere, "desk", false), Ok(()));
    apart
        .network
        .write("DELETE FROM loans; UPDATE staff_settings SET branches_kept_apart = 0");
    assert_eq!(apart.lend(apart.limited, "desk", false), Ok(()));
}

#[test]
fn a_patron_holds_only_the_items_of_the_own_branch_as_in_koha() {
    let dir = tempfile::tempdir().unwrap();
    let apart = Apart::new(&dir, &["home", "desk"]);
    let library = &apart.network.library;
    library.rules(&[
        ("reservesallowed", "9"),
        ("holds_per_record", "9"),
        ("onshelfholds", "1"),
    ]);
    let choose = |kept: i64, others: bool| {
        apart.network.write(&format!(
            "UPDATE staff_settings SET branches_kept_apart = {kept};
             UPDATE circulation_settings SET hold_other_branches = {}",
            i64::from(others)
        ));
    };
    let both = [Some(apart.limited), Some(apart.everywhere), None];
    for kept in [0, 1] {
        for others in [0, 1] {
            choose(kept, others == 1);
            let control =
                format!("IndependentBranches={kept},canreservefromotherbranches={others}");
            let cases = recorded("hold_apart", &control);
            assert_eq!(cases.len(), 1);
            for (_, answer) in cases {
                for who in both {
                    assert_eq!(apart.hold(who, "0001", "desk"), answer, "{control} {who:?}");
                }
            }
        }
    }
    choose(1, false);
    // An Item of the patron's branch: picked up there, or anywhere when who asks works at
    // every branch; an account that does not work there offers no branch.
    apart.network.write(&format!(
        "UPDATE items SET home_branch = {} WHERE barcode = '0004'",
        apart.network.at("patron").0
    ));
    for (who, pickup, answer) in [
        (None, "patron", "OK"),
        (None, "desk", "pickup"),
        (Some(apart.everywhere), "patron", "OK"),
        (Some(apart.everywhere), "desk", "OK"),
        (Some(apart.limited), "patron", "pickup"),
    ] {
        assert_eq!(apart.hold(who, "0004", pickup), answer, "{who:?} {pickup}");
    }
}
