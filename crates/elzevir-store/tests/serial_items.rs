// SPDX-License-Identifier: GPL-3.0-or-later
//! Items of arrived issues in the store, made when receiving and deleted with their
//! issue (docs/specs/serials/receiving.md, items 14, 22 and 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult};
use elzevir_app::items::{ItemColumn, ItemFields, RowProblem};
use elzevir_app::serial_issues::{
    Issue, IssueAction, IssueChange, IssueCommand, IssueId, IssueOutput, IssueRead, IssueRefusal,
    IssuesError, SerialIssues,
};
use elzevir_app::serial_items::{
    IssueItems, ItemsFor, ItemsProblem, ItemsReasons, MadeItems, ReceivedItems, TakenBarcode,
};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId, SublocationId};
use elzevir_domain::serial::names::{NameTable, Numbering};
use elzevir_domain::serial::numbering::CalendarNames;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::receiving::{IssueEdit, IssueState};
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const LIBRARIAN: StaffId = StaffId(1);
const MONTHLY: FrequencyId = FrequencyId(7);
const NUMBER: PatternId = PatternId(1);
const NEW_ISSUES: PolicyId = PolicyId(1);
const LOANS: PolicyId = PolicyId(2);

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    db: rusqlite::Connection,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'create_subscriptions'),
                                             (1, 'receive_issues');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Consulta'), (2, 'Empréstimo');
         INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Hemeroteca'), (2, 2, 'Sala');
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional journal');",
    )
    .unwrap();
    Library {
        _dir: dir,
        store,
        db,
    }
}

fn subscribe(library: &Library) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance: InstanceId(10),
        branch: BranchId(1),
        sublocation: None,
        collection: None,
        adds_items: true,
        item_policy: Some(NEW_ISSUES),
        previous_policy: Some(LOANS),
        vendor: None,
        frequency: MONTHLY,
        pattern: NUMBER,
        language: None,
        terms: Terms {
            first_issue: first,
            start: first,
            length: Some(Length::Issues(NonZeroU16::new(12).unwrap())),
            typed_end: None,
            grace_days: 0,
            irregular: BTreeSet::new(),
            skip_numbers: false,
            values: [1, 0, 0],
            inner: [0, 0, 0],
            call_number: None,
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(&library.store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("expected a saved subscription, got {other:?}"),
    }
}

fn expected(library: &Library, id: SubscriptionId) -> Issue {
    library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.state == IssueState::Expected)
        .unwrap()
}

fn edit(number: &str, state: IssueState) -> IssueEdit {
    IssueEdit {
        number: number.to_owned(),
        planned: Some(date(2026, 2, 1)),
        published: Some(date(2026, 1, 15)),
        published_on: None,
        note: None,
        state,
    }
}

fn block(issue: ItemsFor, barcode: Option<&str>, copies: u16) -> IssueItems {
    IssueItems {
        issue,
        fields: ItemFields {
            barcode: barcode.map(str::to_owned),
            inventory_number: None,
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: NEW_ISSUES,
            call_number: Some("050 R454".to_owned()),
            location: Some(SublocationId(1)),
            collection: None,
            copy_number: None,
            price: None,
        },
        enumeration: Some("No. 1".to_owned()),
        copies,
        acquired_on: date(2026, 12, 10),
    }
}

fn received(blocks: Vec<IssueItems>) -> ReceivedItems {
    ReceivedItems {
        blocks,
        auto_barcode: AutoBarcode::Off,
        previous_loanable: false,
    }
}

/// Changes the expected issue to `state` with `items`, and maybe adds `added`.
fn receive(
    library: &Library,
    id: SubscriptionId,
    state: IssueState,
    added: Option<IssueEdit>,
    items: ReceivedItems,
) -> Result<(IssueId, Option<IssueId>, MadeItems), IssueRefusal> {
    let current = expected(library, id);
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue: current.id,
            row_version: current.row_version,
            action: IssueAction::Edit(edit("No. 1", state)),
        }],
        skipped: 0,
        carry_notes: false,
        added,
        items,
    };
    match SerialIssues::change(&library.store, LIBRARIAN, command) {
        Ok(IssueOutput::Changed { added, items, .. }) => Ok((current.id, added, items)),
        Ok(other) => panic!("expected a change, got {other:?}"),
        Err(IssuesError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("unexpected failure: {other}"),
    }
}

