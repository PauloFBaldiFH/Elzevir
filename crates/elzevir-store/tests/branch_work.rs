// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestions and the subscriptions a library keeps to who works at their
//! branch, through the real command handler (docs/specs/operations/staff-profiles.md, item
//! 42e; evolution roadmap item R-02), with two fictitious branches.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::purchase_suggestions::{
    PurchaseSuggestions, SuggestionCommand, SuggestionId, SuggestionRefusal,
};
use elzevir_app::routing_lists::{RoutingChange, RoutingListCommand, RoutingListRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionId, SubscriptionRefusal};
use elzevir_app::suggestion_worklist::{FundFilter, StaffChange, SuggestionBatch, WorklistQuery};
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// Works at every branch.
const NETWORK: StaffId = StaffId(1);
/// Works at the first branch only.
const DESK: StaffId = StaffId(2);

/// Three suggestions, of each branch and of none, and a subscription of each branch.
fn library(apart: bool) -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Norte');
         INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'rede', 'fixture'), (2, 'central', 'fixture');
         INSERT INTO staff_permissions
             SELECT a.id, p.value FROM staff_accounts a, json_each('[\"staff_interface\",
                 \"purchase_suggestions\", \"edit_subscriptions\", \"renew_subscriptions\",
                 \"routing_lists\"]') p;
         INSERT INTO staff_reach (staff_id) VALUES (2);
         INSERT INTO staff_reach_branches (staff_id, branch_id) VALUES (2, 1);
         INSERT INTO works (id, title) VALUES (1, 'A fictional journal'), (2, 'A bulletin');
         INSERT INTO instances (id, work_id, title)
             VALUES (10, 1, 'A fictional journal'), (20, 2, 'A bulletin');
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
             value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             VALUES (1, 10, 1, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'),
                    (2, 20, 2, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15');
         INSERT INTO suggestions (id, title, branch_id, status, suggested_on)
             VALUES (1, 'Da Central', 1, 'pending', '2026-06-01'),
                    (2, 'Da Norte', 2, 'pending', '2026-06-01'),
                    (3, 'De ninguém', NULL, 'pending', '2026-06-01');",
    )
    .unwrap();
    db.execute(
        "UPDATE staff_settings SET branches_kept_apart = ?1",
        [apart],
    )
    .unwrap();
    (dir, store)
}

fn send(store: &ElzevirStore, actor: StaffId, command: WriteCommand) -> Result<(), WriteRefusal> {
    match store.submit_as(actor.0, command).unwrap().wait() {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(refusal)) => Err(refusal),
        Err(failed) => panic!("the store failed: {failed:?}"),
    }
}

fn pending(store: &ElzevirStore, actor: StaffId) -> Vec<i64> {
    let worklist = store
        .worklist(WorklistQuery {
            status: SuggestionStatus::Pending,
            branch: None,
            archived: false,
            search: None,
            fund: FundFilter::Any,
            asked_by: Some(actor),
        })
        .unwrap();
    let mut ids: Vec<i64> = worklist.rows.iter().map(|row| row.id.0).collect();
    ids.sort_unstable();
    let counted = worklist
        .counts
        .iter()
        .find(|(status, _)| *status == SuggestionStatus::Pending)
        .map(|(_, count)| *count);
    assert_eq!(counted, u32::try_from(ids.len()).ok());
    ids
}

fn archive(ids: &[i64]) -> WriteCommand {
    WriteCommand::PurchaseSuggestions(SuggestionCommand::Batch(SuggestionBatch {
        ids: ids.iter().copied().map(SuggestionId).collect(),
        change: StaffChange::Archive(true),
        at: "2026-12-11T09:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
    }))
}

#[test]
fn an_account_finds_and_changes_the_suggestions_of_its_branches_and_of_none() {
    let (_dir, store) = library(false);
    assert_eq!(pending(&store, DESK), [1, 2, 3]);

    let (_dir, store) = library(true);
    assert_eq!(pending(&store, NETWORK), [1, 2, 3]);
    assert_eq!(pending(&store, DESK), [1, 3]);
    // One of another branch refuses the whole selection, and nothing is archived.
    let refused = WriteRefusal::PurchaseSuggestions(SuggestionRefusal::OtherBranch);
    assert_eq!(send(&store, DESK, archive(&[1, 2])), Err(refused));
    assert_eq!(pending(&store, DESK), [1, 3]);
    send(&store, DESK, archive(&[1, 3])).unwrap();
    assert_eq!(pending(&store, DESK), Vec::<i64>::new());
    send(&store, NETWORK, archive(&[2])).unwrap();
}

#[test]
fn a_subscription_of_another_branch_is_not_changed() {
    let close = |id| {
        WriteCommand::Subscriptions(SubscriptionCommand::Close {
            id: SubscriptionId(id),
            row_version: 1,
        })
    };
    let note = |id| {
        WriteCommand::RoutingLists(RoutingListCommand {
            subscription: SubscriptionId(id),
            row_version: 0,
            change: RoutingChange::Note("Devolver na sexta".to_owned()),
        })
    };
    let (_dir, store) = library(false);
    send(&store, DESK, note(2)).unwrap();
    send(&store, DESK, close(2)).unwrap();

    let (_dir, store) = library(true);
    assert_eq!(
        send(&store, DESK, note(2)),
        Err(WriteRefusal::RoutingLists(RoutingListRefusal::OtherBranch))
    );
    assert_eq!(
        send(&store, DESK, close(2)),
        Err(WriteRefusal::Subscriptions(
            SubscriptionRefusal::OtherBranch
        ))
    );
    send(&store, DESK, note(1)).unwrap();
    send(&store, DESK, close(1)).unwrap();
    send(&store, NETWORK, close(2)).unwrap();
}
