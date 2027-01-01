// SPDX-License-Identifier: GPL-3.0-or-later
//! What becomes of a hold when the Item set aside for it leaves with someone else, is lost,
//! is sent elsewhere or stops travelling (docs/specs/circulation/holds.md, items 16a and 16b),
//! of an Item that arrives for a hold that is gone (docs/specs/circulation/transfers.md, items
//! 8a and 8b), and of one still on the hold shelf when its hold ends by itself (holds.md, item
//! 26a). These are the audit's probes of findings RES-1, RES-2, RES-7, RES-10 and RES-12 with
//! their assertions inverted.

use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::holds::HoldCancellation;
use elzevir_app::item_list::{ItemListChange, ItemResult, ListLoans, ListSet, ListedOutcome};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::loans::{CheckedOut, LoanDesk as _};
use elzevir_app::pending::CirculationPending as _;
use elzevir_app::transfers::{TransferId, TransferRequest};
use elzevir_app::undo_checkout::UndoCheckout;
use elzevir_app::waiting_holds::{CollectWaitingHold, CollectedDestination};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::checkin::{Destination, TransferReason};
use elzevir_domain::hold::HoldMatch;

use super::*;

/// The library of [`library`] with a second branch, where `Bia` picks up, and an Item of the
/// Central branch.
pub(super) struct Network {
    pub(super) library: Library,
    pub(super) annex: BranchId,
    pub(super) ana: PatronId,
    pub(super) bia: PatronId,
}

pub(super) fn day(day: u8) -> jiff::Zoned {
    format!("2026-11-{day:02}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

pub(super) fn network() -> Network {
    let library = library(Some("1"));
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B2".to_owned(),
            name: "Annex".to_owned(),
        }])),
    )
    .unwrap();
    let codes = library.store.codes().unwrap();
    let annex = codes
        .branches
        .iter()
        .find(|branch| branch.name == "Annex")
        .unwrap()
        .id;
    library.item("000A", ItemStatus::default());
    let (ana, bia) = (library.patron("000901"), library.patron("000902"));
    Network {
        library,
        annex,
        ana,
        bia,
    }
}

