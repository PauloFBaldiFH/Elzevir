// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks of a branch and the one where a hold waits
//! (docs/specs/circulation/branch-desks.md).

use elzevir_app::branch_desks::{BranchDeskChange, BranchDeskId, BranchDeskRefusal};
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
use elzevir_app::loans::{CheckedIn, LoanDesk as _};
use elzevir_app::notices::NoticeQueue as _;
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};

use super::item_gone::{Network, day, network};
use super::*;

impl Network {
    fn desk(&self, change: BranchDeskChange) -> Result<BranchDeskId, BranchDeskRefusal> {
        let command = CirculationCommand::ChangeBranchDesk(change);
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(CirculationOutput::BranchDeskChanged(done))) => {
                Ok(done.desk)
            }
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::BranchDesk(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn new_desk(&self, branch: BranchId, name: &str) -> BranchDeskId {
        let name = name.to_owned();
        self.desk(BranchDeskChange::Create { branch, name })
            .unwrap()
    }

    /// The Item read at the staff desk of `branch`, from a computer at `desk`.
    fn read_at(&self, branch: BranchId, desk: Option<BranchDeskId>, on: u8) -> CheckedIn {
        let output = self.send(CirculationCommand::Checkin(CheckinRequest {
            barcode: "000A".to_owned(),
            desk: branch,
            at: day(on),
            returned: None,
            at_desk: true,
            parts_checked: false,
            fill_hold: true,
            branch_desk: desk,
        }));
        let CirculationOutput::CheckedIn(done) = output else {
            panic!("{output:?}");
        };
        done
    }

    fn aside_at(&self, hold: HoldId, desk: Option<BranchDeskId>) {
        self.send(CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: "000A".to_owned(),
            desk: self.library.central,
            branch_desk: desk,
            at: day(3),
        }));
    }

    /// Where `patron` picks up, as their record says it.
    fn pickup(&self, patron: PatronId) -> String {
        let holds = self.library.store.holds(patron, date(2026, 11, 5)).unwrap();
        holds.first().unwrap().pickup.clone()
    }
}

#[test]
fn a_desk_has_a_name_of_its_own_in_its_branch() {
    let network = network();
    let (here, there) = (network.library.central, network.annex);
    let ground = network.new_desk(here, " Térreo ");
    network.new_desk(there, "Térreo");
    let create = |branch, name: &str| {
        let name = name.to_owned();
        network.desk(BranchDeskChange::Create { branch, name })
    };
    assert_eq!(
        create(here, "TÉRREO"),
        Err(BranchDeskRefusal::NameTaken("TÉRREO".to_owned()))
    );
    assert_eq!(create(here, "  "), Err(BranchDeskRefusal::BadName));
    assert_eq!(
        create(BranchId(99), "Mezanino"),
        Err(BranchDeskRefusal::UnknownBranch)
    );
    let upper = network.new_desk(here, "Primeiro andar");
    let rename = |desk, name: &str| {
        let name = name.to_owned();
        network.desk(BranchDeskChange::Rename { desk, name })
    };
    assert_eq!(rename(ground, "TÉRREO"), Ok(ground), "its own name");
    assert_eq!(
        rename(upper, "térreo"),
        Err(BranchDeskRefusal::NameTaken("térreo".to_owned()))
    );
    assert_eq!(network.desk(BranchDeskChange::Delete(upper)), Ok(upper));
    assert_eq!(
        network.desk(BranchDeskChange::Delete(upper)),
        Err(BranchDeskRefusal::UnknownDesk)
    );
    assert_eq!(rename(upper, "X"), Err(BranchDeskRefusal::UnknownDesk));
    let desks = network.library.store.branch_desks().unwrap();
    let names: Vec<_> = desks.iter().map(|desk| desk.name.as_str()).collect();
    assert_eq!(names, ["Térreo", "TÉRREO"], "the Annex comes first");
}

