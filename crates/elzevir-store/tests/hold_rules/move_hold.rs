// SPDX-License-Identifier: GPL-3.0-or-later
//! The queue of a title and moving a hold in it (docs/specs/circulation/holds.md, items 52
//! to 58; evolution item W2-21), against `koha-move-hold.tsv`, recorded on the oracle by
//! `tools/koha-parity/move_hold.pl`.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::hold_queue::{HoldMove, HoldMoved, MoveReasonRefusal};
use elzevir_app::holds::{HoldSuspensionRequest, Suspension, SuspensionChange};
use elzevir_app::loans::LoanDesk;
use elzevir_app::trail::{TrailReader, What, describe};
use elzevir_domain::hold::{Found, HoldMatch};
use elzevir_domain::hold_queue::QueueMoveRefusal;

use super::*;

const RECORDED: &str = include_str!("koha-move-hold.tsv");
const REASON: &str = "Prova na segunda-feira";

/// The recording's queue: W waits for pickup with the first Item, and A, B, C, D follow at
/// 1 to 4, C suspended. A second Item is on loan.
struct Queue {
    library: Library,
    holds: Vec<(char, PatronId, HoldId)>,
}

impl Queue {
    fn new() -> Self {
        let library = library(Some("1"));
        for barcode in ["0001", "0002"] {
            library.item(barcode, ItemStatus::default());
        }
        let borrower = library.patron("0");
        library.lend(borrower, "0001");
        library.lend(borrower, "0002");
        let mut holds = Vec::new();
        for name in ['W', 'A', 'B', 'C', 'D'] {
            let patron = library.patron(&name.to_string());
            library
                .hold(patron, "0002", HoldLevel::Record, false)
                .unwrap();
            let hold = library
                .store
                .holds(patron, date(2026, 11, 20))
                .unwrap()
                .first()
                .unwrap()
                .id;
            if name == 'W' {
                library.give_back_and_set_aside("0001");
            }
            if name == 'C' {
                submit(
                    &library.store,
                    WriteCommand::Circulation(CirculationCommand::SuspendHold(
                        HoldSuspensionRequest {
                            patron,
                            hold,
                            change: SuspensionChange::Suspend(Suspension::Indefinite),
                        },
                    )),
                )
                .unwrap();
            }
            holds.push((name, patron, hold));
        }
        Self { library, holds }
    }

    fn of(&self, name: char) -> (PatronId, HoldId) {
        let (_, patron, hold) = self
            .holds
            .iter()
            .find(|(named, _, _)| *named == name)
            .unwrap();
        (*patron, *hold)
    }

    /// `W0 A1 B2 C3 D4`: each hold with its position on its patron's record.
    fn positions(&self) -> String {
        let mut at: Vec<(u32, char)> = self
            .holds
            .iter()
            .map(|(name, patron, _)| {
                let holds = self
                    .library
                    .store
                    .holds(*patron, date(2026, 11, 20))
                    .unwrap();
                (holds.first().unwrap().priority, *name)
            })
            .collect();
        at.sort_unstable();
        let shown: Vec<_> = at
            .into_iter()
            .map(|(position, name)| format!("{name}{position}"))
            .collect();
        shown.join(" ")
    }

    fn move_to(
        &self,
        name: char,
        (from, to): (u32, u32),
        reason: &str,
    ) -> Result<HoldMoved, HoldRefused> {
        match submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::MoveHold(HoldMove {
                hold: self.of(name).1,
                from,
                to,
                reason: reason.to_owned(),
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldMoved(moved))) => Ok(moved),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
                refusal,
            )))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    /// The hold that the Item on loan answers when it comes back.
    fn check_in(&self) -> char {
        let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) = submit(
            &self.library.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: "0002".to_owned(),
                desk: self.library.central,
                at: AT.parse().unwrap(),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        ) else {
            panic!("not checked in");
        };
        let HoldMatch::Reserved(hold) = done.hold.unwrap().found else {
            panic!("not a queued hold");
        };
        self.holds
            .iter()
            .find_map(|(name, _, id)| (*id == hold).then_some(*name))
            .unwrap()
    }
}

#[test]
fn each_move_leaves_the_queue_and_the_next_check_in_as_koha_does() {
    let names = ['A', 'B', 'C', 'D'];
    let mut compared = 0;
    for line in RECORDED.lines().filter(|line| line.starts_with("move\t")) {
        let fields: Vec<_> = line.split('\t').collect();
        let [_, from, to, queue, answers] = fields[..] else {
            panic!("{line}");
        };
        let (from, to): (u32, u32) = (from.parse().unwrap(), to.parse().unwrap());
        let library = Queue::new();
        assert_eq!(library.positions(), "W0 A1 B2 C3 D4");
        let moved = library.move_to(names[from as usize - 1], (from, to), REASON);
        match to {
            // Koha's REST API takes a position past the end as the last one.
            9 => assert_eq!(
                moved,
                Err(QueueMoveRefusal::NoSuchPosition { last: 4 }.into()),
                "{line}"
            ),
            _ if to == from => assert_eq!(
                moved,
                Err(QueueMoveRefusal::SamePosition { position: to }.into()),
                "{line}"
            ),
            _ => assert!(moved.is_ok(), "{line}: {moved:?}"),
        }
        if to != 9 {
            assert_eq!(library.positions(), queue, "{line}");
            assert_eq!(library.check_in().to_string(), answers, "{line}");
        }
        compared += 1;
    }
    assert_eq!(compared, 20);
}

