// SPDX-License-Identifier: GPL-3.0-or-later
//! The turns of the assistant in the audit, through the real single writer
//! (docs/specs/interface/assistant.md, sections 5.1 and 10.1).
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test fixtures"
)]

use elzevir_app::ai_center::{AiFunction, AiLimits};
use elzevir_app::ai_settings::CaptureSettings as _;
use elzevir_app::assistant::audit::{TurnEvent, TurnOutcome};
use elzevir_app::assistant::tools::Tool;
use elzevir_app::capture_usage::{
    Allowance, DailyLimit, Day, Event, LimitOf, Operation, Outcome, Profile, ReportedUsage,
};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const ANA: StaffId = StaffId(1);
const BIA: StaffId = StaffId(2);
const OUT: StaffId = StaffId(3);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    for (id, login) in [(1, "ana"), (2, "bia"), (3, "caio")] {
        db.execute(
            "INSERT INTO staff_accounts (id,login,password_hash) VALUES (?1,?2,'fixture')",
            (id, login),
        )
        .unwrap();
        for grant in [
            Permission::StaffInterface,
            Permission::Cataloguing,
            Permission::Assistant,
        ] {
            if id == OUT.0 && grant == Permission::Assistant {
                continue;
            }
            db.execute(
                "INSERT INTO staff_permissions VALUES (?1,?2)",
                (id, grant.as_str()),
            )
            .unwrap();
        }
    }
    (dir, store, db)
}

fn today() -> Day {
    Day::of(jiff::Timestamp::now(), &jiff::tz::TimeZone::UTC).unwrap()
}

fn asked(institution: Option<u32>, operator: Option<u32>) -> TurnEvent {
    TurnEvent::Authorized {
        profile: Profile::new("provider.test", "model"),
        allowance: allowance(institution, operator),
    }
}

fn allowance(institution: Option<u32>, operator: Option<u32>) -> Allowance {
    Allowance {
        limits: AiLimits {
            institution,
            operator,
        },
        day: today(),
    }
}

fn ended(authorization: i64, outcome: TurnOutcome) -> TurnEvent {
    TurnEvent::Finished {
        authorization,
        outcome,
        tools: vec![Tool::SearchCatalog, Tool::ReadRecord],
        usage: (outcome == TurnOutcome::Answered).then_some(ReportedUsage {
            input_tokens: 900,
            output_tokens: 100,
            cache_creation_input_tokens: None,
            cache_read_input_tokens: Some(50),
        }),
    }
}

