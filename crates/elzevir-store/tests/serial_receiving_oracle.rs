// SPDX-License-Identifier: GPL-3.0-or-later
//! A year of receiving one subscription, recorded on the Koha oracle with
//! `tools/koha-parity/serials_receiving_year.pl` (docs/specs/serials/receiving.md, items
//! 24 and 25): Koha's subscription and its first expected issue come through the switch,
//! each step of Koha's receiving page is sent as the same change here, and the issues,
//! lists, Items and exported `952$h` must end as Koha's did. Koha's final tables, switched
//! into another library, must give the same issues, lists and Item links.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::items::ItemFields;
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueOutput, SerialIssues,
};
use elzevir_app::serial_items::{IssueItems, ItemsFor, ReceivedItems};
use elzevir_app::serials::SerialCommand;
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionId, SubscriptionOutput};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, MatchRule, PolicyId};
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use rusqlite::Connection;

const RECORDING: &str = include_str!("data/koha-receiving-year-oracle.tsv");
const LIBRARIAN: StaffId = StaffId(1);
const POLICY: PolicyId = PolicyId(30);

/// The tables a Koha dump needs besides the recorded ones: one fictional patron, as a
/// dump without patrons is refused, and the fictional branch.
const PREFIX: &str = "CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text);
INSERT INTO `borrowers` VALUES (1,'Ficticia');
CREATE TABLE `branches` (`branchcode` text, `branchname` text);
INSERT INTO `branches` VALUES ('FIC','Biblioteca Ficticia');
";

/// One submission of Koha's receiving page, with the values it sent.
#[derive(Debug)]
struct Step {
    number: usize,
    /// Koha's state of the issue before, or `new` for the unexpected line.
    was: String,
    status: i64,
    serialseq: String,
    planned: Option<Date>,
    published: Option<Date>,
    text: Option<String>,
    note: Option<String>,
    skip: u8,
    copies: u16,
    barcode: Option<String>,
}

/// What the oracle recorded.
#[derive(Debug, Default)]
struct Recording {
    biblionumber: String,
    carry_notes: bool,
    before: String,
    after: String,
    steps: Vec<Step>,
    /// The received and missing lists after each step.
    lists: Vec<(String, String)>,
    /// Each issue at the end, in Koha's order: number, first counter, state, planned and
    /// published dates, "published on" text, note.
    issues: Vec<Shown>,
    /// Koha's `serialid` of each issue at the end, in the same order.
    serial_ids: Vec<String>,
    /// Each Item: Koha's `serialid`, `itemnumber`, barcode, `enumchron`.
    items: Vec<[String; 4]>,
    /// Each exported `952`: barcode and `$h`.
    exported: Vec<(String, String)>,
}

/// An issue as both sides show it.
type Shown = (
    String,
    i64,
    i64,
    Option<Date>,
    Option<Date>,
    Option<String>,
    Option<String>,
);

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn day(text: &str) -> Option<Date> {
    some(text).map(|text| text.parse().unwrap())
}

fn recording() -> Recording {
    let mut recording = Recording::default();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "preserve-notes" => recording.carry_notes = fields[1] == "1",
            "biblionumber" => fields[1].clone_into(&mut recording.biblionumber),
            "sql" => {
                let sql = if fields[1] == "before" {
                    &mut recording.before
                } else {
                    &mut recording.after
                };
                sql.push_str(fields[2]);
                sql.push('\n');
            }
            "step" => recording.steps.push(Step {
                number: fields[1].parse().unwrap(),
                was: fields[2].to_owned(),
                status: fields[3].parse().unwrap(),
                serialseq: fields[4].to_owned(),
                planned: day(fields[5]),
                published: day(fields[6]),
                text: some(fields[7]),
                note: some(fields[8]),
                skip: fields[9].parse().unwrap(),
                copies: fields[10].parse().unwrap(),
                barcode: some(fields[11]),
            }),
            "lists" => recording
                .lists
                .push((fields[2].to_owned(), fields[3].to_owned())),
            "issue" => {
                recording.serial_ids.push(fields[1].to_owned());
                recording.issues.push((
                    fields[2].to_owned(),
                    fields[3].parse().unwrap(),
                    fields[6].parse().unwrap(),
                    day(fields[7]),
                    day(fields[8]),
                    some(fields[9]),
                    some(fields[10]),
                ));
            }
            "item" => recording.items.push([
                fields[1].to_owned(),
                fields[2].to_owned(),
                fields[3].to_owned(),
                fields[4].to_owned(),
            ]),
            "export" => recording
                .exported
                .push((fields[1].to_owned(), fields[2].to_owned())),
            "previous-available" => assert_eq!(fields[1], "0", "the proof sends it off"),
            other => panic!("unknown line {other}"),
        }
    }
    recording
}