/// The Items of `issue`: barcode, enumeration, policy, place, call number, acquired date.
type Row = (
    Option<String>,
    Option<String>,
    i64,
    Option<i64>,
    Option<String>,
    Option<String>,
);

fn items_of(library: &Library, issue: IssueId) -> Vec<Row> {
    let mut statement = library
        .db
        .prepare(
            "SELECT items.barcode, item_issues.statement, items.policy_id,
                    items.sublocation_id, items.call_number, items.acquired_on
             FROM serial_items JOIN items ON items.id = serial_items.item_id
             LEFT JOIN item_issues ON item_issues.item_id = items.id
             WHERE serial_items.issue_id = ?1 ORDER BY items.id",
        )
        .unwrap();
    statement
        .query_map([issue.0], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn barcodes_of(library: &Library, issue: IssueId) -> Vec<Option<String>> {
    items_of(library, issue)
        .into_iter()
        .map(|row| row.0)
        .collect()
}

fn instance_version(library: &Library) -> i64 {
    library
        .db
        .query_row(
            "SELECT row_version FROM instances WHERE id = 10",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

fn add_item(library: &Library, barcode: &str) {
    library
        .db
        .execute(
            "INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
             VALUES (10, ?1, 1, 1, 1)",
            [barcode],
        )
        .unwrap();
}

#[test]
fn an_arrived_issue_makes_its_copies_counting_barcodes_on() {
    let library = library();
    let id = subscribe(&library);
    let version = instance_version(&library);
    let current = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(current.id), Some("ab0099"), 3)]);
    let (issue, _, made) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(made.items.len(), 3);
    assert!(made.taken.is_empty());
    let row = |barcode: &str| {
        (
            Some(barcode.to_owned()),
            Some("No. 1".to_owned()),
            NEW_ISSUES.0,
            Some(1),
            Some("050 R454".to_owned()),
            Some("2026-12-10".to_owned()),
        )
    };
    assert_eq!(
        items_of(&library, issue),
        vec![row("ab0099"), row("ab0100"), row("ab0101")]
    );
    // The record's version moves, so the OPAC shows the new Items.
    assert!(instance_version(&library) > version);
    // Received again, the issue has its Items and makes none.
    let again = received(vec![block(ItemsFor::Listed(issue), Some("x1"), 1)]);
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![IssueChange {
            issue,
            row_version: library
                .store
                .issues(id)
                .unwrap()
                .into_iter()
                .find(|found| found.id == issue)
                .unwrap()
                .row_version,
            action: IssueAction::Edit(edit("No. 1", IssueState::Arrived)),
        }],
        skipped: 0,
        carry_notes: false,
        added: None,
        items: again,
    };
    let Ok(IssueOutput::Changed { items, .. }) =
        SerialIssues::change(&library.store, LIBRARIAN, command)
    else {
        panic!("expected a change");
    };
    assert_eq!(items, MadeItems::default());
    assert_eq!(barcodes_of(&library, issue).len(), 3);
}

#[test]
fn a_copy_without_a_location_starts_at_its_branch_s_place() {
    let library = library();
    let id = subscribe(&library);
    library
        .db
        .execute_batch(
            "INSERT INTO sublocations (id, branch_id, name) VALUES (7, 1, 'Em processamento');
             INSERT INTO branch_new_item_places (branch_id, sublocation_id) VALUES (1, 7);",
        )
        .unwrap();
    let current = expected(&library, id);
    let mut copies = block(ItemsFor::Listed(current.id), None, 2);
    copies.fields.location = None;
    let items = received(vec![copies]);
    let (issue, ..) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    let places: Vec<_> = items_of(&library, issue).iter().map(|row| row.3).collect();
    assert_eq!(places, [Some(7), Some(7)]);
}

#[test]
fn a_taken_barcode_skips_its_copy_and_is_reported() {
    let library = library();
    let id = subscribe(&library);
    add_item(&library, "ab0100");
    let current = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(current.id), Some("ab0099"), 3)]);
    let (issue, _, made) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        made.taken,
        vec![TakenBarcode {
            issue,
            barcode: "ab0100".to_owned()
        }]
    );
    assert_eq!(
        barcodes_of(&library, issue),
        vec![Some("ab0099".to_owned()), Some("ab0101".to_owned())]
    );
}