fn refusal<T: std::fmt::Debug>(outcome: Result<T, CommandFailed<WriteRefusal>>) -> WriteRefusal {
    match outcome {
        Err(CommandFailed::Rejected(refusal)) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

#[test]
fn a_turn_leaves_two_entries_that_say_nothing_of_what_was_said() {
    let (_dir, store, db) = institution();
    let scope = store.capture_institution().unwrap();
    let open = store.audit_turn(ANA, scope, asked(None, None)).unwrap();
    store
        .audit_turn(ANA, scope, ended(open, TurnOutcome::Answered))
        .unwrap();
    let mut rows = db
        .prepare("SELECT kind, command FROM audit_log WHERE kind LIKE 'assistant.%' ORDER BY seq")
        .unwrap();
    let rows: Vec<(String, serde_json::Value)> = rows
        .query_map([], |row| {
            let command: String = row.get(1)?;
            Ok((row.get(0)?, serde_json::from_str(&command).unwrap()))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows[0].0, "assistant.turn_authorized");
    assert_eq!(
        rows[0].1.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["profile"]
    );
    assert_eq!(rows[1].0, "assistant.turn_finished");
    assert_eq!(
        rows[1].1,
        serde_json::json!({
            "authorization": open,
            "outcome": "answered",
            "tools": ["search_catalog", "read_record"],
            "usage": {
                "input_tokens": 900,
                "output_tokens": 100,
                "cache_creation_input_tokens": null,
                "cache_read_input_tokens": 50,
            },
        })
    );
}

#[test]
fn an_end_needs_its_own_open_beginning() {
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    let open = store.audit_turn(ANA, scope, asked(None, None)).unwrap();
    let end = |who, of| store.audit_turn(who, scope, ended(of, TurnOutcome::Answered));
    assert_eq!(refusal(end(BIA, open)), WriteRefusal::CaptureConflict);
    assert_eq!(refusal(end(ANA, open + 40)), WriteRefusal::CaptureConflict);
    end(ANA, open).unwrap();
    assert_eq!(refusal(end(ANA, open)), WriteRefusal::CaptureConflict);
    // The end of a photograph does not close a question.
    let open = store.audit_turn(ANA, scope, asked(None, None)).unwrap();
    let photo = Event::Finished {
        authorization: open,
        outcome: Outcome::Failed,
        usage: None,
    };
    assert_eq!(
        refusal(store.audit_capture(ANA, scope, photo)),
        WriteRefusal::CaptureConflict
    );
}

#[test]
fn it_needs_the_permission_and_the_institution() {
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    for who in [OUT, StaffId(99)] {
        assert_eq!(
            refusal(store.audit_turn(who, scope, asked(None, None))),
            WriteRefusal::NotPermitted(Permission::Assistant)
        );
    }
    assert_eq!(
        refusal(store.audit_turn(ANA, [9; 16], asked(None, None))),
        WriteRefusal::CaptureConflict
    );
}

#[test]
fn a_question_is_one_request_of_the_limits_of_the_day() {
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    let photo = |who| {
        let event = Event::Authorized {
            operation: Operation::SuggestGaps,
            profile: Profile::new("provider.test", "model"),
            allowance: allowance(Some(3), Some(2)),
        };
        store.audit_capture(who, scope, event)
    };
    let ask = |who| store.audit_turn(who, scope, asked(Some(3), Some(2)));
    photo(ANA).unwrap();
    let open = ask(ANA).unwrap();
    let operator = WriteRefusal::CaptureDailyLimit(DailyLimit {
        of: LimitOf::Operator,
        limit: 2,
    });
    assert_eq!(refusal(ask(ANA)), operator);
    assert_eq!(refusal(photo(ANA)), operator);
    // What sent nothing gives its place back.
    store
        .audit_turn(ANA, scope, ended(open, TurnOutcome::NotSent))
        .unwrap();
    ask(ANA).unwrap();
    ask(BIA).unwrap();
    assert_eq!(
        refusal(ask(BIA)),
        WriteRefusal::CaptureDailyLimit(DailyLimit {
            of: LimitOf::Institution,
            limit: 3,
        })
    );
}

#[test]
fn questions_are_counted_apart_from_the_photographs() {
    let (_dir, store, _db) = institution();
    let scope = store.capture_institution().unwrap();
    for outcome in [
        TurnOutcome::Answered,
        TurnOutcome::Cut,
        TurnOutcome::Failed,
        TurnOutcome::NotSent,
    ] {
        let open = store.audit_turn(ANA, scope, asked(None, None)).unwrap();
        store.audit_turn(ANA, scope, ended(open, outcome)).unwrap();
    }
    let gaps = Event::Authorized {
        operation: Operation::SuggestGaps,
        profile: Profile::new("provider.test", "model"),
        allowance: allowance(None, None),
    };
    store.audit_capture(ANA, scope, gaps).unwrap();
    let day = store.daily_usage(today()).unwrap().unwrap();
    assert_eq!((day.questions, day.photos, day.suggestions), (4, 0, 1));
    assert_eq!((day.finished, day.failed, day.not_sent), (4, 1, 1));
    assert_eq!((day.input_tokens, day.output_tokens), (900, 100));
    let people = store.usage_by_person(today()).unwrap();
    let told: Vec<_> = people
        .iter()
        .map(|one| {
            (
                one.login.as_deref(),
                one.function,
                one.exchanges,
                one.failed,
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (Some("ana"), AiFunction::Conversation, 3, 1),
            (Some("ana"), AiFunction::Suggestions, 1, 0),
        ]
    );
}