/// A minimal MARC record of the subscription's title, with Koha's `999$c`.
fn marc(biblionumber: &str) -> Vec<u8> {
    let data = |tag: [u8; 3], subfields: &[(u8, &str)]| Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    };
    let mut out = Vec::new();
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields: vec![
            data(*b"245", &[(b'a', "Revista ficticia de um ano")]),
            data(*b"999", &[(b'c', biblionumber)]),
        ],
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: Connection,
    branch: BranchId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with the record, Koha's branch, frequencies and patterns, and the
/// subscription and its issues switched from `sql`.
fn library(recording: &Recording, sql: &str) -> (Library, SubscriptionId, KohaPlan) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let plan = plan(
        format!("{PREFIX}{sql}").as_bytes(),
        date(2026, 12, 11),
        &TimeZone::UTC,
    )
    .unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    let (serials, _) = plan.serials_batch();
    submit(
        &store,
        WriteCommand::Serials(SerialCommand::MigrateKoha {
            batch: Box::new(serials),
        }),
    );
    let options = ImportOptions {
        origin: Some("test-koha".into()),
        ..ImportOptions::default()
    };
    let report = import_marc21(&*marc(&recording.biblionumber), &store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'receive_issues');
         INSERT INTO circulation_policies (id, name) VALUES (30, 'Periodico ficticio');",
    )
    .unwrap();
    db.execute(
        "INSERT OR IGNORE INTO match_keys (rule, key, instance_id)
         SELECT ?1, ?2, id FROM instances",
        rusqlite::params![MatchRule::KohaBiblionumber.code(), recording.biblionumber],
    )
    .unwrap();
    let branch = BranchId(
        db.query_row("SELECT id FROM branches", [], |row| row.get(0))
            .unwrap(),
    );
    let (subscriptions, _) = plan.subscriptions_batch();
    let [subscription] = subscriptions.as_slice() else {
        panic!("one subscription: {subscriptions:?}")
    };
    let WriteOutput::Subscriptions(SubscriptionOutput::Switched { id, .. }) = submit(
        &store,
        WriteCommand::Subscriptions(SubscriptionCommand::MigrateKoha {
            subscription: Box::new(subscription.clone()),
            at: jiff::Timestamp::UNIX_EPOCH,
        }),
    ) else {
        panic!("the subscription did not come")
    };
    let library = Library {
        _dir: dir,
        store,
        db,
        branch,
    };
    (library, id, plan)
}

/// Switches the issues of `plan`.
fn switch_issues(library: &Library, plan: &KohaPlan) {
    let (batch, read) = plan.issues_batch();
    assert!(read.left_out.is_empty(), "{read:?}");
    for issues in batch {
        let WriteOutput::Issues(IssueOutput::Switched(switched)) = submit(
            &library.store,
            WriteCommand::Issues(IssueCommand::MigrateKoha(Box::new(issues))),
        ) else {
            panic!("the issues did not come")
        };
        assert!(switched.unlinked.is_empty(), "{switched:?}");
    }
}

/// The issues of `id`, oldest first.
fn issues(library: &Library, id: SubscriptionId) -> Vec<Issue> {
    let mut issues = library.store.issues(id).unwrap();
    issues.sort_by_key(|issue| issue.id);
    issues
}

