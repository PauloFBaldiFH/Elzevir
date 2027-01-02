// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used, reason = "synthetic institution fixtures")]

use super::*;
use elzevir_ai::provider::ProviderError;
use elzevir_ai::validate_proposal;
use elzevir_app::{
    capture_usage::{DailyLimit, LimitOf},
    staff::Permission,
};
use elzevir_store::{ElzevirHandler, StoreConfig};
use serde_json::{Value, json};

const ACTOR: StaffId = StaffId(1);

fn institution() -> (tempfile::TempDir, Audit, rusqlite::Connection) {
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
    (dir, Audit::new(Arc::new(store), quota(None)).unwrap(), db)
}

fn quota(file: Option<u32>) -> Quota {
    Quota {
        file,
        zone: TimeZone::UTC,
    }
}

fn events(db: &rusqlite::Connection) -> Vec<Value> {
    let mut query = db
        .prepare("SELECT command FROM audit_log ORDER BY seq")
        .unwrap();
    query
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|raw| {
            let raw = raw.unwrap();
            assert!(!raw.contains("private"));
            serde_json::from_str(&raw).unwrap()
        })
        .collect()
}

fn profile() -> Profile {
    Profile::new("private provider", "private text model")
}

fn proposal() -> Reply<Proposal> {
    Reply::from(Ok(GapOutcome::Completed {
        suggestion: Some(validate_proposal(br#"{"Work":{"title":"private title"}}"#).unwrap()),
        usage: None,
    }))
}

#[tokio::test]
async fn only_a_committed_exchange_releases_a_scoped_proposal() {
    let (_dir, audit, db) = institution();
    let result = audit
        .exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
            assert_eq!(
                events(&db),
                [json!({"operation":"suggest_gaps", "profile":profile()})]
            );
            proposal()
        })
        .await
        .unwrap()
        .unwrap();
    let fields = result.fields_for(ACTOR, audit.scope).unwrap();
    assert_eq!(fields.work_title.as_deref(), Some("private title"));
    assert!(result.fields_for(StaffId(2), audit.scope).is_none());
    assert_eq!(
        events(&db)[1],
        json!({"authorization":1,"outcome":"proposed","usage":null})
    );
}

#[tokio::test]
async fn denied_before_dispatch_or_revoked_during_the_exchange() {
    let (_dir, audit, db) = institution();
    let denied = audit
        .exchange::<Proposal, _>(StaffId(2), profile(), Operation::SuggestGaps, || async {
            panic!("unauthorized dispatch")
        })
        .await;
    assert!(matches!(denied, Err(Error::Denied)));
    assert!(events(&db).is_empty());
    let revoked = audit
        .exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
            db.execute("DELETE FROM staff_permissions WHERE staff_id=1", [])
                .unwrap();
            proposal()
        })
        .await;
    assert!(matches!(revoked, Err(Error::Denied)));
    assert_eq!(events(&db).len(), 1);
}

fn usage() -> Usage {
    Usage {
        input_tokens: 11,
        output_tokens: 0,
        cache_creation_input_tokens: None,
        cache_read_input_tokens: Some(4),
    }
}

#[tokio::test]
async fn completed_responses_keep_exact_counters_even_without_usable_fields() {
    let (_dir, audit, db) = institution();
    let empty = Reply::from(Ok(GapOutcome::Completed {
        suggestion: None,
        usage: Some(usage()),
    }));
    let outside = Reply::from(Err(GapError::OutsideRequest {
        usage: Some(usage()),
    }));
    let invalid = Reply::from(Err(CaptureError::InvalidProposal {
        reason: elzevir_ai::ProposalError::InvalidIsbn,
        usage: Some(usage()),
    }));
    let photos = Operation::Photos {
        images: 1,
        bytes: 50,
    };
    for (operation, reply, outcome) in [
        (Operation::SuggestGaps, empty, "empty"),
        (Operation::SuggestGaps, outside, "rejected"),
        (photos, invalid, "rejected"),
    ] {
        let result = audit
            .exchange(ACTOR, profile(), operation, || async { reply })
            .await;
        if outcome == "empty" {
            assert!(matches!(result, Ok(None)));
        } else {
            assert!(matches!(result, Err(Error::Unavailable)));
        }
        let rows = events(&db);
        assert_eq!(
            rows.last().unwrap(),
            &json!({
                "authorization": rows.len() - 1, "outcome":outcome,
                "usage":{"input_tokens":11,"output_tokens":0,"cache_creation_input_tokens":null,"cache_read_input_tokens":4}
            })
        );
    }
}