impl Network {
    pub(super) fn send(&self, command: CirculationCommand) -> CirculationOutput {
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(output)) => output,
            other => panic!("{other:?}"),
        }
    }

    /// Bia's hold on the title, to pick up at `pickup`.
    pub(super) fn hold(&self, pickup: BranchId) -> HoldId {
        self.hold_of(self.bia, pickup)
    }

    fn hold_of(&self, patron: PatronId, pickup: BranchId) -> HoldId {
        let output = self.send(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode: "000A".to_owned(),
            level: HoldLevel::Record,
            pickup,
            from: None,
            until: None,
            note: None,
            at: day(2),
            send: None,
            by_patron: false,
        }));
        let CirculationOutput::HoldPlaced(placed) = output else {
            panic!("{output:?}");
        };
        placed.hold
    }

    fn read(&self, desk: BranchId, on: u8) -> elzevir_app::loans::CheckedIn {
        self.read_copy("000A", desk, on)
    }

    fn read_copy(&self, barcode: &str, desk: BranchId, on: u8) -> elzevir_app::loans::CheckedIn {
        let output = self.send(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk,
            at: day(on),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }));
        let CirculationOutput::CheckedIn(done) = output else {
            panic!("{output:?}");
        };
        done
    }

    /// Sets the Item aside at the Central branch for `hold`: it waits there or travels.
    fn set_aside(&self, hold: HoldId) {
        assert_eq!(self.confirm(hold), Ok(()));
    }

    /// The desk's confirmation that the Item is set aside for `hold`, or why it is refused.
    fn confirm(&self, hold: HoldId) -> Result<(), HoldRefused> {
        let command = CirculationCommand::SetHoldAside(HoldAside {
            hold,
            barcode: "000A".to_owned(),
            desk: self.library.central,
            branch_desk: None,
            at: day(3),
        });
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn lend_to_ana(&self) -> CheckedOut {
        self.lend_to(self.ana)
    }

    pub(super) fn lend_to(&self, patron: PatronId) -> CheckedOut {
        let output = self.send(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: "000A".to_owned(),
            desk: self.library.central,
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: day(4),
        }));
        let CirculationOutput::CheckedOut(lent) = output else {
            panic!("{output:?}");
        };
        lent
    }

    fn undo(&self, lent: &CheckedOut) {
        self.undo_of(self.ana, lent);
    }

    pub(super) fn undo_of(&self, patron: PatronId, lent: &CheckedOut) {
        self.send(CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron,
            desk: self.library.central,
            barcode: "000A".to_owned(),
            loan: lent.loan,
            before: lent.before.clone(),
            reason: DeskException {
                reason: None,
                note: "Wrong book".to_owned(),
                authorized_by: None,
            },
            at: day(4),
        })));
    }

    /// The holds as `state place item last-day`, and the open transfers as `from > to reason`.
    fn state(&self) -> (Vec<String>, Vec<String>) {
        let rows = |sql: &str| -> Vec<String> {
            self.library
                .store
                .readers()
                .read(|c| {
                    c.prepare(sql)?
                        .query_map([], |row| row.get(0))?
                        .collect::<rusqlite::Result<_>>()
                })
                .unwrap()
        };
        (
            rows(
                "SELECT coalesce(found, 'queue') || ' ' || priority || ' '
                        || coalesce(item_id, '-') || ' ' || coalesce(expires_on, '-')
                 FROM holds ORDER BY id",
            ),
            rows(
                "SELECT a.name || ' > ' || b.name || ' ' || t.reason FROM transfers t
                 JOIN branches a ON a.id = t.from_branch JOIN branches b ON b.id = t.to_branch
                 WHERE t.arrived_at IS NULL",
            ),
        )
    }

    fn cancel(&self, hold: HoldId) {
        self.send(CirculationCommand::CancelHold(HoldCancellation {
            patron: self.bia,
            hold,
            reason: None,
            by_patron: false,
            at: day(4),
        }));
    }

    /// The staff mark the Item as lost; whether its hold went back to the queue.
    fn lose(&self) -> bool {
        self.mark(StatusKind::Lost)
    }

    /// The staff give the Item the first status of `kind`; whether its hold went back to the
    /// queue.
    fn mark(&self, kind: StatusKind) -> bool {
        let output = self.send(CirculationCommand::SetItemStatus(ItemStatusChange {
            item: ItemId(1),
            kind,
            from: 0,
            to: 1,
            desk: None,
            at: day(4),
            price: None,
        }));
        let CirculationOutput::ItemStatusChanged(changed) = output else {
            panic!("{output:?}");
        };
        changed.hold_back
    }

    /// The staff change one field of the Item in a batch; whether its hold went back.
    fn in_batch(&self, set: ListSet) -> bool {
        let change = ItemListChange {
            items: vec![ItemId(1)],
            set: vec![set],
            loans: ListLoans::Kept,
            desk: None,
            at: Some(day(4)),
        };
        let command = WriteCommand::Catalog(CatalogCommand::ChangeItemList(Box::new(change)));
        match submit(&self.library.store, command) {
            Ok(WriteOutput::Catalog(CatalogOutput::ItemListChanged(outcomes))) => {
                match &outcomes[..] {
                    [
                        ListedOutcome {
                            result: ItemResult::Changed { circulation, .. },
                            ..
                        },
                    ] => circulation.hold_back,
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        }
    }

    /// The staff send the Item and ignore its hold; whether the hold went back to the queue.
    fn send_by_hand(&self, from: BranchId, to: BranchId) -> bool {
        let output = self.send(CirculationCommand::Transfer(TransferRequest {
            barcode: "000A".to_owned(),
            from,
            to,
            ignore_hold: true,
            at: day(4),
        }));
        let CirculationOutput::Transferred(done) = output else {
            panic!("{output:?}");
        };
        done.hold_back
    }

    /// The staff cancel the open transfer; whether its hold went back to the queue.
    fn stop_the_trip(&self) -> bool {
        let trip = self
            .library
            .store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM transfers WHERE arrived_at IS NULL",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        let output = self.send(CirculationCommand::CancelTransfer(TransferId(trip)));
        let CirculationOutput::TransferCancelled { hold_back } = output else {
            panic!("{output:?}");
        };
        hold_back
    }

    fn left(&self) -> Vec<String> {
        let left = self.library.store.left_on_hold_shelf(None).unwrap();
        left.iter()
            .map(|item| {
                let barcode = item.barcode.as_deref().unwrap_or("-");
                format!("{barcode} {} {}", item.at, item.since)
            })
            .collect()
    }
}

const NONE: [&str; 0] = [];

#[test]
fn the_hold_of_someone_else_goes_back_to_the_queue_with_the_checkout() {
    let network = network();
    let hold = network.hold(network.library.central);
    network.set_aside(hold);
    let waiting = network.state();
    assert_eq!(waiting.0, ["W 0 1 2026-11-10"]);

    let lent = network.lend_to_ana();
    assert_eq!(network.state().0, ["queue 1 - -"]);
    // The hourly run finds nothing to cancel, and nothing to charge, while the Item is out.
    let run = network.send(CirculationCommand::ExpireHolds { at: day(20) });
    assert!(
        matches!(run, CirculationOutput::HoldsExpired { cancelled: 0, .. }),
        "{run:?}"
    );
    network.undo(&lent);
    assert_eq!(network.state(), waiting);

    // Without the undo, the next return finds the hold.
    network.lend_to_ana();
    let back = network.read(network.library.central, 5);
    assert_eq!(back.hold.unwrap().pickup, network.library.central);
}

#[test]
fn a_checkout_ends_the_trip_of_the_item_and_its_undo_brings_it_back() {
    let network = network();
    let hold = network.hold(network.annex);
    network.set_aside(hold);
    let travelling = network.state();
    assert_eq!(travelling.0, ["T 0 1 -"]);
    assert_eq!(travelling.1, ["Central > Annex Reserve"]);

    let lent = network.lend_to_ana();
    assert_eq!(network.state().0, ["queue 1 - -"]);
    assert_eq!(
        network.state().1,
        NONE,
        "nothing is on its way to the Annex"
    );
    network.undo(&lent);
    assert_eq!(network.state(), travelling);
}

#[test]
fn an_item_that_arrives_for_a_hold_that_is_gone_goes_home() {
    let network = network();
    let hold = network.hold(network.annex);
    network.set_aside(hold);
    network.cancel(hold);
    let arrived = network.read(network.annex, 5);
    assert_eq!(
        arrived.destination,
        Destination::Sent {
            to: network.library.central,
            reason: TransferReason::ReturnToHome,
        }
    );
    assert_eq!(network.state().1, ["Annex > Central ReturnToHome"]);
}

#[test]
fn an_item_lost_sent_away_or_stopped_gives_its_hold_back_and_says_so() {
    let network = network();
    let (here, there) = (network.library.central, network.annex);
    let hold = network.hold(here);
    network.set_aside(hold);
    assert!(network.send_by_hand(here, there));
    assert_eq!(network.state().0, ["queue 1 - -"]);
    assert_eq!(network.state().1, ["Central > Annex Manual"]);
    assert!(!network.stop_the_trip(), "no hold travelled with it");

    // Set aside at the Annex, the Item travels to the hold's own branch, even sent by hand.
    network.send(CirculationCommand::SetHoldAside(HoldAside {
        hold,
        barcode: "000A".to_owned(),
        desk: there,
        branch_desk: None,
        at: day(5),
    }));
    assert!(!network.send_by_hand(there, here));
    assert_eq!(network.state().0, ["T 0 1 -"]);
    assert!(network.stop_the_trip());
    assert_eq!(network.state().0, ["queue 1 - -"]);

    network.set_aside(hold);
    assert!(network.lose());
    assert_eq!(network.state().0, ["queue 1 - -"]);
}

#[test]
fn an_item_withdrawn_gives_its_hold_back_and_another_copy_answers_it() {
    let network = network();
    let here = network.library.central;
    network.library.item("000B", ItemStatus::default());
    let hold = network.hold(here);
    network.set_aside(hold);
    assert!(!network.mark(StatusKind::Damaged), "damaged keeps its hold");
    assert_eq!(network.state().0, ["W 0 1 2026-11-10"]);

    assert!(network.mark(StatusKind::Withdrawn));
    assert_eq!(network.state().0, ["queue 1 - -"]);
    let other = network.read_copy("000B", here, 5);
    assert_eq!(other.hold.unwrap().found, HoldMatch::Reserved(hold));
}

#[test]
fn an_item_withdrawn_on_its_way_gives_its_hold_back_and_still_travels() {
    let network = network();
    let hold = network.hold(network.annex);
    network.set_aside(hold);
    assert!(network.mark(StatusKind::Withdrawn));
    assert_eq!(network.state().0, ["queue 1 - -"]);
    assert_eq!(network.state().1, ["Central > Annex Reserve"]);
}

#[test]
fn a_batch_that_takes_an_item_out_of_circulation_gives_its_hold_back() {
    for (set, back) in [
        (ListSet::Withdrawn(1), true),
        (ListSet::NotForLoan(1), true),
        (ListSet::Damaged(1), false),
    ] {
        let network = network();
        let hold = network.hold(network.library.central);
        network.set_aside(hold);
        assert_eq!(network.in_batch(set.clone()), back, "{set:?}");
        let queue = if back {
            "queue 1 - -"
        } else {
            "W 0 1 2026-11-10"
        };
        assert_eq!(network.state().0, [queue], "{set:?}");
    }
}

#[test]
fn a_late_confirmation_leaves_an_item_that_no_longer_serves() {
    // Two desks read the Item in and it is offered to Bia; the other desk was faster.
    let taken = network();
    let here = taken.library.central;
    let (bia, ana) = (taken.hold(here), taken.hold_of(taken.ana, here));
    taken.set_aside(ana);
    assert_eq!(taken.confirm(bia), Err(HoldRefused::ItemForAnother));
    assert_eq!(taken.state().0, ["queue 1 - -", "W 0 1 2026-11-10"]);
    // The one it waits for is confirmed again as before.
    taken.set_aside(ana);

    for (set, refusal) in [
        (ListSet::Withdrawn(1), HoldRefused::ItemWithdrawn),
        (ListSet::Lost(1), HoldRefused::ItemLost),
        (ListSet::NotForLoan(1), HoldRefused::ItemOutOfUse),
    ] {
        let network = network();
        let hold = network.hold(network.library.central);
        assert!(!network.in_batch(set), "no hold had it");
        assert_eq!(network.confirm(hold), Err(refusal));
        assert_eq!(network.state().0, ["queue 1 - -"]);
    }
}

#[test]
fn a_library_that_keeps_lost_items_lost_at_the_return_sets_them_aside() {
    let network = network();
    network
        .library
        .choose(ChoiceKey::BlockLostReturns, ChoiceValue::Boolean(true));
    let hold = network.hold(network.library.central);
    network.in_batch(ListSet::Lost(1));
    network.set_aside(hold);
}

/// A hold waiting at the Annex that the hourly run ended.
fn expired_at_the_annex() -> Network {
    let network = network();
    network
        .library
        .choose(ChoiceKey::ExpireWaitingHolds, ChoiceValue::Boolean(true));
    let hold = network.hold(network.annex);
    network.set_aside(hold);
    // The Annex reads it as it arrives, and puts it on the hold shelf.
    network.read(network.annex, 4);
    network.send(CirculationCommand::SetHoldAside(HoldAside {
        hold,
        barcode: "000A".to_owned(),
        desk: network.annex,
        branch_desk: None,
        at: day(4),
    }));
    assert_eq!(network.left(), NONE);
    let run = network.send(CirculationCommand::ExpireHolds { at: day(20) });
    let CirculationOutput::HoldsExpired { left, .. } = &run else {
        panic!("{run:?}");
    };
    assert_eq!(left, &[ItemId(1)]);
    network
}

#[test]
fn a_book_whose_hold_ended_by_itself_is_to_collect_until_it_is_read() {
    let network = expired_at_the_annex();
    assert_eq!(network.left(), ["000A Annex 2026-11-20"]);
    let counted = |branch: Option<BranchId>| {
        let work = network.library.store.circulation_work(
            elzevir_app::staff::StaffId(1),
            &day(20),
            branch,
        );
        work.unwrap().left_on_hold_shelf
    };
    assert_eq!(counted(None), 1);
    assert_eq!(counted(Some(network.annex)), 1);
    assert_eq!(counted(Some(network.library.central)), 0);

    // A later run that ends nothing changes nothing; the check-in takes it off the list.
    network.send(CirculationCommand::ExpireHolds { at: day(21) });
    assert_eq!(network.left(), ["000A Annex 2026-11-20"]);
    network.read(network.annex, 21);
    assert_eq!(network.left(), NONE);
    assert_eq!(network.state().1, ["Annex > Central ReturnToHome"]);
}

#[test]
fn the_field_of_the_hold_shelf_collects_it_too() {
    let network = expired_at_the_annex();
    let collect = || {
        CirculationCommand::CollectWaitingHold(CollectWaitingHold {
            barcode: "000A".to_owned(),
            at: day(21),
        })
    };
    let output = network.send(collect());
    let CirculationOutput::WaitingHoldCollected(done) = output else {
        panic!("{output:?}");
    };
    assert_eq!(done.hold, None);
    assert_eq!(
        done.destination,
        CollectedDestination::Transfer {
            to: network.library.central
        }
    );
    assert_eq!(network.left(), NONE);
    assert_eq!(network.state().1, ["Annex > Central CancelReserve"]);
    let again = submit(&network.library.store, WriteCommand::Circulation(collect()));
    assert!(
        matches!(
            again,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::NoWaitingHold)
            )))
        ),
        "{again:?}"
    );
}