/// An issue as Koha's table shows it; an issue Elzevir numbers by the pattern reads as
/// the pattern `No. {X}` gives it.
fn shown(issue: &Issue) -> Shown {
    (
        issue
            .number
            .clone()
            .unwrap_or_else(|| format!("No. {}", issue.values[0])),
        issue.values[0],
        i64::from(issue.state.koha_code()),
        issue.planned,
        issue.published,
        issue.published_on.clone(),
        issue.note.clone(),
    )
}

/// The Items of a step's arrived issue, as Koha's receiving page made them.
fn items(library: &Library, step: &Step, issue: ItemsFor) -> ReceivedItems {
    let blocks = if step.copies > 0 && step.status == 2 {
        vec![IssueItems {
            issue,
            fields: ItemFields {
                barcode: step.barcode.clone(),
                inventory_number: None,
                home_branch: library.branch,
                holding_branch: library.branch,
                policy: POLICY,
                call_number: None,
                location: None,
                collection: None,
                copy_number: None,
                price: None,
            },
            enumeration: Some(step.serialseq.clone()),
            copies: step.copies,
            acquired_on: date(2026, 12, 11),
        }]
    } else {
        Vec::new()
    };
    ReceivedItems {
        blocks,
        auto_barcode: AutoBarcode::Off,
        previous_loanable: false,
    }
}

/// Sends one step as Koha's page sent it.
fn send(library: &Library, id: SubscriptionId, step: &Step, carry_notes: bool) {
    let edit = IssueEdit {
        number: step.serialseq.clone(),
        planned: step.planned,
        published: step.published,
        published_on: step.text.clone(),
        note: step.note.clone(),
        state: IssueState::from_koha_code(step.status).unwrap_or(IssueState::Expected),
    };
    let command = if step.was == "new" {
        IssueCommand::Change {
            at: None,
            subscription: id,
            changes: Vec::new(),
            skipped: step.skip,
            carry_notes,
            added: Some(edit),
            items: items(library, step, ItemsFor::Added),
        }
    } else {
        let current = issues(library, id);
        let issue = current
            .iter()
            .find(|issue| {
                if step.was == "1" {
                    issue.state == IssueState::Expected
                } else {
                    issue.number.as_deref() == Some(step.serialseq.as_str())
                }
            })
            .unwrap_or_else(|| panic!("step {}: no issue {}", step.number, step.serialseq));
        let action = if step.status == 6 {
            IssueAction::Delete {
                number: step.serialseq.clone(),
                published: step.published,
                note: step.note.clone(),
            }
        } else {
            IssueAction::Edit(edit)
        };
        IssueCommand::Change {
            at: None,
            subscription: id,
            changes: vec![IssueChange {
                issue: issue.id,
                row_version: issue.row_version,
                action,
            }],
            skipped: step.skip,
            carry_notes,
            added: None,
            items: items(library, step, ItemsFor::Listed(issue.id)),
        }
    };
    SerialIssues::change(&library.store, LIBRARIAN, command)
        .unwrap_or_else(|e| panic!("step {}: {e:?}", step.number));
}

/// Each Item linked to an issue of `issues`: the issue's place in it, barcode and
/// enumeration, in Item order.
fn linked(library: &Library, issues: &[Issue]) -> Vec<(usize, String, String)> {
    let mut statement = library
        .db
        .prepare(
            "SELECT serial_items.issue_id, items.barcode, item_issues.statement
             FROM serial_items JOIN items ON items.id = serial_items.item_id
             LEFT JOIN item_issues ON item_issues.item_id = items.id
             ORDER BY items.id",
        )
        .unwrap();
    statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap()
        .map(|row| {
            let (issue, barcode, enumeration) = row.unwrap();
            let place = issues.iter().position(|it| it.id.0 == issue).unwrap();
            (place, barcode, enumeration)
        })
        .collect()
}

/// Koha's Items, with the place of their issue in Koha's order.
fn koha_linked(recording: &Recording) -> Vec<(usize, String, String)> {
    recording
        .items
        .iter()
        .map(|[serial, _, barcode, enumeration]| {
            let place = recording
                .serial_ids
                .iter()
                .position(|id| id == serial)
                .unwrap();
            (place, barcode.clone(), enumeration.clone())
        })
        .collect()
}