#[tokio::test]
async fn invalid_photos_fail_locally_and_use_the_vision_identity() {
    let (_dir, audit, db) = institution();
    let client = HttpsProvider::new(
        elzevir_ai::provider::Protocol::ChatCompletions,
        "https://never-contact.example.org/v1/chat/completions",
        "synthetic-sentinel",
        std::time::Duration::from_secs(1),
    )
    .unwrap();
    let provider = CaptureProvider::new(
        client,
        "private provider",
        Some("private vision"),
        Some("private text model"),
    )
    .unwrap();
    assert_eq!(provider.text.unwrap().1, profile());
    let failed = audit
        .read(
            ACTOR,
            provider.vision.unwrap(),
            &provider.client,
            vec![vec![1, 2], vec![3]],
        )
        .await;
    assert!(matches!(failed, Err(Error::Unavailable)));
    assert_eq!(
        events(&db),
        [
            json!({"operation":{"photos":{"images":2,"bytes":3}}, "profile":Profile::new("private provider","private vision")}),
            json!({"authorization":1,"outcome":"not_sent","usage":null})
        ]
    );
}

#[tokio::test]
async fn subjects_have_their_own_operation_and_leave_only_after_the_audit() {
    let (_dir, audit, db) = institution();
    let operation = Operation::Subjects {
        images: 2,
        bytes: 70,
    };
    let terms = |reply: &[u8]| elzevir_ai::subjects::validate_subjects(reply).unwrap();
    let reading = |terms: Option<SubjectTerms>| {
        Reply::from(Ok(SubjectReading {
            terms,
            usage: Some(usage()),
        }))
    };
    let some = reading(Some(terms(br#"{"Work":{"subject":["private heading"]}}"#)));
    let read = audit.exchange(ACTOR, profile(), operation, || async { some });
    assert_eq!(
        read.await.unwrap(),
        Some(vec!["private heading".to_owned()])
    );
    let none = audit.exchange(ACTOR, profile(), operation, || async { reading(None) });
    assert_eq!(none.await.unwrap(), None);
    let rows = events(&db);
    assert_eq!(
        rows[0],
        json!({"operation":{"subjects":{"images":2,"bytes":70}}, "profile":profile()})
    );
    assert_eq!(rows[1]["outcome"], "proposed");
    assert_eq!(rows[3]["outcome"], "empty");
    // The use of the day counts them with the photographs.
    let store = Arc::clone(&audit.store);
    let day = Day::of(Timestamp::now(), &TimeZone::UTC).unwrap();
    let used = elzevir_app::ai_settings::CaptureSettings::daily_usage(&*store, day)
        .unwrap()
        .unwrap();
    assert_eq!((used.photos, used.suggestions), (2, 0));

    // Without the end in the audit, no heading leaves.
    db.execute_batch(
        "CREATE TRIGGER fail_finish BEFORE INSERT ON audit_log
         WHEN NEW.kind='catalog.capture_finished'
         BEGIN SELECT RAISE(ABORT, 'private failure'); END;",
    )
    .unwrap();
    let some = reading(Some(terms(br#"{"Work":{"subject":["private heading"]}}"#)));
    let lost = audit.exchange(ACTOR, profile(), operation, || async { some });
    assert!(matches!(lost.await, Err(Error::Unavailable)));
}

#[tokio::test]
async fn failed_completion_cannot_disclose_fields_or_retry() {
    let (_dir, audit, db) = institution();
    db.execute_batch(
        "CREATE TRIGGER fail_finish BEFORE INSERT ON audit_log
         WHEN NEW.kind='catalog.capture_finished'
         BEGIN SELECT RAISE(ABORT, 'private failure'); END;",
    )
    .unwrap();
    let mut calls = 0;
    let result = audit
        .exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
            calls += 1;
            proposal()
        })
        .await;
    assert!(matches!(result, Err(Error::Unavailable)));
    assert_eq!(calls, 1);
    assert_eq!(events(&db).len(), 1);
}

#[tokio::test]
async fn cancellation_during_dispatch_leaves_billing_unknown() {
    let (_dir, audit, db) = institution();
    let (started, sent) = tokio::sync::oneshot::channel();
    let exchange = audit.exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
        started.send(()).unwrap();
        std::future::pending::<Reply<Proposal>>().await
    });
    tokio::select! {
        result = sent => result.unwrap(),
        _ = exchange => panic!("unexpected completion"),
    }
    assert_eq!(
        events(&db),
        [json!({"operation":"suggest_gaps", "profile":profile()})]
    );
}

#[tokio::test]
async fn zero_daily_allowance_prevents_dispatch_and_leaves_no_audit_row() {
    let (_dir, mut audit, db) = institution();
    audit.quota = quota(Some(0));
    let dispatched = std::sync::atomic::AtomicBool::new(false);
    let result = audit
        .exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
            dispatched.store(true, std::sync::atomic::Ordering::Relaxed);
            proposal()
        })
        .await;
    assert!(matches!(
        result,
        Err(Error::DailyLimit(DailyLimit {
            of: LimitOf::Institution,
            limit: 0
        }))
    ));
    assert!(!dispatched.load(std::sync::atomic::Ordering::Relaxed));
    assert!(events(&db).is_empty());
}