#[test]
fn a_hold_waits_at_the_desk_that_put_it_aside_and_moves_with_the_item() {
    let network = network();
    let (here, there) = (network.library.central, network.annex);
    let ground = network.new_desk(here, "Térreo");
    let upper = network.new_desk(here, "Primeiro andar");
    let abroad = network.new_desk(there, "Balcão");
    let hold = network.hold(here);

    // A desk of another branch is not written, and the hold waits all the same.
    network.aside_at(hold, Some(abroad));
    assert_eq!(network.pickup(network.bia), "Central");
    network.aside_at(hold, Some(ground));
    assert_eq!(network.pickup(network.bia), "Central, Térreo");
    network.read_at(here, None, 4);
    assert_eq!(network.pickup(network.bia), "Central, Térreo");
    network.read_at(here, Some(upper), 4);
    assert_eq!(network.pickup(network.bia), "Central, Primeiro andar");
    let store = &network.library.store;
    let waiting = store.waiting_holds(None).unwrap();
    assert_eq!(waiting.first().unwrap().pickup, "Central, Primeiro andar");
    let slip = store.hold_slip(hold).unwrap().unwrap();
    assert_eq!(slip.pickup, "Central, Primeiro andar");

    // The desk deleted, the hold goes on waiting at the branch.
    let gone = network.send(CirculationCommand::ChangeBranchDesk(
        BranchDeskChange::Delete(upper),
    ));
    assert!(
        matches!(gone, CirculationOutput::BranchDeskChanged(done) if done.left_without == 1),
        "{gone:?}"
    );
    assert_eq!(network.pickup(network.bia), "Central");
}

#[test]
fn a_checkout_undone_gives_the_hold_back_at_its_desk() {
    let network = network();
    let here = network.library.central;
    let ground = network.new_desk(here, "Térreo");
    let hold = network.hold(here);
    network.aside_at(hold, Some(ground));
    let lent = network.lend_to(network.bia);
    network.undo_of(network.bia, &lent);
    assert_eq!(network.pickup(network.bia), "Central, Térreo");

    // The desk deleted while the Item was out: the hold waits at the branch.
    let lent = network.lend_to(network.bia);
    network.desk(BranchDeskChange::Delete(ground)).unwrap();
    network.undo_of(network.bia, &lent);
    assert_eq!(network.pickup(network.bia), "Central");
}

#[test]
fn the_desk_is_forgotten_when_the_item_leaves_the_shelf() {
    let network = network();
    let here = network.library.central;
    let ground = network.new_desk(here, "Térreo");
    let hold = network.hold(here);
    network.aside_at(hold, Some(ground));
    network.lend_to_ana();
    assert_eq!(network.pickup(network.bia), "Central", "back in the queue");

    // Set aside for another branch, it travels and waits nowhere yet.
    let network = self::network();
    let ground = network.new_desk(network.library.central, "Térreo");
    let abroad = network.new_desk(network.annex, "Balcão");
    let hold = network.hold(network.annex);
    network.aside_at(hold, Some(ground));
    assert_eq!(network.pickup(network.bia), "Annex");
    network
        .library
        .choose(ChoiceKey::FillHoldsAtCheckin, ChoiceValue::Boolean(true));
    network.read_at(network.annex, Some(abroad), 5);
    assert_eq!(network.pickup(network.bia), "Annex, Balcão");
}

#[test]
fn the_next_hold_waits_at_the_desk_of_the_one_that_expired() {
    let network = network();
    let here = network.library.central;
    for choice in [ChoiceKey::ExpireWaitingHolds, ChoiceKey::PassExpiredHoldOn] {
        network.library.choose(choice, ChoiceValue::Boolean(true));
    }
    let ground = network.new_desk(here, "Térreo");
    let hold = network.hold(here);
    network.send(CirculationCommand::PlaceHold(HoldRequest {
        exception: None,
        patron: network.ana,
        barcode: "000A".to_owned(),
        level: HoldLevel::Record,
        pickup: here,
        from: None,
        until: None,
        note: None,
        at: day(2),
        send: None,
        by_patron: false,
    }));
    network.aside_at(hold, Some(ground));
    network.send(CirculationCommand::ExpireHolds { at: day(20) });
    assert_eq!(network.pickup(network.ana), "Central, Térreo");
}

#[test]
fn the_notice_says_the_desk_the_hold_is_at_when_it_goes_out() {
    let network = network();
    let here = network.library.central;
    let notices = DueNotices {
        hold: Some(DueNotice {
            digest: false,
            by: Transports {
                email: true,
                sms: false,
            },
        }),
        ..DueNotices::default()
    };
    submit(
        &network.library.store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: network.bia,
            notices,
            read: None,
        }),
    )
    .unwrap();
    let ground = network.new_desk(here, "Térreo");
    let upper = network.new_desk(here, "Primeiro andar");
    let hold = network.hold(here);
    network.aside_at(hold, Some(ground));
    network.read_at(here, Some(upper), 4);
    let store = &network.library.store;
    let queue = [
        store.pending_emails(10).unwrap(),
        store
            .pending_prints(elzevir_app::staff::StaffId(1), 10)
            .unwrap(),
    ]
    .concat();
    let desks: Vec<_> = queue
        .iter()
        .flat_map(|notice| &notice.items)
        .map(|item| item.desk.as_deref())
        .collect();
    assert_eq!(desks, [Some("Primeiro andar")]);
}
