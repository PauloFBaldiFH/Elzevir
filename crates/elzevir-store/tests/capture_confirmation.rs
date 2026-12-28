// SPDX-License-Identifier: GPL-3.0-or-later
//! Native capture approval through the real single writer.
#![allow(clippy::unwrap_used, reason = "integration test fixtures")]

use elzevir_app::ai_center::AiLimits;
use elzevir_app::capture_confirmation::{ApprovalTicket, Confirmation, PrepareError};
use elzevir_app::capture_lookup::{CaptureLookup, IsbnEvidence, LocalCandidates, SourceCandidate};
use elzevir_app::capture_review::CaptureReview;
use elzevir_app::capture_selection::{Choice, FieldChoices};
use elzevir_app::capture_usage::{
    Allowance, AuditedProposal, DailyLimit, Day, Event, LimitOf, Operation, Outcome, Profile,
    ReportedUsage,
};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::drafts::{DraftSummary, SourceOutcome, SourceResult};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::capture::CaptureFields;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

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

fn review() -> CaptureReview {
    let fields = CaptureFields {
        work_title: Some("unselected source title".into()),
        isbns: vec![ISBN.into()],
        ..Default::default()
    };
    CaptureLookup {
        isbn: ISBN.into(),
        local: LocalCandidates::default(),
        sources: vec![SourceResult {
            source: "test".into(),
            outcome: SourceOutcome::Found {
                kept: None,
                loosened: Vec::new(),
                total: 1,
                skipped: 0,
                missing: 0,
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
    .unwrap()
}

fn command(
    store: &ElzevirStore,
    id: u8,
    title: &str,
    expires: i64,
    distinct: bool,
) -> Result<Confirmation, PrepareError> {
    review()
        .match_selection(
            FieldChoices {
                title: Choice::Replace(title.into()),
                contributions: Choice::Omit,
                isbns: Choice::Edition,
                ..FieldChoices::default()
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
    assert!(audit.get("assistance").is_none());
    assert_eq!(audit["isbns"]["Edition"]["Draft"]["origin"], "sru:test");
    assert!(!payload.contains("Family"));
    // The new Work and the new Instance both say in their History where they came from.
    let made = store.confirm_capture(ACTOR, first.clone()).unwrap();
    for block in [
        EntityRef {
            entity: EntityKind::Work,
            id: made.work.0,
        },
        EntityRef {
            entity: EntityKind::Instance,
            id: made.instance.0,
        },
    ] {
        let mut lines = store.history(block, 9).unwrap();
        assert_eq!(lines.len(), 1);
        let line = entry(lines.remove(0));
        assert_eq!(line.actor.as_deref(), Some("tester"));
        assert_eq!(line.change, Change::CreatedFromPhotographs);
    }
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
                ..FieldChoices::default()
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
                ..FieldChoices::default()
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

fn authorize() -> Event {
    Event::Authorized {
        profile: Profile::new("sentinel provider", "sentinel model"),
        operation: Operation::Photos {
            images: 2,
            bytes: 123_456,
        },
        allowance: allowance(None, None),
    }
}

/// Limits for the day of the running test, which the audit dates in UTC.
fn allowance(institution: Option<u32>, operator: Option<u32>) -> Allowance {
    Allowance {
        limits: AiLimits {
            institution,
            operator,
        },
        day: Day::of(jiff::Timestamp::now(), &jiff::tz::TimeZone::UTC).unwrap(),
    }
}

fn finish(authorization: i64) -> Event {
    Event::Finished {
        authorization,
        outcome: Outcome::Rejected,
        usage: Some(ReportedUsage {
            input_tokens: 21,
            output_tokens: 0,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: Some(8),
        }),
    }
}

#[test]
fn assistance_uses_the_institution_audit_without_recording_evidence_or_creating_records() {
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    let record = |event| store.audit_capture(ACTOR, scope, event);
    let first = record(authorize()).unwrap();
    let second = record(finish(first)).unwrap();
    let read = |seq: i64, kind: &str| {
        let raw: String = db.query_row(
            "SELECT command FROM audit_log WHERE seq=?1 AND kind=?2 AND actor=1 AND at IS NOT NULL",
            (seq, kind), |r| r.get(0)).unwrap();
        assert!(!raw.contains("sentinel"));
        serde_json::from_str::<serde_json::Value>(&raw).unwrap()
    };
    let start = read(first, "catalog.capture_authorized");
    assert_eq!(
        start,
        serde_json::json!({
            "operation": {"photos": {"images": 2, "bytes": 123_456}},
            "profile": {
                "model_sha256": "a9a0ff859b9a00b1df63bbcfe120c1335569fa71b8b43f41e0d7da9f2208bec3",
                "provider_sha256": "843a6cf4c75b38926d6c2cfe7679218d11722fd5ff58e68c3cf77677dad6032b"
            }
        })
    );
    assert_eq!(
        read(second, "catalog.capture_finished"),
        serde_json::json!({
            "authorization": first, "outcome": "rejected",
            "usage":{"input_tokens":21, "output_tokens":0, "cache_creation_input_tokens":null, "cache_read_input_tokens":8}
        })
    );
    let gap = record(Event::Authorized {
        profile: Profile::new("example", "text"),
        operation: Operation::SuggestGaps,
        allowance: allowance(None, None),
    })
    .unwrap();
    let failed = record(Event::Finished {
        authorization: gap,
        outcome: Outcome::Failed,
        usage: None,
    })
    .unwrap();
    assert_eq!(
        read(failed, "catalog.capture_finished"),
        serde_json::json!({"authorization": gap, "outcome": "failed", "usage": null})
    );
    assert_eq!(counts(&db), (0, 0, 0, 0));
}

#[test]
fn only_one_concurrent_completion_can_claim_an_authorization() {
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    let first = store.audit_capture(ACTOR, scope, authorize()).unwrap();
    let complete = || store.audit_capture(ACTOR, scope, finish(first));
    std::thread::scope(|threads| {
        let other = threads.spawn(complete);
        let results = [complete(), other.join().unwrap()];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(results.iter().any(|r| matches!(
            r,
            Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict))
        )));
    });
    assert!(
        store
            .audit_capture(ACTOR, scope, finish(first + 1))
            .is_err()
    );
    assert!(store.audit_capture(ACTOR, scope, finish(i64::MAX)).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM audit_log", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn unauthorized_or_cross_institution_attempts_roll_back_even_on_completion() {
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    let mut other = scope;
    other[0] ^= 1;
    let command = WriteCommand::CaptureUsage(scope, Box::new(authorize()));
    assert!(!format!("{command:?}").contains("sentinel"));
    assert!(serde_json::to_string(&command).is_err());
    assert!(serde_json::from_str::<WriteCommand>(r#"{"CaptureUsage":null}"#).is_err());
    assert!(store.submit(command).unwrap().wait().is_err());
    assert!(store.audit_capture(StaffId(2), scope, authorize()).is_err());
    assert!(store.audit_capture(ACTOR, other, authorize()).is_err());
    let first = store.audit_capture(ACTOR, scope, authorize()).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id,login,password_hash) VALUES(2,'second','fixture');
        INSERT INTO staff_permissions SELECT 2,permission FROM staff_permissions WHERE staff_id=1;",
    )
    .unwrap();
    assert!(
        store
            .audit_capture(StaffId(2), scope, finish(first))
            .is_err()
    );
    assert!(store.audit_capture(ACTOR, other, finish(first)).is_err());
    db.execute(
        "DELETE FROM staff_permissions WHERE staff_id=1 AND permission=?1",
        [Permission::Cataloguing.as_str()],
    )
    .unwrap();
    assert!(store.audit_capture(ACTOR, scope, finish(first)).is_err());
    assert!(store.audit_capture(ACTOR, scope, authorize()).is_err());
    db.execute("INSERT INTO disabled_staff(staff_id) VALUES(2)", [])
        .unwrap();
    assert!(store.audit_capture(StaffId(2), scope, authorize()).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM audit_log", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(counts(&db), (0, 0, 0, 0));
}

#[test]
fn a_failed_audit_commit_is_not_a_receipt_and_replays_stay_blocked_after_restart() {
    let (dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    let first = store.audit_capture(ACTOR, scope, authorize()).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_usage BEFORE INSERT ON audit_log
        BEGIN SELECT RAISE(ABORT,'fixture'); END;",
    )
    .unwrap();
    for event in [authorize(), finish(first)] {
        assert!(matches!(
            store.audit_capture(ACTOR, scope, event),
            Err(CommandFailed::Storage(_))
        ));
    }
    db.execute_batch("DROP TRIGGER fail_usage").unwrap();
    store.audit_capture(ACTOR, scope, finish(first)).unwrap();
    store.shutdown().unwrap();
    let reopened = ElzevirStore::open(
        &dir.path().join("library.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert!(matches!(
        reopened.audit_capture(ACTOR, scope, finish(first)),
        Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict))
    ));
    assert_eq!(
        db.query_row("SELECT count(*) FROM audit_log", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}

fn ticket(store: &ElzevirStore) -> ApprovalTicket {
    ApprovalTicket {
        institution: store.capture_institution().unwrap(),
        actor: ACTOR,
        review: [3; 16],
        revision: 1,
        id: [7; 16],
        expires: i64::MAX,
    }
}

fn proposal(store: &ElzevirStore, operation: Operation, fields: CaptureFields) -> AuditedProposal {
    let scope = store.capture_institution().unwrap();
    let authorization = store
        .audit_capture(
            ACTOR,
            scope,
            Event::Authorized {
                operation,
                profile: Profile::new("example", "model"),
                allowance: allowance(None, None),
            },
        )
        .unwrap();
    AuditedProposal::record(store, ACTOR, scope, authorization, fields, None).unwrap()
}

fn photograph(store: &ElzevirStore) -> AuditedProposal {
    proposal(
        store,
        Operation::Photos {
            images: 1,
            bytes: 400,
        },
        review().photograph,
    )
}

fn suggested() -> CaptureFields {
    CaptureFields {
        contributions: vec![(
            elzevir_domain::catalog::AgentKind::Person,
            "Suggested author".into(),
        )],
        ..Default::default()
    }
}

fn mixed() -> FieldChoices {
    FieldChoices {
        title: Choice::Photograph,
        contributions: Choice::Suggestion,
        isbns: Choice::Edition,
        ..FieldChoices::default()
    }
}

#[test]
fn selected_origins_link_to_their_exact_exchanges_and_bind_retries() {
    let (_dir, store, db) = institution();
    let photo = photograph(&store);
    let suggestion = proposal(&store, Operation::SuggestGaps, suggested());
    let review = review();
    let selection = review
        .match_selection(mixed(), Some(suggestion.fields()), &store)
        .unwrap();
    let prepare = |image| {
        review
            .confirm_audited(
                ticket(&store),
                mixed(),
                image,
                Some(&suggestion),
                selection.matches().clone(),
                false,
            )
            .unwrap()
    };
    let first = prepare(&photo);
    assert!(first.origins().get("assistance").is_none());
    let other = prepare(&photograph(&store));
    assert_ne!(first.fingerprint(), other.fingerprint());
    let created = store.confirm_capture(ACTOR, first.clone()).unwrap();
    assert_eq!(store.confirm_capture(ACTOR, first).unwrap(), created);
    assert!(store.confirm_capture(ACTOR, other).is_err());
    assert_eq!(counts(&db), (1, 1, 1, 2));
    let effects: String = db
        .query_row(
            "SELECT group_concat(kind, ',' ORDER BY kind) FROM effect_outbox",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        effects,
        "authorities.reindex_authority,catalog.reindex_instance"
    );
    let raw: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind='catalog.confirm_capture'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains("Suggested author"));
    assert!(!raw.contains("unselected source title"));
    let audit: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(audit["title"], "Photograph");
    assert_eq!(audit["contributions"], "Suggestion");
    assert_eq!(audit["isbns"]["Edition"]["Draft"]["origin"], "sru:test");
    assert_eq!(
        audit["assistance"],
        serde_json::json!({"Photograph":2,"Suggestion":4})
    );
}

#[test]
fn unselected_proposals_do_not_change_legacy_receipts_or_operator_attribution() {
    let (_dir, store, db) = institution();
    let photo = photograph(&store);
    let suggestion = proposal(&store, Operation::SuggestGaps, suggested());
    let review = review();
    let manual = || FieldChoices {
        title: Choice::Replace("unselected source title".into()),
        contributions: Choice::Omit,
        isbns: Choice::Edition,
        ..FieldChoices::default()
    };
    let selection = review.match_selection(manual(), None, &store).unwrap();
    let audited = review
        .confirm_audited(
            ticket(&store),
            manual(),
            &photo,
            Some(&suggestion),
            selection.matches().clone(),
            false,
        )
        .unwrap();
    let original = selection.confirm(ticket(&store), false).unwrap();
    assert_eq!(audited, original);
    store.confirm_capture(ACTOR, audited).unwrap();
    let next = review
        .match_selection(mixed(), Some(suggestion.fields()), &store)
        .unwrap();
    assert!(!next.matches().candidates.is_empty());
    let mut second = ticket(&store);
    second.id = [8; 16];
    let duplicate = |distinct| {
        review.confirm_audited(
            second.clone(),
            FieldChoices {
                title: Choice::Edition,
                ..mixed()
            },
            &photo,
            Some(&suggestion),
            next.matches().clone(),
            distinct,
        )
    };
    assert!(duplicate(false).is_err());
    store
        .confirm_capture(ACTOR, duplicate(true).unwrap())
        .unwrap();
    let links: String = db
        .query_row(
            "SELECT json_extract(command,'$.assistance') FROM audit_log
         WHERE kind='catalog.confirm_capture' ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&links).unwrap(),
        serde_json::json!({"Suggestion":4})
    );
}

#[test]
fn unrelated_evidence_cannot_be_attributed_to_the_operator_or_the_wrong_capability() {
    let (_dir, store, db) = institution();
    let photo = photograph(&store);
    let suggestion = proposal(&store, Operation::SuggestGaps, suggested());
    let review = review();
    let selection = review
        .match_selection(mixed(), Some(suggestion.fields()), &store)
        .unwrap();
    let prepare = |ticket, image| {
        review.confirm_audited(
            ticket,
            mixed(),
            image,
            Some(&suggestion),
            selection.matches().clone(),
            false,
        )
    };
    let mut other = ticket(&store);
    other.actor = StaffId(2);
    assert!(prepare(other, &photo).is_err());
    let mut other = ticket(&store);
    other.institution[0] ^= 1;
    assert!(prepare(other, &photo).is_err());
    let changed = proposal(
        &store,
        Operation::Photos {
            images: 1,
            bytes: 42,
        },
        suggested(),
    );
    assert!(prepare(ticket(&store), &changed).is_err());
    // Only the reading of a title page answers for one, not the subjects of a photograph.
    let subjects = Operation::Subjects {
        images: 1,
        bytes: 400,
    };
    let others = [Operation::SuggestGaps, subjects]
        .map(|operation| proposal(&store, operation, review.photograph.clone()));
    for wrong in &others {
        let invalid = prepare(ticket(&store), wrong).unwrap();
        assert!(matches!(
            store.confirm_capture(ACTOR, invalid),
            Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict))
        ));
    }
    let valid = prepare(ticket(&store), &photo).unwrap();
    db.execute(
        "UPDATE audit_log SET command=json_set(command,'$.outcome','rejected') WHERE seq=4",
        [],
    )
    .unwrap();
    assert!(matches!(
        store.confirm_capture(ACTOR, valid),
        Err(CommandFailed::Rejected(WriteRefusal::CaptureConflict))
    ));
    assert_eq!(counts(&db), (0, 0, 0, 0));
}

#[test]
fn one_daily_allowance_spans_operators_models_and_operations() {
    use elzevir_app::ai_settings::CaptureSettings;
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id,login,password_hash) VALUES (2,'other','fixture')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO staff_permissions SELECT 2,permission FROM staff_permissions WHERE staff_id=1",
        [],
    )
    .unwrap();
    let limited = |model: &str, max| Event::Authorized {
        profile: Profile::new("host", model),
        operation: Operation::SuggestGaps,
        allowance: allowance(Some(max), None),
    };
    let first = store.audit_capture(ACTOR, scope, authorize()).unwrap();
    let second = store
        .audit_capture(StaffId(2), scope, limited("text", 2))
        .unwrap();
    assert!(matches!(
        store.audit_capture(ACTOR, scope, limited("changed", 2)),
        Err(CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(_)))
    ));
    store.audit_capture(ACTOR, scope, finish(first)).unwrap();
    let today = || {
        store
            .daily_usage(allowance(None, None).day)
            .unwrap()
            .unwrap()
    };
    let usage = today();
    assert_eq!((usage.photos, usage.suggestions, usage.finished), (1, 1, 1));
    assert_eq!(
        (usage.reported, usage.input_tokens, usage.cached_tokens),
        (1, 29, 8)
    );
    // A reply today to yesterday's request must not affect today's totals.
    db.execute(
        "UPDATE audit_log SET at='2000-01-01T23:59:59Z' WHERE seq=?1",
        [first],
    )
    .unwrap();
    assert_eq!(today().finished, 0);
    store
        .audit_capture(
            StaffId(2),
            scope,
            Event::Finished {
                authorization: second,
                outcome: Outcome::Failed,
                usage: None,
            },
        )
        .unwrap();
    let usage = today();
    assert_eq!((usage.finished, usage.failed, usage.reported), (1, 1, 0));
    assert_eq!(usage.photos, 0);
    store
        .audit_capture(ACTOR, scope, limited("changed", 2))
        .unwrap();
}