#[tokio::test]
async fn what_never_left_gives_its_place_back_and_a_doubt_does_not() {
    let (_dir, mut audit, _db) = institution();
    audit.quota = quota(Some(1));
    let run = |reply| {
        audit.exchange(ACTOR, profile(), Operation::SuggestGaps, || async {
            Reply::from(reply)
        })
    };
    let exchange = |error| Err(GapError::Exchange(error));
    for error in [
        TransportError::Unreachable,
        TransportError::Busy,
        TransportError::Unreachable,
    ] {
        let result = run(exchange(error)).await;
        let said = match result {
            Err(Error::Provider(AiCause::Network)) => error == TransportError::Unreachable,
            Err(Error::Unavailable) => error == TransportError::Busy,
            _ => false,
        };
        assert!(said, "{error}");
    }
    // The deadline proves nothing about what left, so this one takes the only place.
    let result = run(exchange(TransportError::Timeout)).await;
    assert!(matches!(result, Err(Error::Provider(AiCause::Network))));
    let result = run(exchange(TransportError::Timeout)).await;
    assert!(matches!(result, Err(Error::DailyLimit(_))));
}

/// The operator is told a refused key from an account with no credit.
#[test]
fn a_reading_that_failed_says_what_somebody_can_act_on() {
    let cause = |error| match Reply::<Proposal>::of_photos(Err(CaptureError::Photo(
        PhotoError::Exchange(TransportError::Protocol(error)),
    ))) {
        Reply::Failed(cause) => cause,
        _ => panic!("the exchange failed"),
    };
    assert_eq!(cause(ProviderError::Unauthorized), Some(AiCause::Key));
    assert_eq!(cause(ProviderError::Http(402)), Some(AiCause::Limit));
    assert_eq!(cause(ProviderError::Unavailable), Some(AiCause::Network));
    assert_eq!(cause(ProviderError::Http(418)), None);
}
