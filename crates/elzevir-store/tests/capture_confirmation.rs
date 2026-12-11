// SPDX-License-Identifier: GPL-3.0-or-later
//! Native capture approval through the real single writer.
#![allow(clippy::unwrap_used, reason = "integration test fixtures")]

use elzevir_app::capture_confirmation::{ApprovalTicket, Confirmation, PrepareError};
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, LocalCandidates, SourceCandidate};
use elzevir_app::capture_selection::{Choice, FieldChoices};
use elzevir_app::drafts::{DraftSummary, SourceOutcome, SourceResult};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::capture::CaptureFields;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const ISBN: &str = "9780306406157";
const ACTOR: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id,login,password_hash) VALUES (1,'tester','fixture')",
        [],
    )
    .unwrap();
    for grant in [Permission::StaffInterface, Permission::Cataloguing] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (1,?1)",
            [grant.as_str()],
        )
        .unwrap();
    }
    (dir, store, db)
}

fn command(
    store: &ElzevirStore,
    id: u8,
    title: &str,
    expires: i64,
    distinct: bool,
) -> Result<Confirmation, PrepareError> {
    let fields = CaptureFields {
        work_title: Some("unselected source title".into()),
        isbns: vec![ISBN.into()],
        ..Default::default()
    };
    let review = CaptureLookup {
        isbn: ISBN.into(),
        local: LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "test".into(),
            outcome: SourceOutcome::Found {
                total: 1,
                skipped: 0,
                drafts: vec![SourceCandidate {
                    origin: "sru:test".into(),
                    summary: DraftSummary::default(),
                    description: Some(fields.clone()),
                    evidence: IsbnEvidence::Exact,
                }],
            },
        }],
    }
    .review_source(fields, 0, 0)
    .unwrap();
    review
        .match_selection(
            FieldChoices {
                title: Choice::Replace(title.into()),
                contributions: Choice::Omit,
                isbns: Choice::Edition,
            },
            None,
            store,
        )?
        .confirm(
            ApprovalTicket {
                institution: store.capture_institution().unwrap(),
                id: [id; 16],
                review: [1; 16],
                revision: 1,
                actor: ACTOR,
                expires,
            },
            distinct,
        )
}

fn counts(db: &rusqlite::Connection) -> (i64, i64, i64, i64) {
    db.query_row("SELECT (SELECT count(*) FROM instances), (SELECT count(*) FROM capture_confirmations),
        (SELECT count(*) FROM audit_log WHERE kind='catalog.confirm_capture'), (SELECT count(*) FROM effect_outbox)", [],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap()
}

#[test]
fn concurrent_retry_is_one_creation_and_changed_or_stale_commands_roll_back() {
    let (_dir, store, db) = institution();
    let first = command(&store, 1, "Family", i64::MAX, false).unwrap();
    let stale = command(&store, 2, "Another", i64::MAX, false).unwrap();
    let conflict = command(&store, 1, "Changed", i64::MAX, false).unwrap();
    std::thread::scope(|scope| {
        let other = scope.spawn(|| store.confirm_capture(ACTOR, first.clone()).unwrap());
        assert_eq!(
            store.confirm_capture(ACTOR, first.clone()).unwrap(),
            other.join().unwrap()
        );
    });
    assert!(store.confirm_capture(ACTOR, conflict).is_err());
    assert!(store.confirm_capture(ACTOR, stale).is_err());
    assert!(command(&store, 2, "Another", i64::MAX, false).is_err());
    assert_eq!(counts(&db), (1, 1, 1, 1));
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind='catalog.confirm_capture'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let audit: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(audit["title"], "Operator");
    assert_eq!(audit["isbns"]["Edition"]["Draft"]["origin"], "sru:test");
    assert!(!payload.contains("Family"));
    store
        .confirm_capture(
            ACTOR,
            command(&store, 2, "Distinct", i64::MAX, true).unwrap(),
        )
        .unwrap();
    db.execute(
        "DELETE FROM staff_permissions WHERE permission=?1",
        [Permission::Cataloguing.as_str()],
    )
    .unwrap();
    assert!(store.confirm_capture(ACTOR, first).is_err());
    assert_eq!(counts(&db), (2, 2, 2, 2));
}

#[test]
fn wrong_scope_expiry_and_failed_receipt_leave_no_catalog_effects() {
    let (_dir, store, db) = institution();
    let (_other, other, _) = institution();
    let first = command(&store, 1, "Family", i64::MAX, false).unwrap();
    assert!(other.confirm_capture(ACTOR, first.clone()).is_err());
    assert!(store.confirm_capture(StaffId(2), first.clone()).is_err());
    assert!(
        store
            .confirm_capture(ACTOR, command(&store, 1, "Expired", 0, false).unwrap())
            .is_err()
    );
    db.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON capture_confirmations BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
    assert!(store.confirm_capture(ACTOR, first.clone()).is_err());
    assert_eq!(counts(&db), (0, 0, 0, 0));
    db.execute_batch("DROP TRIGGER fail_receipt").unwrap();
    store.confirm_capture(ACTOR, first).unwrap();
    assert_eq!(counts(&db), (1, 1, 1, 1));
}

#[test]
fn reopened_writer_replays_receipt_and_rechecks_the_local_source_after_isbn_omission() {
    use elzevir_app::capture_lookup::lookup_photograph;
    use elzevir_app::catalog::{CatalogCommand, WorkChange, WorkUpdate};
    use elzevir_app::commands::WriteCommand;
    let (dir, store, db) = institution();
    let first = command(&store, 1, "Source", i64::MAX, false).unwrap();
    let ids = store.confirm_capture(ACTOR, first.clone()).unwrap();
    store.shutdown().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert_eq!(store.confirm_capture(ACTOR, first.clone()).unwrap(), ids);

    let photo = CaptureFields {
        isbns: vec![ISBN.into()],
        ..Default::default()
    };
    let review = lookup_photograph(photo, 0, &store, None)
        .unwrap()
        .review_local(ids.instance, &store)
        .unwrap();
    let replaced = review
        .match_selection(
            FieldChoices {
                title: Choice::Edition,
                contributions: Choice::Omit,
                isbns: Choice::Replace(vec!["9780131103627".into()]),
            },
            None,
            &store,
        )
        .unwrap();
    assert_eq!(replaced.matches().isbns.keys(), &["9780131103627"]);
    assert!(replaced.matches().candidates.is_empty());
    let without_isbn = review
        .match_selection(
            FieldChoices {
                title: Choice::Edition,
                contributions: Choice::Omit,
                isbns: Choice::Omit,
            },
            None,
            &store,
        )
        .unwrap()
        .confirm(
            ApprovalTicket {
                id: [2; 16],
                ..first.ticket().clone()
            },
            false,
        )
        .unwrap();
    let (_, _, work, rev) = without_isbn.local().unwrap();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(
            WorkUpdate {
                work,
                row_version: rev,
                changes: vec![WorkChange::Title("Revised".into())],
            },
        ))))
        .unwrap()
        .wait()
        .unwrap();
    assert!(store.confirm_capture(ACTOR, without_isbn).is_err());
    assert_eq!(counts(&db).0, 1);
}