#[test]
fn concurrent_authorizations_cannot_spend_the_last_slot_twice() {
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    let submit = || {
        store.audit_capture(
            ACTOR,
            scope,
            Event::Authorized {
                profile: Profile::new("host", "model"),
                operation: Operation::SuggestGaps,
                allowance: allowance(Some(1), None),
            },
        )
    };
    let results = std::thread::scope(|s| {
        let a = s.spawn(submit);
        let b = s.spawn(submit);
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(
                r,
                Err(CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(_)))
            ))
            .count(),
        1
    );
}

#[test]
fn daily_usage_keeps_large_exact_counters_and_says_what_came_from_the_cache() {
    use elzevir_app::ai_settings::CaptureSettings;
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    for _ in 0..2 {
        let authorization = store.audit_capture(ACTOR, scope, authorize()).unwrap();
        let mut event = finish(authorization);
        if let Event::Finished {
            usage: Some(usage), ..
        } = &mut event
        {
            usage.input_tokens = u64::MAX;
            usage.output_tokens = 42;
        }
        store.audit_capture(ACTOR, scope, event).unwrap();
    }
    let usage = store
        .daily_usage(allowance(None, None).day)
        .unwrap()
        .unwrap();
    assert_eq!(usage.reported, 2);
    assert_eq!(usage.input_tokens, 2 * (u128::from(u64::MAX) + 8));
    assert_eq!(usage.cached_tokens, 16);
    assert_eq!(usage.output_tokens, 84);
}