/// docs/specs/catalog/quality-rules.md, item 35.
#[test]
fn an_arrived_issue_gives_an_inventory_number_to_one_item() {
    let library = library();
    let id = subscribe(&library);
    let issue = expected(&library, id).id;
    library
        .db
        .execute_batch(
            "INSERT INTO items (instance_id, inventory_number, home_branch, holding_branch, policy_id)
             VALUES (10, '700', 1, 1, 1);
             UPDATE technical_settings SET unique_inventory_number = 1;",
        )
        .unwrap();
    let numbered = |number: &str, copies| {
        let mut block = block(ItemsFor::Listed(issue), None, copies);
        block.fields.inventory_number = Some(number.to_owned());
        received(vec![block])
    };
    for (number, copies, problem) in [
        ("700", 1, RowProblem::InventoryNumberTaken),
        ("701", 2, RowProblem::InventoryNumberShared),
    ] {
        let refused = receive(
            &library,
            id,
            IssueState::Arrived,
            None,
            numbered(number, copies),
        );
        assert_eq!(
            refused.unwrap_err(),
            IssueRefusal::Items(vec![ItemsReasons {
                issue: ItemsFor::Listed(issue),
                problems: vec![ItemsProblem::Place {
                    column: ItemColumn::InventoryNumber,
                    problem,
                }],
            }])
        );
    }
    let (_, _, made) =
        receive(&library, id, IssueState::Arrived, None, numbered("701", 1)).unwrap();
    assert_eq!(made.items.len(), 1);
}

#[test]
fn an_empty_barcode_is_numbered_only_when_the_library_asks() {
    let library = library();
    let id = subscribe(&library);
    for barcode in ["0041", "abc999", "9", ""] {
        add_item(&library, barcode);
    }
    let current = expected(&library, id);
    let mut items = received(vec![block(ItemsFor::Listed(current.id), None, 2)]);
    items.auto_barcode = AutoBarcode::Incremental;
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        barcodes_of(&library, issue),
        vec![Some("42".to_owned()), Some("43".to_owned())]
    );
    let next = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(next.id), Some(" "), 2)]);
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(barcodes_of(&library, issue), vec![None, None]);
}

#[test]
fn every_format_numbers_the_copies_of_an_issue() {
    let library = library();
    let id = subscribe(&library);
    add_item(&library, "2026-0007");
    // Annual, on the date the Items are acquired (automatic-barcodes.md, item 10).
    let current = expected(&library, id);
    let mut items = received(vec![block(ItemsFor::Listed(current.id), None, 2)]);
    items.auto_barcode = AutoBarcode::Annual;
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        barcodes_of(&library, issue),
        vec![Some("2026-0008".to_owned()), Some("2026-0009".to_owned())]
    );
    // The branch format needs the home branch's prefix: without it nothing is written.
    let next = expected(&library, id);
    let branch_items = || {
        let mut items = received(vec![block(ItemsFor::Listed(next.id), None, 2)]);
        items.auto_barcode = AutoBarcode::BranchYearMonth;
        items
    };
    assert_eq!(
        receive(&library, id, IssueState::Arrived, None, branch_items()),
        Err(IssueRefusal::Items(vec![ItemsReasons {
            issue: ItemsFor::Listed(next.id),
            problems: vec![ItemsProblem::NoBarcodePrefix],
        }]))
    );
    assert_eq!(expected(&library, id), next);
    library
        .db
        .execute(
            "INSERT INTO branch_barcode_prefixes (branch_id, prefix) VALUES (1, 'CENTRO')",
            [],
        )
        .unwrap();
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, branch_items()).unwrap();
    assert_eq!(
        barcodes_of(&library, issue),
        vec![
            Some("CENTRO26120001".to_owned()),
            Some("CENTRO26120002".to_owned())
        ]
    );
}

