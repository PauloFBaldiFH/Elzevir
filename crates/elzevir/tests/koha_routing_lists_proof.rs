// SPDX-License-Identifier: GPL-3.0-or-later
//! Routing lists proved on Koha's own rows (docs/specs/serials/routing-lists.md, item 23):
//! `switch-from-koha` on the fictional subscription recorded on the oracle by
//! `tools/koha-parity/serials_routing.pl`, then each change Koha's routing list pages made
//! sent here as the same command. After each step the list must hold Koha's patrons in
//! Koha's order with Koha's note; the slip must name Koha's branch and patrons, and the
//! holds it places must leave the record's queue as Koha left it.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

use elzevir_app::routing_lists::{RoutingChange, RoutingListCommand, RoutingLists};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::Date;
use jiff::tz::TimeZone;

const RECORDING: &str = include_str!("data/koha-routing-lists-oracle.sql");

/// The one preference the switch needs and the recording, made of the routing tables
/// only, does not carry: Koha's `PreserveSerialNotes` as the oracle has it.
const PREFERENCES: &str = "CREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, \
                           `value` mediumtext);\n\
                           INSERT INTO `systempreferences` VALUES ('PreserveSerialNotes','1');\n";

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A hold in the record's queue: card number, priority, pickup branch name, whether it
/// is for one Item, and Koha's `found`.
type Hold = (String, i64, String, bool, String);

/// One change of Koha's routing list pages, by card number.
#[derive(Debug)]
enum Step {
    Add(Vec<String>),
    Move(String, u32),
    Remove(String),
    Note(String),
    Slip,
    Delete,
}

/// What Koha showed after a step.
#[derive(Debug, Default)]
struct After {
    /// The list's card numbers, each with Koha's ranking.
    list: Vec<(String, i64)>,
    note: String,
    /// The patrons already on the list whom an addition left out.
    refused: usize,
    slip_branch: Option<String>,
    slip: Vec<String>,
    holds: Vec<Hold>,
}

/// What the oracle recorded.
#[derive(Debug, Default)]
struct Recording {
    recorded: Option<Date>,
    koha_subscription: String,
    steps: Vec<Step>,
    /// What Koha showed after each step; step 0 is the dump as switched.
    after: BTreeMap<usize, After>,
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let Some(comment) = line.strip_prefix("-- ") else {
            continue;
        };
        let fields: Vec<&str> = comment.split('\t').collect();
        let mut head = fields[0].split(' ');
        let (kind, step) = (head.next().unwrap(), head.next().unwrap_or_default());
        let values = || fields[1..].iter().map(|value| (*value).to_owned());
        let number: usize = step.parse().unwrap_or_default();
        match kind {
            "recorded" => recording.recorded = Some(step.parse().unwrap()),
            "subscription" => step.clone_into(&mut recording.koha_subscription),
            "step" => recording.steps.push(match fields[1] {
                "add" => Step::Add(values().skip(1).collect()),
                "move" => Step::Move(fields[2].to_owned(), fields[3].parse().unwrap()),
                "remove" => Step::Remove(fields[2].to_owned()),
                "note" => Step::Note(fields[2].to_owned()),
                "slip" => Step::Slip,
                "delete" => Step::Delete,
                other => panic!("unknown step {other}"),
            }),
            "list" | "note" | "refused" | "slip-branch" | "slip" | "hold" => {
                read_after(recording.after.entry(number).or_default(), kind, &fields);
            }
            // The header lines.
            _ => {}
        }
    }
    recording
}

/// Reads one line of what Koha showed after a step into `after`.
fn read_after(after: &mut After, kind: &str, fields: &[&str]) {
    let values = || fields[1..].iter().map(|value| (*value).to_owned());
    match kind {
        "list" => {
            after.list = values()
                .map(|place| {
                    let (card, ranking) = place.split_once(':').unwrap();
                    (card.to_owned(), ranking.parse().unwrap())
                })
                .collect();
        }
        "note" => fields[1].clone_into(&mut after.note),
        "refused" => after.refused += fields.len() - 1,
        "slip-branch" => after.slip_branch = Some(fields[1].to_owned()),
        "slip" => after.slip = values().collect(),
        "hold" => after.holds.push((
            fields[1].to_owned(),
            fields[2].parse().unwrap(),
            fields[3].to_owned(),
            fields[4] == "1",
            fields[5].to_owned(),
        )),
        other => panic!("unknown line {other}"),
    }
}

/// The switched library, opened as the server opens it.
struct Library {
    store: ElzevirStore,
    db: rusqlite::Connection,
    subscription: SubscriptionId,
}

impl Library {
    fn open(data: &Path, koha_subscription: &str) -> Self {
        let file = data.join("elzevir.db");
        let db = rusqlite::Connection::open(&file).unwrap();
        let subscription = SubscriptionId(
            db.query_row(
                "SELECT local_id FROM koha_keys WHERE kind = 12 AND koha_key = ?1",
                [koha_subscription],
                |row| row.get(0),
            )
            .unwrap(),
        );
        Self {
            store: ElzevirStore::open(&file, &StoreConfig::default(), ElzevirHandler).unwrap(),
            db,
            subscription,
        }
    }