#[test]
fn a_person_has_a_limit_of_their_own_and_what_was_not_sent_is_returned() {
    use elzevir_app::ai_settings::CaptureSettings;
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id,login,password_hash) VALUES (2,'other','fixture');
         INSERT INTO staff_permissions
             SELECT 2,permission FROM staff_permissions WHERE staff_id=1;",
    )
    .unwrap();
    let ask = |who, institution, operator| {
        store.audit_capture(
            who,
            scope,
            Event::Authorized {
                profile: Profile::new("host", "model"),
                operation: Operation::SuggestGaps,
                allowance: allowance(institution, operator),
            },
        )
    };
    let end = |who, authorization, outcome| {
        store
            .audit_capture(
                who,
                scope,
                Event::Finished {
                    authorization,
                    outcome,
                    usage: None,
                },
            )
            .unwrap();
    };
    let reached = |result: Result<i64, _>| match result {
        Err(CommandFailed::Rejected(WriteRefusal::CaptureDailyLimit(limit))) => limit,
        other => panic!("not a limit: {other:?}"),
    };
    let first = ask(ACTOR, Some(2), Some(1)).unwrap();
    let own = DailyLimit {
        of: LimitOf::Operator,
        limit: 1,
    };
    assert_eq!(reached(ask(ACTOR, Some(2), Some(1))), own);
    // The other person has their own place, and takes the last of the institution.
    let second = ask(StaffId(2), Some(2), Some(1)).unwrap();
    let all = DailyLimit {
        of: LimitOf::Institution,
        limit: 2,
    };
    assert_eq!(reached(ask(ACTOR, Some(2), None)), all);
    end(ACTOR, first, Outcome::NotSent);
    let again = ask(ACTOR, Some(2), Some(1)).unwrap();
    end(StaffId(2), second, Outcome::Failed);
    end(ACTOR, again, Outcome::Empty);
    assert_eq!(reached(ask(StaffId(2), Some(2), None)), all);
    let usage = store
        .daily_usage(allowance(None, None).day)
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            usage.suggestions,
            usage.not_sent,
            usage.failed,
            usage.finished
        ),
        (3, 1, 1, 3)
    );
}