#[test]
fn copies_of_a_typed_barcode_count_on_by_the_format() {
    // Automatic-barcodes.md, item 12: the annual format drops what stood before the year.
    let library = library();
    let id = subscribe(&library);
    let current = expected(&library, id);
    let mut items = received(vec![block(
        ItemsFor::Listed(current.id),
        Some("X2026-0009"),
        2,
    )]);
    items.auto_barcode = AutoBarcode::Annual;
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        barcodes_of(&library, issue),
        vec![Some("X2026-0009".to_owned()), Some("2026-0010".to_owned())]
    );
    // A barcode the format cannot continue is refused, and so are several copies in the
    // branch format for a branch without a prefix.
    let next = expected(&library, id);
    let typed = |barcode: &str, format| {
        let mut items = received(vec![block(ItemsFor::Listed(next.id), Some(barcode), 2)]);
        items.auto_barcode = format;
        items
    };
    for (barcode, format, problem) in [
        (
            "ABC0099",
            AutoBarcode::Annual,
            ItemsProblem::CopiesNeedDigits,
        ),
        (
            "X26120001",
            AutoBarcode::BranchYearMonth,
            ItemsProblem::NoBarcodePrefix,
        ),
    ] {
        assert_eq!(
            receive(
                &library,
                id,
                IssueState::Arrived,
                None,
                typed(barcode, format)
            ),
            Err(IssueRefusal::Items(vec![ItemsReasons {
                issue: ItemsFor::Listed(next.id),
                problems: vec![problem],
            }]))
        );
    }
    assert_eq!(expected(&library, id), next);
    // With the prefix, it stands before the second copy on.
    library
        .db
        .execute(
            "INSERT INTO branch_barcode_prefixes (branch_id, prefix) VALUES (1, 'CENTRO')",
            [],
        )
        .unwrap();
    let items = typed("X26120001", AutoBarcode::BranchYearMonth);
    let (issue, _, _) = receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        barcodes_of(&library, issue),
        vec![
            Some("X26120001".to_owned()),
            Some("CENTRO26120002".to_owned())
        ]
    );
}

#[test]
fn only_arrived_issues_make_items_and_the_added_one_too() {
    let library = library();
    let id = subscribe(&library);
    let current = expected(&library, id);
    let items = received(vec![
        block(ItemsFor::Listed(current.id), Some("1"), 1),
        block(ItemsFor::Added, Some("s1"), 1),
    ]);
    let extra = edit("Suplemento", IssueState::Arrived);
    let (issue, added, made) = receive(&library, id, IssueState::Late, Some(extra), items).unwrap();
    assert!(barcodes_of(&library, issue).is_empty());
    assert_eq!(made.items.len(), 1);
    assert_eq!(
        barcodes_of(&library, added.unwrap()),
        vec![Some("s1".to_owned())]
    );
}

#[test]
fn every_reason_of_every_block_refuses_the_change() {
    let library = library();
    let id = subscribe(&library);
    let current = expected(&library, id);
    let listed = ItemsFor::Listed(current.id);
    let mut elsewhere = block(listed, Some("abc"), 2);
    elsewhere.fields.location = Some(SublocationId(2));
    let items = received(vec![
        elsewhere,
        block(listed, None, 0),
        block(ItemsFor::Added, None, 1),
        block(ItemsFor::Listed(IssueId(999)), None, 1),
    ]);
    assert_eq!(
        receive(&library, id, IssueState::Arrived, None, items),
        Err(IssueRefusal::Items(vec![
            ItemsReasons {
                issue: listed,
                problems: vec![
                    ItemsProblem::CopiesNeedDigits,
                    ItemsProblem::Place {
                        column: ItemColumn::Location,
                        problem: RowProblem::NotInBranch
                    },
                ],
            },
            ItemsReasons {
                issue: listed,
                problems: vec![ItemsProblem::Copies, ItemsProblem::Twice],
            },
            ItemsReasons {
                issue: ItemsFor::Added,
                problems: vec![ItemsProblem::NotListed],
            },
            ItemsReasons {
                issue: ItemsFor::Listed(IssueId(999)),
                problems: vec![ItemsProblem::NotListed],
            },
        ]))
    );
    // Nothing is written: the issue is still expected and no Item exists.
    assert_eq!(expected(&library, id), current);
    let count: i64 = library
        .db
        .query_row("SELECT count(*) FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn receiving_makes_the_issue_before_loanable_when_the_library_asks() {
    let library = library();
    let id = subscribe(&library);
    let first = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(first.id), Some("10"), 2)]);
    receive(&library, id, IssueState::Arrived, None, items).unwrap();
    library
        .db
        .execute("UPDATE items SET not_for_loan = 1", [])
        .unwrap();
    let state = || -> Vec<(String, i64, i64)> {
        let mut statement = library
            .db
            .prepare("SELECT barcode, not_for_loan, policy_id FROM items ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    // Off, nothing changes.
    let second = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(second.id), Some("20"), 1)]);
    receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        state(),
        vec![
            ("10".to_owned(), 1, NEW_ISSUES.0),
            ("11".to_owned(), 1, NEW_ISSUES.0),
            ("20".to_owned(), 0, NEW_ISSUES.0),
        ]
    );
    library
        .db
        .execute("UPDATE items SET not_for_loan = 1", [])
        .unwrap();
    // On, the second latest arrived issue (the second) has its first Item made loanable
    // under the policy of previous issues; the Item this change makes is not touched.
    let version = instance_version(&library);
    let third = expected(&library, id);
    let mut items = received(vec![block(ItemsFor::Listed(third.id), Some("30"), 1)]);
    items.previous_loanable = true;
    receive(&library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(
        state(),
        vec![
            ("10".to_owned(), 1, NEW_ISSUES.0),
            ("11".to_owned(), 1, NEW_ISSUES.0),
            ("20".to_owned(), 0, LOANS.0),
            ("30".to_owned(), 0, NEW_ISSUES.0),
        ]
    );
    assert!(instance_version(&library) > version);
}