/// `(barcode, $h)` of every `952` of the exported catalog.
fn exported(store: &ElzevirStore) -> Vec<(String, String)> {
    let mut out = Vec::new();
    export_marc21(store, &mut out, &ExportOptions::default()).unwrap();
    let raw = RecordRef::parse(&out, &Limits::default()).unwrap();
    Record::from_ref(&raw)
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data { tag, subfields, .. } if tag.as_bytes() == b"952" => {
                let value = |code| {
                    subfields
                        .iter()
                        .find(|subfield| subfield.code == code)
                        .map(|subfield| String::from_utf8(subfield.value.clone()).unwrap())
                        .unwrap_or_default()
                };
                Some((value(b'p'), value(b'h')))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_year_of_receiving_ends_as_koha_ended() {
    let recording = recording();
    let (library, id, plan) = library(&recording, &recording.before);
    switch_issues(&library, &plan);
    for (step, (received, missing)) in recording.steps.iter().zip(&recording.lists) {
        send(&library, id, step, recording.carry_notes);
        let lists = library.store.history(id).unwrap();
        assert_eq!(
            (lists.received.as_str(), lists.missing.as_str()),
            (received.as_str(), missing.as_str()),
            "the lists after step {}",
            step.number
        );
    }
    let issues = issues(&library, id);
    let shown: Vec<Shown> = issues.iter().map(shown).collect();
    assert_eq!(shown, recording.issues);
    assert_eq!(linked(&library, &issues), koha_linked(&recording));
    let mut ours = exported(&library.store);
    let mut koha = recording.exported.clone();
    ours.sort();
    koha.sort();
    assert_eq!(ours, koha);
}

#[test]
fn koha_s_year_switched_reads_as_koha_left_it() {
    let recording = recording();
    let (library, id, plan) = library(&recording, &recording.after);
    // The catalog switch brings Koha's Items first, by `itemnumber`.
    let instance: i64 = library
        .db
        .query_row("SELECT id FROM instances", [], |row| row.get(0))
        .unwrap();
    for [_, itemnumber, barcode, _] in &recording.items {
        library
            .db
            .execute(
                "INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode)
                 VALUES (?1, ?2, ?2, 30, ?3)",
                rusqlite::params![instance, library.branch.0, barcode],
            )
            .unwrap();
        library
            .db
            .execute(
                "INSERT INTO item_origins (origin, system, external_id, item_id)
                 VALUES ('test-koha', 'koha.itemnumber', ?1, last_insert_rowid())",
                [itemnumber],
            )
            .unwrap();
    }
    switch_issues(&library, &plan);
    let issues = issues(&library, id);
    let shown: Vec<Shown> = issues.iter().map(shown).collect();
    assert_eq!(shown, recording.issues);
    let lists = library.store.history(id).unwrap();
    let (received, missing) = recording.lists.last().unwrap();
    assert_eq!(
        (lists.received.as_str(), lists.missing.as_str()),
        // Koha's lists come trimmed (item 24.4).
        (received.trim(), missing.trim())
    );
    let links: Vec<(usize, String)> = linked_barcodes(&library, &issues);
    let koha: Vec<(usize, String)> = koha_linked(&recording)
        .into_iter()
        .map(|(place, barcode, _)| (place, barcode))
        .collect();
    assert_eq!(links, koha);
}

/// Each Item linked to an issue of `issues`: the issue's place and the barcode.
fn linked_barcodes(library: &Library, issues: &[Issue]) -> Vec<(usize, String)> {
    let mut statement = library
        .db
        .prepare(
            "SELECT serial_items.issue_id, items.barcode FROM serial_items
             JOIN items ON items.id = serial_items.item_id ORDER BY items.id",
        )
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))
        .unwrap()
        .map(|row| {
            let (issue, barcode) = row.unwrap();
            let place = issues.iter().position(|it| it.id.0 == issue).unwrap();
            (place, barcode)
        })
        .collect()
}