#[test]
fn the_use_of_a_period_is_told_by_person_and_function() {
    use elzevir_app::{ai_center::AiFunction, ai_settings::CaptureSettings};
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    db.execute_batch(
        "UPDATE staff_accounts SET login='zelia' WHERE id=1;
         INSERT INTO staff_accounts (id,login,password_hash) VALUES (2,'ana','fixture');
         INSERT INTO staff_permissions
             SELECT 2,permission FROM staff_permissions WHERE staff_id=1;",
    )
    .unwrap();
    let suggest = |who| {
        let event = Event::Authorized {
            profile: Profile::new("host", "model"),
            operation: Operation::SuggestGaps,
            allowance: allowance(None, None),
        };
        store.audit_capture(who, scope, event).unwrap()
    };
    let end = |who, authorization, outcome| {
        let event = Event::Finished {
            authorization,
            outcome,
            usage: None,
        };
        store.audit_capture(who, scope, event).unwrap();
    };
    let photos = store.audit_capture(ACTOR, scope, authorize()).unwrap();
    store.audit_capture(ACTOR, scope, finish(photos)).unwrap();
    end(ACTOR, suggest(ACTOR), Outcome::Failed);
    suggest(ACTOR);
    // Nothing of this one left the server, so this person asked nothing of anyone.
    end(StaffId(2), suggest(StaffId(2)), Outcome::NotSent);
    let told = || -> Vec<_> {
        store
            .usage_by_person(allowance(None, None).day)
            .unwrap()
            .into_iter()
            .map(|line| {
                let tokens = (line.reported, line.input_tokens, line.output_tokens);
                (
                    line.login,
                    line.function,
                    line.exchanges,
                    line.failed,
                    tokens,
                )
            })
            .collect()
    };
    let zelia = || Some("zelia".to_owned());
    let mut expected = vec![
        (zelia(), AiFunction::Photos, 1, 0, (1, 29, 0)),
        (zelia(), AiFunction::Suggestions, 2, 1, (0, 0, 0)),
    ];
    assert_eq!(told(), expected);
    suggest(StaffId(2));
    let ana = (Some("ana".into()), AiFunction::Suggestions, 1, 0, (0, 0, 0));
    expected.insert(0, ana);
    assert_eq!(told(), expected);
    // What belongs to another day stays out.
    db.execute("UPDATE audit_log SET at='2000-01-01T00:00:00Z'", [])
        .unwrap();
    assert!(told().is_empty());
}