impl Network {
    /// The hold and the open transfers as the recorder writes them.
    fn described(&self) -> (String, String) {
        let one = |sql: &str| -> String {
            self.library
                .store
                .readers()
                .read(|c| c.query_row(sql, [], |row| row.get(0)))
                .unwrap()
        };
        (
            one(
                "SELECT coalesce((SELECT coalesce(found, 'queue') || ' ' || priority
                        || CASE WHEN item_id IS NULL THEN ' title' ELSE ' item' END
                        || CASE WHEN waiting_since IS NULL THEN ' -' ELSE ' since' END
                        || CASE WHEN expires_on IS NULL THEN ' -' ELSE ' until' END
                     FROM holds), 'gone')",
            ),
            one(
                "SELECT coalesce(group_concat(CASE from_branch WHEN 1 THEN 'here' ELSE 'there' END
                        || ' > ' || CASE to_branch WHEN 1 THEN 'here' ELSE 'there' END
                        || ' ' || reason, ', '), '-')
                 FROM transfers WHERE arrived_at IS NULL",
            ),
        )
    }
}

/// What `tools/koha-parity/hold_item_gone.pl` recorded on the Koha oracle, case by case. For
/// the last three, DEV-0073, Koha leaves the hold as it was.
#[test]
fn a_hold_whose_item_goes_is_left_as_in_koha() {
    let recorded = include_str!("../data/koha-hold-item-gone-oracle.tsv");
    let mut compared = 0;
    for line in recorded.lines().filter(|line| !line.starts_with('#')) {
        let row: Vec<&str> = line.split('\t').collect();
        let [name, pickup, steps, koha @ ..] = row.as_slice() else {
            panic!("{line}");
        };
        let network = network();
        let (here, there) = (network.library.central, network.annex);
        let hold = network.hold(if *pickup == "here" { here } else { there });
        network.set_aside(hold);
        let mut sent = "-";
        for step in steps.split(", ") {
            let mut read = |desk: BranchId| {
                sent = match network.read(desk, 5).destination {
                    Destination::Sent { to, .. } if to == here => "here",
                    Destination::Sent { .. } => "there",
                    _ => "-",
                };
            };
            match step {
                "lend revert" => drop(network.lend_to_ana()),
                "back" => read(here),
                "arrive" => read(there),
                "cancel" => network.cancel(hold),
                "lose" => drop(network.lose()),
                "send" => drop(network.send_by_hand(here, there)),
                "stop" => drop(network.stop_the_trip()),
                other => panic!("{other}"),
            }
        }
        let (holds, transfers) = network.described();
        let hold_wanted = if ["lose", "send", "stop"].contains(steps) {
            "queue 1 title - -"
        } else {
            koha[0]
        };
        assert_eq!(
            [holds.as_str(), transfers.as_str(), sent],
            [hold_wanted, koha[1], koha[2]],
            "{name}"
        );
        compared += 1;
    }
    assert_eq!(compared, 8);
}