    /// The staff member the switch brought, who has the routing permission.
    fn staff(&self) -> StaffId {
        StaffId(
            self.db
                .query_row(
                    "SELECT staff_id FROM staff_permissions WHERE permission = 'routing_lists'",
                    [],
                    |row| row.get(0),
                )
                .unwrap(),
        )
    }

    fn patron(&self, card: &str) -> PatronId {
        PatronId(
            self.db
                .query_row(
                    "SELECT id FROM patrons WHERE cardnumber = ?1",
                    [card],
                    |row| row.get(0),
                )
                .unwrap(),
        )
    }

    /// Sends `change` with the version the list has; returns how many patrons were on
    /// the list already.
    fn send(&self, change: RoutingChange) -> usize {
        let row_version = self
            .store
            .routing_list(self.subscription)
            .unwrap()
            .row_version;
        let command = RoutingListCommand {
            subscription: self.subscription,
            row_version,
            change,
        };
        self.store
            .change_routing_list(self.staff(), command)
            .unwrap()
            .already
    }

    /// The list's card numbers, each with its position, and its note.
    fn list(&self) -> (Vec<(String, i64)>, String) {
        let list = self.store.routing_list(self.subscription).unwrap();
        let places = list
            .patrons
            .into_iter()
            .zip(1..)
            .map(|(patron, position)| (patron.card, position))
            .collect();
        (places, list.note.unwrap_or_default())
    }

    /// The name of the branch the slip names.
    fn slip_branch(&self) -> String {
        let branch = self.store.slip_branch(self.subscription).unwrap().unwrap();
        self.db
            .query_row(
                "SELECT name FROM branches WHERE id = ?1",
                [branch.0],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// The subscription's record's hold queue, in order.
    fn holds(&self) -> Vec<Hold> {
        let mut statement = self
            .db
            .prepare(
                "SELECT p.cardnumber, h.priority, b.name, h.item_id IS NOT NULL,
                        coalesce(h.found, '')
                 FROM holds h
                 JOIN patrons p ON p.id = h.patron_id
                 JOIN branches b ON b.id = h.pickup_id
                 JOIN subscriptions s ON s.instance_id = h.instance_id
                 WHERE s.id = ?1 ORDER BY h.priority, h.id",
            )
            .unwrap();
        statement
            .query_map([self.subscription.0], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

#[test]
fn a_routing_list_changes_prints_and_places_holds_as_in_koha() {
    let recording = recording();
    assert_eq!(recording.steps.len(), 10, "{recording:?}");
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let dump = dir.path().join("dump.sql");
    std::fs::write(&dump, format!("{RECORDING}{PREFERENCES}")).unwrap();
    let switch = elzevir(&[
        "switch-from-koha",
        "--rehearsal",
        "--data-dir",
        data.to_str().unwrap(),
        dump.to_str().unwrap(),
    ]);
    assert!(
        switch.status.success(),
        "{}{}",
        text(&switch.stdout),
        text(&switch.stderr)
    );

    let library = Library::open(&data, &recording.koha_subscription);
    // Koha's three holds came with the record, in Koha's order.
    assert_eq!(library.holds(), recording.after[&0].holds);
    assert_eq!(library.list(), (Vec::new(), String::new()));

    let at = recording
        .recorded
        .unwrap()
        .at(12, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap();
    for (number, step) in (1..).zip(&recording.steps) {
        let koha = &recording.after[&number];
        let already = match step {
            Step::Add(cards) => library.send(RoutingChange::Add(
                cards.iter().map(|card| library.patron(card)).collect(),
            )),
            Step::Move(card, position) => library.send(RoutingChange::Move {
                patron: library.patron(card),
                position: *position,
            }),
            Step::Remove(card) => library.send(RoutingChange::Remove(library.patron(card))),
            Step::Note(note) => library.send(RoutingChange::Note(note.clone())),
            Step::Slip => {
                assert_eq!(
                    Some(library.slip_branch()),
                    koha.slip_branch,
                    "step {number}"
                );
                library.send(RoutingChange::PlaceHolds { at: at.clone() })
            }
            Step::Delete => library.send(RoutingChange::Delete),
        };
        assert_eq!(already, koha.refused, "step {number}");
        assert_eq!(
            library.list(),
            (koha.list.clone(), koha.note.clone()),
            "step {number}"
        );
        if matches!(step, Step::Slip) {
            let slip: Vec<String> = library.list().0.into_iter().map(|(card, _)| card).collect();
            assert_eq!(slip, koha.slip, "step {number}");
            assert_eq!(library.holds(), koha.holds, "step {number}");
        }
    }
}
