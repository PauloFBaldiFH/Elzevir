// SPDX-License-Identifier: GPL-3.0-or-later
//! Card batches through the writer (docs/specs/circulation/patron-cards.md, items 32 to
//! 36), the patrons they follow (item 33), the printing defaults' first row (item 45) and
//! what a print reads and records (items 39 and 44).
//! Fictional patrons only.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::card_batches::{
    CardBatchChanged, CardBatchCommand, CardBatchError, CardBatchId, CardBatchOutput,
    CardBatchRefusal, CardBatches, CardEntryId, Direction, MAX_ENTRIES, PatronCardData,
    PrintedValue,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::label_batches::{LabelBatchCommand, LabelBatchOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{PatronCommand, PatronDesk};
use elzevir_app::print_settings::CardDesignId;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::patron::PatronId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;
use serde_json::json;

const LIA: PatronId = PatronId(5);
const RUI: PatronId = PatronId(6);
const EVA: PatronId = PatronId(7);

fn institution() -> (tempfile::TempDir, ElzevirStore, Connection, StaffId) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (5, 'L-5', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (6, 'L-6', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-02-01'),
                    (7, 'L-7', 'Imaginária', NULL, 1, 1, '2026-01-01', '2027-03-01');",
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "balcao".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::SeePatrons]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    (dir, store, db, staff)
}

fn change(store: &ElzevirStore, staff: StaffId, command: CardBatchCommand) -> CardBatchChanged {
    match store.change_card_batch(staff, command).unwrap() {
        CardBatchOutput::Changed(changed) => changed,
        other => panic!("expected a change, got {other:?}"),
    }
}

fn create(store: &ElzevirStore, staff: StaffId, patrons: Vec<PatronId>) -> CardBatchId {
    change(
        store,
        staff,
        CardBatchCommand::Create {
            description: None,
            patrons,
        },
    )
    .batch
}

fn entries(store: &ElzevirStore, batch: CardBatchId) -> Vec<(CardEntryId, PatronId)> {
    store
        .card_batch(batch, 1)
        .unwrap()
        .unwrap()
        .entries
        .iter()
        .map(|entry| (entry.entry, entry.patron))
        .collect()
}

fn patrons(store: &ElzevirStore, batch: CardBatchId) -> Vec<PatronId> {
    store.card_batch_patrons(batch).unwrap().unwrap()
}

#[test]
fn batches_are_listed_newest_first_and_paged_with_what_the_screen_shows() {
    let (_dir, store, _db, staff) = institution();
    let long: Vec<PatronId> = [LIA, RUI, EVA].into_iter().cycle().take(205).collect();
    let first = change(
        &store,
        staff,
        CardBatchCommand::Create {
            description: Some("  Calouros 2027 ".to_owned()),
            patrons: long.clone(),
        },
    );
    assert_eq!((first.added, first.gone), (205, 0));
    let second = create(&store, staff, Vec::new());

    let listed = store.card_batches().unwrap();
    let shown: Vec<_> = listed
        .iter()
        .map(|batch| (batch.id, batch.description.as_deref(), batch.entries))
        .collect();
    assert_eq!(
        shown,
        [(second, None, 0), (first.batch, Some("Calouros 2027"), 205)]
    );
    assert_eq!(listed[0].changed_by.as_deref(), Some("balcao"));

    let page = store.card_batch(first.batch, 3).unwrap().unwrap();
    assert_eq!((page.page, page.pages(), page.entries.len()), (3, 3, 5));
    let entry = &page.entries[0];
    assert_eq!(entry.position, 201);
    assert_eq!(entry.patron, long[200]);
    assert_eq!(
        (
            entry.name.as_str(),
            entry.card_number.as_str(),
            entry.category.as_deref(),
            entry.branch.as_deref(),
            entry.expires_on.as_deref()
        ),
        (
            "Imaginária",
            "L-7",
            Some("Readers"),
            Some("Central"),
            Some("2027-03-01")
        ),
        "a patron without a given name shows the surname alone"
    );
    assert_eq!(page.entries[1].name, "Lia Fictícia");
    assert_eq!(page.created_by.as_deref(), Some("balcao"));
    assert_eq!(store.card_batch(first.batch, 9).unwrap().unwrap().page, 3);
    assert_eq!(patrons(&store, first.batch), long);

    assert_eq!(store.card_batch(CardBatchId(99), 1).unwrap(), None);
    assert_eq!(store.card_batch_patrons(CardBatchId(99)).unwrap(), None);
    assert_eq!(
        store.change_card_batch(
            staff,
            CardBatchCommand::Delete {
                batch: CardBatchId(99)
            }
        ),
        Err(CardBatchError::Refused(CardBatchRefusal::UnknownBatch(
            CardBatchId(99)
        )))
    );
}

#[test]
fn entries_are_added_removed_deduplicated_moved_described_and_deleted() {
    let (_dir, store, db, staff) = institution();
    let batch = create(&store, staff, vec![LIA, RUI]);
    let added = change(
        &store,
        staff,
        CardBatchCommand::Add {
            batch,
            patrons: vec![LIA, PatronId(404), EVA],
        },
    );
    assert_eq!(
        (added.added, added.gone),
        (2, 1),
        "an unknown patron is gone"
    );
    assert_eq!(patrons(&store, batch), [LIA, RUI, LIA, EVA]);

    let duplicates = change(&store, staff, CardBatchCommand::RemoveDuplicates { batch });
    assert_eq!(
        duplicates.removed, 1,
        "the first entry of each patron stays"
    );
    assert_eq!(patrons(&store, batch), [LIA, RUI, EVA]);

    let listed = entries(&store, batch);
    let moved = change(
        &store,
        staff,
        CardBatchCommand::Move {
            batch,
            entries: vec![listed[2].0, CardEntryId(9_999)],
            direction: Direction::Up,
        },
    );
    assert_eq!(moved.gone, 1);
    assert_eq!(patrons(&store, batch), [LIA, EVA, RUI]);

    let removed = change(
        &store,
        staff,
        CardBatchCommand::Remove {
            batch,
            entries: vec![listed[0].0, listed[0].0, CardEntryId(9_999)],
        },
    );
    assert_eq!((removed.removed, removed.gone), (1, 1));
    assert_eq!(patrons(&store, batch), [EVA, RUI]);

    change(
        &store,
        staff,
        CardBatchCommand::Describe {
            batch,
            description: Some("Segunda via".to_owned()),
        },
    );
    assert_eq!(
        store.card_batches().unwrap()[0].description.as_deref(),
        Some("Segunda via")
    );

    assert_eq!(
        store.change_card_batch(staff, CardBatchCommand::Delete { batch }),
        Ok(CardBatchOutput::Deleted(batch))
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM card_batch_entries", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    // A deleted batch's number is not given again.
    assert!(create(&store, staff, Vec::new()).0 > batch.0);
}

#[test]
fn a_batch_holds_at_most_a_thousand_entries() {
    let (_dir, store, _db, staff) = institution();
    let batch = create(&store, staff, vec![LIA; MAX_ENTRIES - 1]);
    assert_eq!(
        store.change_card_batch(
            staff,
            CardBatchCommand::Add {
                batch,
                patrons: vec![RUI, EVA],
            }
        ),
        Err(CardBatchError::Refused(CardBatchRefusal::TooMany {
            has: MAX_ENTRIES - 1,
            adding: 2,
        }))
    );
    let last = change(
        &store,
        staff,
        CardBatchCommand::Add {
            batch,
            patrons: vec![RUI],
        },
    );
    assert_eq!(last.added, 1);
}

#[test]
fn card_batches_are_numbered_apart_from_label_batches() {
    let (_dir, store, _db, staff) = institution();
    let label = store
        .submit(WriteCommand::LabelBatches(LabelBatchCommand::Create {
            description: None,
            items: Vec::new(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::LabelBatches(LabelBatchOutput::Changed(label)) = label else {
        panic!("expected a label batch, got {label:?}");
    };
    assert_eq!(label.batch.0, 1);
    assert_eq!(create(&store, staff, Vec::new()), CardBatchId(1));
}

#[test]
fn anonymized_and_deleted_patrons_leave_every_batch() {
    let (_dir, store, db, staff) = institution();
    let batch = create(&store, staff, vec![LIA, RUI, LIA, EVA]);
    store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(LIA)))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(patrons(&store, batch), [RUI, EVA]);
    // An anonymized patron cannot be added again.
    let added = change(
        &store,
        staff,
        CardBatchCommand::Add {
            batch,
            patrons: vec![LIA],
        },
    );
    assert_eq!((added.added, added.gone), (0, 1));

    db.execute("DELETE FROM patrons WHERE id = ?1", [EVA.0])
        .unwrap();
    assert_eq!(patrons(&store, batch), [RUI]);
}

#[test]
fn merging_moves_entries_in_place_and_the_export_lists_the_batches() {
    let (_dir, store, _db, staff) = institution();
    let first = change(
        &store,
        staff,
        CardBatchCommand::Create {
            description: Some("Turma A".to_owned()),
            patrons: vec![EVA, RUI, LIA],
        },
    )
    .batch;
    let second = create(&store, staff, vec![RUI]);

    store
        .submit(WriteCommand::Patrons(PatronCommand::Enrolment(
            EnrolmentCommand::Merge {
                keeper: LIA,
                cardnumber: "L-6".to_owned(),
                today: jiff::civil::date(2026, 12, 12),
            },
        )))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(patrons(&store, first), [EVA, LIA, LIA]);
    assert_eq!(patrons(&store, second), [LIA]);

    let document = store.export(LIA).unwrap().unwrap();
    assert_eq!(
        document["card_batches"],
        json!([
            {"batch": first.0, "description": "Turma A", "position": 2},
            {"batch": first.0, "description": "Turma A", "position": 3},
            {"batch": second.0, "description": null, "position": 1},
        ])
    );
    assert_eq!(
        store.export(EVA).unwrap().unwrap()["card_batches"],
        json!([{"batch": first.0, "description": "Turma A", "position": 1}])
    );
}

#[test]
fn the_printing_defaults_start_as_the_factory_design_and_sheet() {
    let (_dir, _store, db, _staff) = institution();
    let (design, sheet): (String, String) = db
        .query_row(
            "SELECT d.factory, s.factory FROM card_print_defaults c
             JOIN card_designs d ON d.id = c.design_id
             JOIN print_sheets s ON s.id = c.sheet_id
             WHERE c.id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (design.as_str(), sheet.as_str()),
        ("patron_card", "a4_cards_10")
    );
}

#[test]
fn card_numbers_find_current_and_replaced_cards_but_never_anonymized_patrons() {
    let (_dir, store, db, staff) = institution();
    db.execute_batch(
        "INSERT INTO patron_former_cards (patron_id, cardnumber, replaced_on)
             VALUES (6, 'OLD-6', '2026-06-01'), (5, 'OLD-5', '2026-06-01');",
    )
    .unwrap();
    store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(LIA)))
        .unwrap()
        .wait()
        .unwrap();
    let numbers: Vec<String> = ["L-6", "OLD-6", "l-6", "L-7", "OLD-5", "anon-5", "NONE"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(
        store.patrons_by_card(staff, &numbers).unwrap(),
        [Some(RUI), Some(RUI), None, Some(EVA), None, None, None]
    );
}

#[test]
fn a_print_reads_what_a_card_may_print_of_each_patron() {
    let (_dir, store, db, staff) = institution();
    db.execute_batch(
        "INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required,
                                    opac_shown, searchable)
             VALUES (1, 'Turma', 1, 1, 0, 0, 0, 0), (2, 'Curso', 3, 0, 0, 0, 0, 0),
                    (3, 'Validade', 2, 0, 0, 0, 0, 0), (4, 'Observação', 1, 0, 0, 0, 0, 0);
         INSERT INTO patron_field_options (id, field_id, label, position)
             VALUES (1, 2, 'Letras', 1);
         INSERT INTO card_printed_fields (field_id) VALUES (1), (2), (3);
         INSERT INTO patron_field_values (patron_id, field_id, option_id, text)
             VALUES (5, 1, NULL, 'Turma A'), (5, 4, NULL, 'not printed'),
                    (5, 2, 1, NULL), (5, 3, NULL, '2026-12-01'), (5, 1, NULL, 'Turma B');",
    )
    .unwrap();
    store
        .submit(WriteCommand::Patrons(PatronCommand::Anonymize(RUI)))
        .unwrap()
        .wait()
        .unwrap();
    let read = store
        .card_data(staff, &[LIA, EVA, PatronId(99), RUI, LIA])
        .unwrap();
    let lia = PatronCardData {
        given_name: Some("Lia".to_owned()),
        surname: "Fictícia".to_owned(),
        card_number: "L-5".to_owned(),
        category: "Readers".to_owned(),
        home_branch: "Central".to_owned(),
        enrolled: jiff::civil::date(2026, 1, 1),
        expires: Some(jiff::civil::date(2027, 1, 1)),
        fields: vec![
            (
                1,
                vec![
                    PrintedValue::Text("Turma A".to_owned()),
                    PrintedValue::Text("Turma B".to_owned()),
                ],
            ),
            (2, vec![PrintedValue::Text("Letras".to_owned())]),
            (3, vec![PrintedValue::Date(jiff::civil::date(2026, 12, 1))]),
        ],
    };
    assert_eq!(read.first().unwrap().as_ref(), Some(&lia));
    let eva = read.get(1).unwrap().as_ref().unwrap();
    assert_eq!(
        (eva.given_name.as_deref(), eva.surname.as_str()),
        (None, "Imaginária")
    );
    assert!(eva.fields.is_empty());
    assert_eq!(read.get(2), Some(&None), "no such patron");
    assert_eq!(read.get(3), Some(&None), "anonymized");
    assert_eq!(
        read.get(4).unwrap().as_ref(),
        Some(&lia),
        "a patron twice, twice"
    );
}

#[test]
fn every_print_writes_one_audit_entry_without_the_patrons() {
    let (_dir, store, db, staff) = institution();
    let batch = create(&store, staff, vec![LIA, RUI]);
    let print = |batch, cards| CardBatchCommand::Print {
        batch,
        cards,
        design: CardDesignId(1),
    };
    let printed = store
        .change_card_batch(staff, print(Some(batch), 2))
        .unwrap();
    assert_eq!(printed, CardBatchOutput::Printed);
    store.change_card_batch(staff, print(None, 1)).unwrap();
    let gone = store.change_card_batch(staff, print(Some(CardBatchId(99)), 1));
    assert_eq!(
        gone,
        Err(CardBatchError::Refused(CardBatchRefusal::UnknownBatch(
            CardBatchId(99)
        )))
    );
    let mut statement = db
        .prepare("SELECT command, actor FROM audit_log WHERE kind = 'cards.print' ORDER BY seq")
        .unwrap();
    let entries: Vec<(String, i64)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(entries.len(), 2);
    let (first, actor) = entries.first().unwrap();
    assert_eq!(*actor, staff.0);
    let command: serde_json::Value = serde_json::from_str(first).unwrap();
    assert_eq!(
        command,
        json!({"CardBatches": {"Print": {"batch": batch.0, "cards": 2, "design": 1}}})
    );
}