/// Koha leaves the hold with an Item withdrawn or made not for loan, and offers it no other copy;
/// here it goes back to the queue (DEV-0073).
#[test]
fn a_hold_whose_item_leaves_circulation_goes_back_where_koha_keeps_it() {
    let recorded = include_str!("../data/koha-audit-code-cases.tsv");
    let mut compared = 0;
    for line in recorded.lines().filter(|line| line.starts_with("held\t")) {
        let row: Vec<&str> = line.split('\t').collect();
        let [_, state, change, found, priority, item, other, ..] = row.as_slice() else {
            panic!("{line}");
        };
        assert_eq!([found, priority, item], [state, &"0", &"first"], "{line}");
        assert_eq!(*other, "not offered", "{line}");
        let set = match *change {
            "withdrawn=1" => ListSet::Withdrawn(1),
            "notforloan=1" => ListSet::NotForLoan(1),
            // Nothing changes, so the hold keeps its Item in both.
            "withdrawn=0" => continue,
            other => panic!("{other}"),
        };
        let network = network();
        let pickup = if *state == "W" {
            network.library.central
        } else {
            network.annex
        };
        let hold = network.hold(pickup);
        network.set_aside(hold);
        assert!(network.state().0[0].starts_with(state), "{line}");
        assert!(network.in_batch(set), "{line}");
        assert_eq!(network.state().0, ["queue 1 - -"], "{line}");
        compared += 1;
    }
    assert_eq!(compared, 4);
}
