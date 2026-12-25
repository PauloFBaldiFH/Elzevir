// SPDX-License-Identifier: GPL-3.0-or-later
//! Many subscriptions changed or renewed at once, and undone, in the store
//! (docs/specs/serials/subscription-batches.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;
use std::path::PathBuf;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::CatalogReader;
use elzevir_app::patron_batches::BatchId;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_batches::{
    BatchRowState, HeldBySubscription, ItemPlace, NewSubscriptionBatch, PickedSubscription,
    SubscriptionBatchDone, SubscriptionBatchPage, SubscriptionBatches, SubscriptionChange,
};
use elzevir_app::subscriptions::{
    HistorySettings, Subscription, SubscriptionCommand, SubscriptionDraft, SubscriptionId,
    SubscriptionOutput, SubscriptionRefusal, Subscriptions, SubscriptionsError,
};
use elzevir_app::suggestion_catalog::renewal_suggestion;
use elzevir_app::trail::TrailReader;
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, SublocationId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::{Date, date};

/// May create, edit and renew subscriptions.
const RENEWER: StaffId = StaffId(1);
/// May edit subscriptions, but not renew them.
const EDITOR: StaffId = StaffId(2);
const MONTHLY: FrequencyId = FrequencyId(7);
const TODAY: Date = date(2026, 12, 14);
const RENEW: SubscriptionChange = SubscriptionChange::Renew;
const TO_NORTH: SubscriptionChange = SubscriptionChange::Vendor(VendorId(2));

mod subscription_plans;

struct Library {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: ElzevirStore,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let library = Library {
        _dir: dir,
        path,
        store,
    };
    library.run(
        "INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'ana', 'fixture'), (2, 'rui', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
             (1, 'create_subscriptions'), (1, 'edit_subscriptions'),
             (1, 'renew_subscriptions'), (2, 'staff_interface'), (2, 'edit_subscriptions');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
         INSERT INTO sublocations (id, branch_id, name)
             VALUES (11, 1, 'Hemeroteca'), (21, 2, 'Sala de leitura');
         INSERT INTO collections (id, branch_id, name)
             VALUES (12, 1, 'Revistas'), (22, 2, 'Jornais');
         INSERT INTO vendors (id, name, active, notes)
             VALUES (1, 'Distribuidora Sul', 1, ''), (2, 'Distribuidora Norte', 1, ''),
                    (3, 'Distribuidora Parada', 0, '');
         INSERT INTO works (id, title) VALUES (1, 'Boletim A'), (2, 'Boletim B'),
             (3, 'Boletim C');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Boletim A'),
             (2, 2, 'Boletim B'), (3, 3, 'Boletim C');",
    );
    library
}

/// Three yearly subscriptions of the vendor of the south, shelved in the central library; the
/// one in the middle is closed.
fn three() -> (Library, [SubscriptionId; 3]) {
    let library = library();
    let ids = [1, 2, 3].map(|instance| library.subscribe(InstanceId(instance)));
    let closed = library.read(ids[1]);
    library
        .change(
            RENEWER,
            SubscriptionCommand::Close {
                id: closed.id,
                row_version: closed.row_version,
            },
        )
        .unwrap();
    (library, ids)
}