/// The texts and the languages of a title page, chosen from the photograph.
fn stated_page(publisher: &str) -> CaptureReview {
    use elzevir_domain::capture::StatedText;

    let mut review = review();
    review.photograph.stated = [
        (StatedText::Edition, "3ª edição"),
        (StatedText::Place, "Olinda"),
        (StatedText::Publisher, publisher),
        (StatedText::Date, "2008"),
        (StatedText::Extent, "256 p."),
        (StatedText::Series, "Coleção Azul ; 4"),
    ]
    .map(|(text, value)| (text, value.to_owned()))
    .into();
    review.photograph.languages = vec!["por".into(), "spa".into()];
    review
}

fn from_the_page(store: &ElzevirStore, publisher: &str) -> Confirmation {
    use elzevir_domain::capture::StatedText;

    let choices = FieldChoices {
        title: Choice::Photograph,
        contributions: Choice::Omit,
        isbns: Choice::Photograph,
        stated: StatedText::ALL
            .map(|text| (text, Choice::Photograph))
            .into(),
        languages: Choice::Photograph,
    };
    stated_page(publisher)
        .match_selection(choices, None, store)
        .unwrap()
        .confirm(ticket(store), false)
        .unwrap()
}

#[test]
fn a_title_page_becomes_a_record_that_marc_carries_and_the_next_review_reads() {
    use elzevir_app::capture_lookup::lookup_photograph;
    use elzevir_app::capture_review::FieldStatus;
    use elzevir_app::export::{RecordFormat, export_record};
    use elzevir_app::marc_mapping::marc_to_bibframe;
    use elzevir_marc::{Limits, Record, RecordRef};

    let (_dir, store, db) = institution();
    let other = from_the_page(&store, "Editora Mangue");
    let created = store
        .confirm_capture(ACTOR, from_the_page(&store, "Editora Buriti"))
        .unwrap();
    // The same confirmation with another publisher is not a retry of it.
    assert!(store.confirm_capture(ACTOR, other).is_err());
    let raw: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind='catalog.confirm_capture'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let audit: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(audit["publisher"], "Photograph");
    assert_eq!(audit["languages"], "Photograph");
    assert!(!raw.contains("Buriti"));

    let page = stated_page("Editora Buriti").photograph;
    let marc = export_record(
        &store,
        created.instance,
        RecordFormat::Marc21,
        &Limits::default(),
    )
    .unwrap()
    .unwrap();
    let record = Record::from_ref(&RecordRef::parse(&marc, &Limits::default()).unwrap());
    let back = marc_to_bibframe(&record, None).unwrap();
    let instance = &back.instance;
    let texts = [
        &instance.edition,
        &instance.place,
        &instance.publisher,
        &instance.date,
        &instance.extent,
        &instance.series,
    ]
    .map(|text| text.clone().unwrap());
    assert_eq!(
        texts.to_vec(),
        page.stated.values().cloned().collect::<Vec<_>>()
    );
    assert_eq!(back.languages, page.languages);

    let again = lookup_photograph(page, 0, &store, None)
        .unwrap()
        .review_local(created.instance, &store)
        .unwrap();
    assert!(again.stated.values().all(|one| *one == FieldStatus::Agrees));
    assert_eq!(again.languages, FieldStatus::Agrees);
}
