// SPDX-License-Identifier: GPL-3.0-or-later
//! Subscriptions are found by the title and ISSN of their Instance, follow its changes,
//! and leave the index when deleted (docs/specs/serials/subscriptions.md, item 20).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, NewIdentifier,
    WorkChange,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_search::{
    SubscriptionIndex, SubscriptionQuery, SubscriptionState, index_subscriptions_until,
};
use elzevir_app::subscriptions::{
    SubscriptionCommand, SubscriptionDraft, SubscriptionId, SubscriptionOutput, Subscriptions,
};
use elzevir_domain::catalog::{BranchId, IdentifierKind, InstanceId};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use elzevir_search::TantivySubscriptions;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const LIBRARIAN: StaffId = StaffId(1);

fn library() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
             INSERT INTO staff_permissions VALUES (1, 'staff_interface'),
                 (1, 'create_subscriptions'), (1, 'edit_subscriptions'),
                 (1, 'delete_subscriptions');
             INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Bairro');",
        )
        .unwrap();
    (dir, store)
}

fn journal(store: &ElzevirStore, title: &str, issn: &str) -> InstanceId {
    let record = new_record(
        vec![WorkChange::Title(title.to_owned())],
        vec![InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Issn,
            value: issn.to_owned(),
            qualifier: None,
        }])],
    )
    .unwrap();
    let output = store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = output else {
        panic!("a new record answers with its Instance, got {output:?}")
    };
    instance
}

fn subscribe(store: &ElzevirStore, instance: InstanceId, branch: i64) -> SubscriptionId {
    let first = date(2026, 1, 15);
    let draft = SubscriptionDraft {
        instance,
        branch: BranchId(branch),
        sublocation: None,
        collection: None,
        adds_items: false,
        item_policy: None,
        previous_policy: None,
        vendor: None,
        frequency: FrequencyId(7),
        pattern: PatternId(1),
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
            call_number: Some("050 R454".to_owned()),
            note: None,
            staff_note: None,
        },
        history: elzevir_app::subscriptions::HistorySettings::default(),
    };
    let command = SubscriptionCommand::Create {
        draft: Box::new(draft),
    };
    match Subscriptions::change(store, LIBRARIAN, command).unwrap() {
        SubscriptionOutput::Saved { id, .. } => id,
        other => panic!("a new subscription answers with its number, not {other:?}"),
    }
}

fn follow(store: &ElzevirStore, index: &TantivySubscriptions) {
    index_subscriptions_until(store, store, index, std::num::NonZeroUsize::MIN, || false).unwrap();
}

fn found(index: &TantivySubscriptions, words: &str, state: Option<SubscriptionState>) -> Vec<i64> {
    let asked = SubscriptionQuery {
        words,
        branch: None,
        vendor: None,
        state,
        ending: None,
        // 12 monthly issues from 15 January 2026 end on 15 January 2027.
        today: date(2027, 2, 1),
    };
    index
        .search(&asked, 0, 20)
        .unwrap()
        .subscriptions
        .into_iter()
        .map(|id| id.0)
        .collect()
}

#[test]
fn subscriptions_are_found_by_their_instance_and_follow_its_changes() {
    let (_dir, store) = library();
    let index = TantivySubscriptions::in_memory().unwrap();
    let review = journal(&store, "Revista Fictícia de Letras", "0034-7280");
    let bulletin = journal(&store, "Boletim Imaginário", "1234-5679");
    let first = subscribe(&store, review, 1);
    let second = subscribe(&store, bulletin, 2);
    follow(&store, &index);
    assert_eq!(found(&index, "letras", None), vec![first.0]);
    assert_eq!(found(&index, "00347280", None), vec![first.0]);
    assert_eq!(found(&index, "r454", None), vec![second.0, first.0]);
    assert_eq!(
        found(&index, "", Some(SubscriptionState::Expired)),
        vec![second.0, first.0]
    );

    // A new title of the Instance is found once the indexer catches up.
    let version = store.instance(review).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance: review,
                row_version: version,
                changes: vec![InstanceChange::Title("Cadernos Fictícios".to_owned())],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    follow(&store, &index);
    assert_eq!(found(&index, "cadernos", None), vec![first.0]);
    assert!(found(&index, "letras", None).is_empty());

    // A deleted subscription leaves the index.
    let row_version = store.subscription(second).unwrap().unwrap().row_version;
    Subscriptions::change(
        &store,
        LIBRARIAN,
        SubscriptionCommand::Delete {
            id: second,
            row_version,
        },
    )
    .unwrap();
    follow(&store, &index);
    assert_eq!(found(&index, "", None), vec![first.0]);
    assert!(index.cursor().unwrap() > 0);
}