#[test]
fn a_move_without_a_reason_or_from_an_old_screen_changes_nothing() {
    let queue = Queue::new();
    assert_eq!(
        queue.move_to('B', (2, 1), "  "),
        Err(MoveReasonRefusal::Missing.into())
    );
    assert_eq!(
        queue.move_to('B', (2, 1), &"x".repeat(201)),
        Err(MoveReasonRefusal::TooLong.into())
    );
    assert_eq!(
        queue.move_to('B', (3, 1), REASON),
        Err(QueueMoveRefusal::Elsewhere { now: 2 }.into())
    );
    // Waiting for pickup, it left the queue.
    assert_eq!(
        queue.move_to('W', (0, 1), REASON),
        Err(QueueMoveRefusal::NotInQueue.into())
    );
    assert_eq!(queue.positions(), "W0 A1 B2 C3 D4");
}

#[test]
fn the_history_of_the_hold_moved_and_of_those_it_passed_says_so() {
    let queue = Queue::new();
    let moved = queue.move_to('C', (3, 1), REASON).unwrap();
    let id = |name| queue.of(name).1;
    assert_eq!(moved.patron, queue.of('C').0);
    assert_eq!(moved.passed, [id('A'), id('B')]);
    let store = &queue.library.store;
    let last = |entity, id| {
        let trail = store.trail(entity, id, 0, 5).unwrap();
        describe(trail.entries.first().unwrap(), None)
    };
    let line = What::MovedInQueue {
        hold: id('C').0,
        from: 3,
        to: 1,
        reason: REASON.to_owned(),
    };
    assert_eq!(last(AuditEntity::Patron, queue.of('C').0.0), line);
    for name in ['A', 'B', 'C'] {
        assert_eq!(last(AuditEntity::Hold, id(name).0), line, "{name}");
    }
    assert_ne!(last(AuditEntity::Hold, id('D').0), line);
    // The hold it passed is not one of the moved hold's patron.
    let shares = |hold, patron| {
        store
            .shares(
                (AuditEntity::Hold, id(hold).0),
                (AuditEntity::Patron, queue.of(patron).0.0),
            )
            .unwrap()
    };
    assert!(shares('C', 'C'));
    assert!(shares('A', 'A'));
    assert!(!shares('A', 'C'));
}

#[test]
fn the_queue_is_read_with_its_items_and_the_titles_with_their_counts() {
    let queue = Queue::new();
    let store = &queue.library.store;
    let instance = queue.library.instance;
    queue.library.item(
        "0003",
        ItemStatus {
            lost: 1,
            ..ItemStatus::default()
        },
    );
    let read = store.title_queue(instance).unwrap().unwrap();
    assert_eq!(read.title, "Dom Casmurro");
    let order: Vec<_> = read
        .queue
        .iter()
        .map(|hold| (hold.position, hold.hold))
        .collect();
    let id = |name| queue.of(name).1;
    assert_eq!(
        order,
        [(1, id('A')), (2, id('B')), (3, id('C')), (4, id('D'))]
    );
    assert_eq!(
        read.queue.get(2).unwrap().suspended,
        Some(Suspension::Indefinite)
    );
    let [aside] = &read.set_aside[..] else {
        panic!("{:?}", read.set_aside);
    };
    assert_eq!(aside.hold, id('W'));
    assert_eq!(aside.found, Some(Found::Waiting));
    assert_eq!(aside.barcode.as_deref(), Some("0001"));
    let [copies] = &read.copies[..] else {
        panic!("{:?}", read.copies);
    };
    assert_eq!(copies.branch, "Central");
    // One waits for its patron, one is on loan, one is lost.
    assert_eq!(
        (copies.on_shelf, copies.out, copies.out_of_circulation),
        (0, 2, 1)
    );
    assert_eq!(read.in_circulation(), 2);

    let titles = store.queued_titles().unwrap();
    let [title] = &titles.titles[..] else {
        panic!("{titles:?}");
    };
    assert_eq!(
        (title.instance, title.queued, title.copies, title.oldest),
        (instance, 4, 2, date(2026, 11, 20))
    );
    assert!(store.title_queue(InstanceId(9999)).unwrap().is_none());
}