impl Library {
    fn run(&self, sql: &str) {
        let connection = rusqlite::Connection::open(&self.path).unwrap();
        connection.execute_batch(sql).unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        let connection = rusqlite::Connection::open(&self.path).unwrap();
        connection.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn change(
        &self,
        actor: StaffId,
        command: SubscriptionCommand,
    ) -> Result<SubscriptionOutput, SubscriptionsError> {
        Subscriptions::change(&self.store, actor, command)
    }

    fn subscribe(&self, instance: InstanceId) -> SubscriptionId {
        let draft = SubscriptionDraft {
            instance,
            branch: BranchId(1),
            sublocation: Some(SublocationId(11)),
            collection: Some(CollectionId(12)),
            adds_items: false,
            item_policy: None,
            previous_policy: None,
            vendor: Some(VendorId(1)),
            frequency: MONTHLY,
            pattern: PatternId(1),
            language: None,
            terms: Terms {
                first_issue: date(2026, 1, 15),
                start: date(2026, 1, 1),
                length: Some(Length::Months(NonZeroU16::new(12).unwrap())),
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
            history: HistorySettings::default(),
        };
        let command = SubscriptionCommand::Create {
            draft: Box::new(draft),
        };
        match self.change(RENEWER, command) {
            Ok(SubscriptionOutput::Saved { id, .. }) => id,
            other => panic!("expected a saved subscription, got {other:?}"),
        }
    }

    fn read(&self, id: SubscriptionId) -> Subscription {
        self.store.subscription(id).unwrap().unwrap()
    }

    fn picked(&self, ids: &[SubscriptionId]) -> Vec<PickedSubscription> {
        ids.iter()
            .map(|id| PickedSubscription {
                id: *id,
                row_version: self.read(*id).row_version,
                suggestion: None,
            })
            .collect()
    }

    fn write(
        &self,
        actor: StaffId,
        change: SubscriptionChange,
        picked: Vec<PickedSubscription>,
    ) -> Result<SubscriptionBatchDone, SubscriptionsError> {
        done(self.change(
            actor,
            SubscriptionCommand::ChangeSeveral(NewSubscriptionBatch {
                change,
                picked,
                today: TODAY,
                at: Timestamp::from_second(1_797_249_600).unwrap(),
            }),
        ))
    }

    fn undo(
        &self,
        actor: StaffId,
        batch: BatchId,
        renewal: bool,
    ) -> Result<SubscriptionBatchDone, SubscriptionsError> {
        done(self.change(
            actor,
            SubscriptionCommand::UndoSeveral {
                batch,
                renewal,
                at: Timestamp::from_second(1_797_253_200).unwrap(),
            },
        ))
    }

    fn batch(&self, id: BatchId) -> SubscriptionBatchPage {
        self.store.subscription_batch(id).unwrap().unwrap()
    }

    /// The kinds in the History of a subscription, oldest first.
    fn history(&self, id: SubscriptionId) -> Vec<String> {
        let page = self
            .store
            .trail(AuditEntity::Subscription, id.0, 0, 50)
            .unwrap();
        page.entries
            .iter()
            .rev()
            .map(|entry| entry.kind.clone())
            .collect()
    }
}

fn done(
    answer: Result<SubscriptionOutput, SubscriptionsError>,
) -> Result<SubscriptionBatchDone, SubscriptionsError> {
    answer.map(|output| match output {
        SubscriptionOutput::Batch(done) => done,
        other => panic!("a batch answers with what it did, got {other:?}"),
    })
}

fn refusal(answer: Result<SubscriptionBatchDone, SubscriptionsError>) -> SubscriptionRefusal {
    match answer {
        Err(SubscriptionsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// What a subscription holds, without its version.
fn content(subscription: Subscription) -> Subscription {
    Subscription {
        row_version: 0,
        ..subscription
    }
}

#[test]
fn the_vendor_changes_in_all_but_the_closed_one_and_comes_back() {
    let (library, ids) = three();
    let before = ids.map(|id| content(library.read(id)));
    let done = library
        .write(EDITOR, TO_NORTH, library.picked(&ids))
        .unwrap();
    assert_eq!(done.changed, [ids[0], ids[2]]);
    assert_eq!(done.left, 1);
    let vendors = ids.map(|id| library.read(id).draft.vendor.unwrap().0);
    assert_eq!(vendors, [2, 1, 2]);

    let page = library.batch(done.batch);
    assert_eq!(page.batch.change, TO_NORTH);
    assert_eq!(page.batch.author.as_deref(), Some("rui"));
    assert_eq!(page.batch.changed, 2);
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].title, "Boletim A");
    assert_eq!(
        (page.rows[0].before, page.rows[0].after),
        (
            HeldBySubscription::Vendor(Some(VendorId(1))),
            HeldBySubscription::Vendor(Some(VendorId(2)))
        )
    );
    assert_eq!(page.rows[0].state, BatchRowState::Changed);

    let undone = library.undo(EDITOR, done.batch, false).unwrap();
    assert_eq!(undone.changed, [ids[0], ids[2]]);
    assert_eq!(ids.map(|id| content(library.read(id))), before);
    let page = library.batch(done.batch);
    assert!(page.batch.undone.is_some());
    assert_eq!(page.rows[1].state, BatchRowState::GivenBack);
    assert_eq!(
        library.history(ids[0]),
        [
            "subscriptions.create",
            "subscriptions.change_batch",
            "subscriptions.undo_batch"
        ]
    );
    assert_eq!(
        library.history(ids[1]),
        ["subscriptions.create", "subscriptions.close"]
    );
    assert_eq!(
        refusal(library.undo(EDITOR, done.batch, false)),
        SubscriptionRefusal::BatchUndone
    );
}

#[test]
fn a_renewal_of_several_gives_what_the_renewal_of_one_does() {
    let (library, ids) = three();
    let before = content(library.read(ids[0]));
    let done = library.write(RENEWER, RENEW, library.picked(&ids)).unwrap();
    assert_eq!(done.changed, [ids[0], ids[2]]);
    let renewed = library.read(ids[0]);
    assert_eq!(renewed.draft.terms.start, date(2027, 1, 1));
    assert_eq!(renewed.end_date, Some(date(2028, 1, 1)));
    assert_eq!(renewed.renewed_on, Some(TODAY));
    assert_eq!(renewed.expected, before.expected);
    // What the preview says is what the writer wrote.
    let page = library.batch(done.batch);
    assert_eq!(page.rows[0].after, RENEW.held_by(&renewed));

    library.undo(RENEWER, done.batch, true).unwrap();
    assert_eq!(content(library.read(ids[0])), before);
    assert_eq!(
        library.count("SELECT count(*) FROM subscription_renewals"),
        0
    );
}

#[test]
fn the_place_of_the_former_branch_comes_back_with_it() {
    let (library, ids) = three();
    let place = ItemPlace {
        branch: BranchId(2),
        sublocation: Some(SublocationId(21)),
        collection: None,
    };
    let done = library
        .write(
            EDITOR,
            SubscriptionChange::Place(place),
            library.picked(&ids),
        )
        .unwrap();
    let draft = library.read(ids[0]).draft;
    assert_eq!(
        (draft.branch, draft.sublocation, draft.collection),
        (BranchId(2), Some(SublocationId(21)), None)
    );
    // The shelving place one of them had is gone: that value cannot come back.
    library.run(
        "UPDATE subscription_batch_rows
             SET before = json_set(before, '$.place.sublocation', 99) WHERE subscription_id = 3",
    );
    let undone = library.undo(EDITOR, done.batch, false).unwrap();
    assert_eq!((undone.changed, undone.left), (vec![ids[0]], 1));
    let draft = library.read(ids[0]).draft;
    assert_eq!(
        (draft.branch, draft.sublocation, draft.collection),
        (BranchId(1), Some(SublocationId(11)), Some(CollectionId(12)))
    );
    assert_eq!(library.read(ids[2]).draft.branch, BranchId(2));
}

#[test]
fn one_that_changed_since_it_was_shown_stops_the_whole_batch() {
    let (library, ids) = three();
    let mut picked = library.picked(&ids);
    picked[2].row_version -= 1;
    assert_eq!(
        refusal(library.write(EDITOR, TO_NORTH, picked)),
        SubscriptionRefusal::Stale
    );
    assert_eq!(library.read(ids[0]).draft.vendor, Some(VendorId(1)));
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);

    // The same button pressed twice: the second finds the versions of before.
    let picked = library.picked(&ids);
    library.write(EDITOR, TO_NORTH, picked.clone()).unwrap();
    assert_eq!(
        refusal(library.write(EDITOR, TO_NORTH, picked)),
        SubscriptionRefusal::Stale
    );
}

#[test]
fn what_changed_since_the_batch_stays() {
    let (library, ids) = three();
    let first = library
        .write(EDITOR, TO_NORTH, library.picked(&ids))
        .unwrap();
    library.run("UPDATE vendors SET active = 1 WHERE id = 3");
    library
        .write(
            EDITOR,
            SubscriptionChange::Vendor(VendorId(3)),
            library.picked(&ids[..1]),
        )
        .unwrap();
    let page = library.batch(first.batch);
    assert_eq!(
        page.rows[0].state,
        BatchRowState::ChangedSince(HeldBySubscription::Vendor(Some(VendorId(3))))
    );
    let undone = library.undo(EDITOR, first.batch, false).unwrap();
    assert_eq!((undone.changed, undone.left), (vec![ids[2]], 1));
    assert_eq!(library.read(ids[0]).draft.vendor, Some(VendorId(3)));
    let (batches, total) = library.store.subscription_batches(1).unwrap();
    assert_eq!(total, 2);
    assert_eq!(batches[1].id, first.batch);
}

#[test]
fn a_pending_suggestion_of_the_renewal_goes_and_a_decided_one_stays() {
    let (library, ids) = three();
    let mut picked = library.picked(&[ids[0], ids[2]]);
    for (picked, instance) in picked.iter_mut().zip([1, 3]) {
        let view = library
            .store
            .instance(InstanceId(instance))
            .unwrap()
            .unwrap();
        picked.suggestion = Some(renewal_suggestion(&view, Some(BranchId(1)), None));
    }
    let done = library.write(RENEWER, RENEW, picked).unwrap();
    assert_eq!(library.count("SELECT count(*) FROM suggestions"), 2);
    library.run("UPDATE suggestions SET status = 'accepted' WHERE instance_id = 3");
    let undone = library.undo(RENEWER, done.batch, true).unwrap();
    assert_eq!(undone.changed.len(), 2);
    assert_eq!(library.count("SELECT count(*) FROM suggestions"), 1);
    assert_eq!(library.count("SELECT instance_id FROM suggestions"), 3);
}

#[test]
fn a_batch_is_refused_with_its_reason() {
    let (library, ids) = three();
    let write = |change, picked| refusal(library.write(EDITOR, change, picked));
    assert_eq!(write(TO_NORTH, Vec::new()), SubscriptionRefusal::BatchSize);
    assert_eq!(
        write(TO_NORTH, library.picked(&[ids[0]; 501])),
        SubscriptionRefusal::BatchSize
    );
    let vendor = |id| SubscriptionChange::Vendor(VendorId(id));
    assert_eq!(
        write(vendor(1), library.picked(&ids)),
        SubscriptionRefusal::BatchChangesNothing
    );
    assert_eq!(
        write(vendor(3), library.picked(&ids)),
        SubscriptionRefusal::InactiveVendor
    );
    assert_eq!(
        write(vendor(9), library.picked(&ids)),
        SubscriptionRefusal::UnknownVendor
    );
    let place = |branch, sublocation| {
        SubscriptionChange::Place(ItemPlace {
            branch: BranchId(branch),
            sublocation: Some(SublocationId(sublocation)),
            collection: None,
        })
    };
    assert_eq!(
        write(place(9, 11), library.picked(&ids)),
        SubscriptionRefusal::UnknownBranch
    );
    assert_eq!(
        write(place(2, 11), library.picked(&ids)),
        SubscriptionRefusal::SublocationOfAnotherBranch
    );
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);
    assert_eq!(
        refusal(library.undo(EDITOR, BatchId(9), false)),
        SubscriptionRefusal::UnknownBatch
    );
}

#[test]
fn a_renewal_and_its_undoing_ask_for_the_permission_to_renew() {
    let (library, ids) = three();
    let refused = |answer| matches!(answer, Err(SubscriptionsError::Unavailable(_)));
    assert!(refused(library.write(EDITOR, RENEW, library.picked(&ids))));
    let done = library.write(RENEWER, RENEW, library.picked(&ids)).unwrap();
    assert!(refused(library.undo(EDITOR, done.batch, true)));
    // Naming it as another kind does not open it.
    assert_eq!(
        refusal(library.undo(EDITOR, done.batch, false)),
        SubscriptionRefusal::UnknownBatch
    );
    assert_eq!(library.read(ids[0]).end_date, Some(date(2028, 1, 1)));
}

#[test]
fn a_deleted_subscription_leaves_the_batch() {
    let (library, ids) = three();
    let done = library
        .write(EDITOR, TO_NORTH, library.picked(&ids))
        .unwrap();
    library.run(
        "PRAGMA foreign_keys = ON; DELETE FROM serial_issues WHERE subscription_id = 1;
         DELETE FROM subscriptions WHERE id = 1;",
    );
    let page = library.batch(done.batch);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].id, ids[2]);
    let undone = library.undo(EDITOR, done.batch, false).unwrap();
    assert_eq!(undone.changed, [ids[2]]);
}