#[test]
fn the_previous_issue_is_found_after_each_listed_issue_before_any_item_is_made() {
    let library = library();
    let id = subscribe(&library);
    let first = expected(&library, id);
    let items = received(vec![block(ItemsFor::Listed(first.id), Some("10"), 1)]);
    receive(&library, id, IssueState::Arrived, None, items).unwrap();
    let late = expected(&library, id);
    receive(&library, id, IssueState::Late, None, received(Vec::new())).unwrap();
    library
        .db
        .execute("UPDATE items SET not_for_loan = 1", [])
        .unwrap();
    let late = library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|issue| issue.id == late.id)
        .unwrap();
    let next = expected(&library, id);
    let arrive = |issue: &Issue, number: &str| IssueChange {
        issue: issue.id,
        row_version: issue.row_version,
        action: IssueAction::Edit(edit(number, IssueState::Arrived)),
    };
    let mut items = received(vec![
        block(ItemsFor::Listed(late.id), Some("20"), 1),
        block(ItemsFor::Listed(next.id), Some("30"), 1),
    ]);
    items.previous_loanable = true;
    let command = IssueCommand::Change {
        at: None,
        subscription: id,
        changes: vec![arrive(&late, "No. 2"), arrive(&next, "No. 3")],
        skipped: 0,
        carry_notes: false,
        added: None,
        items,
    };
    SerialIssues::change(&library.store, LIBRARIAN, command).unwrap();
    // Koha: after the late issue, the issue before it is the first one; after the next,
    // it is the late one, which has no Item yet, so only the first one's Item changes.
    let rows: Vec<(String, i64, i64)> = {
        let mut statement = library
            .db
            .prepare("SELECT barcode, not_for_loan, policy_id FROM items ORDER BY id")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        rows,
        vec![
            ("10".to_owned(), 0, LOANS.0),
            ("20".to_owned(), 0, NEW_ISSUES.0),
            ("30".to_owned(), 0, NEW_ISSUES.0)
        ]
    );
}

struct Plain;

impl CalendarNames for Plain {
    fn weekday(&self, index: u8, _short: bool) -> String {
        format!("d{index}")
    }

    fn month(&self, index: u8, _short: bool) -> String {
        format!("m{index}")
    }

    fn season(&self, index: u8, _short: bool) -> String {
        format!("s{index}")
    }
}

/// An arrived issue with three copies, `ab0001` to `ab0003`, and the expected one after
/// it.
fn arrived_with_three_copies(library: &Library, id: SubscriptionId) -> IssueId {
    let current = expected(library, id);
    let items = received(vec![block(ItemsFor::Listed(current.id), Some("ab0001"), 3)]);
    let (issue, _, made) = receive(library, id, IssueState::Arrived, None, items).unwrap();
    assert_eq!(made.items.len(), 3);
    issue
}

/// Deletes `issue` from the list of issues, with its Items when `with_items`.
fn delete_issue(
    library: &Library,
    id: SubscriptionId,
    issue: IssueId,
    with_items: bool,
) -> Result<IssueOutput, IssuesError> {
    let row_version = library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|found| found.id == issue)
        .unwrap()
        .row_version;
    let command = IssueCommand::Delete {
        subscription: id,
        issues: vec![IssueRead { issue, row_version }],
        numbering: Box::new(Numbering {
            names: NameTable::from_names(&Plain),
            factory_formula: None,
        }),
        with_items,
    };
    SerialIssues::change(&library.store, LIBRARIAN, command)
}

/// The barcodes of `table` (`items` or `deleted_items`), in order.
fn barcodes_in(library: &Library, table: &str) -> Vec<String> {
    let sql = match table {
        "items" => "SELECT barcode FROM items ORDER BY id",
        _ => "SELECT barcode FROM deleted_items ORDER BY id",
    };
    let mut statement = library.db.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn grant_item_deletion(library: &Library) {
    library
        .db
        .execute(
            "INSERT INTO staff_permissions VALUES (1, 'delete_items')",
            [],
        )
        .unwrap();
}

#[test]
fn deleting_an_issue_with_its_items_keeps_those_the_catalog_refuses() {
    let library = library();
    grant_item_deletion(&library);
    let id = subscribe(&library);
    let issue = arrived_with_three_copies(&library, id);
    // The second copy is on loan, so it stays (Koha: `safe_delete`, `book_on_loan`).
    library
        .db
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 VALUES (5, 'L-5', 'Fictícia', 1, 1, '2026-01-01', '2027-01-01');
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, 1, '2026-12-01', '2026-12-15', 0 FROM items WHERE barcode = 'ab0002';",
        )
        .unwrap();
    let version = instance_version(&library);
    let Ok(IssueOutput::Deleted { items, .. }) = delete_issue(&library, id, issue, true) else {
        panic!("expected deleted issues");
    };
    let results: Vec<(&str, DeletedResult)> = items
        .iter()
        .map(|outcome| (outcome.label.as_str(), outcome.result))
        .collect();
    assert_eq!(
        results,
        vec![
            ("ab0001", DeletedResult::Deleted),
            ("ab0002", DeletedResult::Refused(DeleteRefusal::OnLoan)),
            ("ab0003", DeletedResult::Deleted),
        ]
    );
    assert_eq!(barcodes_in(&library, "items"), ["ab0002"]);
    assert_eq!(barcodes_in(&library, "deleted_items"), ["ab0001", "ab0003"]);
    // The issue is gone, and the Item kept lost its link with it.
    assert!(
        library
            .store
            .issues(id)
            .unwrap()
            .iter()
            .all(|found| found.id != issue)
    );
    let links: i64 = library
        .db
        .query_row("SELECT count(*) FROM serial_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(links, 0);
    // The record's version moves, so the OPAC drops the deleted Items.
    assert!(instance_version(&library) > version);
}

#[test]
fn without_the_tick_box_the_items_stay_unlinked() {
    let library = library();
    grant_item_deletion(&library);
    let id = subscribe(&library);
    let issue = arrived_with_three_copies(&library, id);
    let Ok(IssueOutput::Deleted { items, .. }) = delete_issue(&library, id, issue, false) else {
        panic!("expected deleted issues");
    };
    assert!(items.is_empty());
    assert_eq!(
        barcodes_in(&library, "items"),
        ["ab0001", "ab0002", "ab0003"]
    );
    assert!(barcodes_in(&library, "deleted_items").is_empty());
    assert!(barcodes_of(&library, issue).is_empty());
}

#[test]
fn deleting_items_needs_the_permission_to_delete_items() {
    let library = library();
    let id = subscribe(&library);
    let issue = arrived_with_three_copies(&library, id);
    assert!(matches!(
        delete_issue(&library, id, issue, true),
        Err(IssuesError::Unavailable(_))
    ));
    // Nothing went: the issue keeps its Items.
    assert_eq!(barcodes_of(&library, issue).len(), 3);
    assert!(barcodes_in(&library, "deleted_items").is_empty());
}

#[test]
fn a_refused_issue_deletion_keeps_its_items_too() {
    let library = library();
    grant_item_deletion(&library);
    let id = subscribe(&library);
    let issue = arrived_with_three_copies(&library, id);
    // Changed since the box was ticked.
    library
        .db
        .execute(
            "UPDATE serial_issues SET row_version = row_version + 1 WHERE id = ?1",
            [issue.0],
        )
        .unwrap();
    let ticked = library
        .store
        .issues(id)
        .unwrap()
        .into_iter()
        .find(|found| found.id == issue)
        .unwrap()
        .row_version
        - 1;
    let command = IssueCommand::Delete {
        subscription: id,
        issues: vec![IssueRead {
            issue,
            row_version: ticked,
        }],
        numbering: Box::new(Numbering {
            names: NameTable::from_names(&Plain),
            factory_formula: None,
        }),
        with_items: true,
    };
    assert_eq!(
        SerialIssues::change(&library.store, LIBRARIAN, command),
        Err(IssuesError::Refused(IssueRefusal::Stale(issue)))
    );
    assert_eq!(barcodes_of(&library, issue).len(), 3);
    assert!(barcodes_in(&library, "deleted_items").is_empty());
}
