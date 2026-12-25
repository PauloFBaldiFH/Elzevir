// SPDX-License-Identifier: GPL-3.0-or-later
//! The **Test** button of a server and what it says
//! (docs/specs/catalog/copy-cataloging.md, items 5 and 5a to 5e).

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::server_test::{
    MAX_WORD_CHARS, ServerTest, ServerTester, TestEnd, TestFailure, TestStep,
};
use elzevir_app::source_search::{NoAnswer, limit_of};
use elzevir_app::source_servers::{ServerAccess, ServerEntry, ServerRecords, SourceServer};
use elzevir_web_templates::{I18n, ServerTestResult, ServerTestStep};

use super::form::{Problem, Typed};
use super::{Port, Said, health, list, page};
use crate::AppState;
use crate::session::ActiveSession;

/// The word looked for when the operator writes none, in the language of the interface.
const fn default_word(records: ServerRecords) -> &'static str {
    match records {
        ServerRecords::Bibliographic => "sources-test-word-title",
        ServerRecords::Authority => "sources-test-word-person",
    }
}

/// Tests the server as `typed`, or as `stored` when the list asked, and shows the result on
/// its page. Nothing is saved. A test that what is kept passes ends what kept searches from
/// asking the server (item 21b); `listed` says whether there was any.
pub(super) async fn run(
    state: &AppState,
    session: &ActiveSession,
    tester: Arc<dyn ServerTester>,
    listed: Option<(&SourceServer, &Port, bool)>,
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let stored = listed.map(|(server, ..)| server);
    let mut typed = typed;
    if let Some(server) = stored
        && typed.testar == "guardado"
    {
        typed = Typed::of(server);
    }
    let refused = |typed: &mut Typed, problem: &Problem| {
        let why = typed.refuse(t, problem);
        let said = Said {
            refused: Some(t.get_with("sources-not-tested", "why", &why)),
            ..Said::default()
        };
        page(state, session, stored, typed, said)
    };
    let entry = match typed.entry(stored) {
        Ok(entry) => entry,
        Err(problem) => return refused(&mut typed, &problem),
    };
    let word = match typed.palavra.trim() {
        "" => t.get(default_word(entry.records)),
        word if word.chars().count() > MAX_WORD_CHARS => {
            return refused(&mut typed, &Problem::Word);
        }
        word => word.to_owned(),
    };
    let (server, looked_for, password) = (entry.clone(), word.clone(), typed.password());
    let found =
        tokio::task::spawn_blocking(move || tester.test(&server, &looked_for, password.as_ref()))
            .await;
    let Ok(found) = found else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let unsaved = typed.password().is_some() || stored.is_none_or(|server| server.entry != entry);
    let mut shown = result(t, &entry, &word, &found, unsaved);
    if let Some((server, port, true)) = listed
        && !unsaved
        && !shown.failed
    {
        let (port, id) = (Arc::clone(port), server.id);
        // Were it to fail, the server stays as it was and the page says so.
        tokio::task::spawn_blocking(move || port.passed(id))
            .await
            .unwrap_or_default();
        shown.text = format!("{} {}", shown.text, t.get("sources-try-passed"));
    }
    let said = Said {
        tested: Some(shown),
        health: match stored {
            Some(server) => health::of(state, server.id).await,
            None => None,
        },
        ..Said::default()
    };
    page(state, session, stored, &typed, said)
}

pub(super) fn millis(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

/// The result in words, with the time of each step.
fn result(
    t: &I18n,
    entry: &ServerEntry,
    word: &str,
    found: &ServerTest,
    unsaved: bool,
) -> ServerTestResult {
    let step_name = |step: TestStep| t.get(&format!("sources-test-step-{}", step.as_str()));
    let failed = match &found.end {
        TestEnd::Failed { step, .. } => Some(*step),
        TestEnd::Read { .. } | TestEnd::NothingFound => None,
    };
    let text = match &found.end {
        TestEnd::Read { total, record } => t.get_numbers_and_texts(
            "sources-test-read",
            &[("count", *total)],
            &[("word", word), ("record", record)],
        ),
        TestEnd::NothingFound => t.get_with("sources-test-nothing", "word", word),
        TestEnd::Failed { step, why } => format!(
            "{} {}",
            t.get_with("sources-test-failed", "step", &step_name(*step)),
            reason(t, entry, *step, why)
        ),
    };
    ServerTestResult {
        failed: failed.is_some(),
        text,
        unsaved,
        steps: found
            .steps
            .iter()
            .map(|(step, took)| ServerTestStep {
                name: step_name(*step),
                time: t.get_numbers("sources-test-millis", &[("count", millis(*took))]),
                failed: failed == Some(*step),
            })
            .collect(),
    }
}

/// Why `step` failed, and what to do.
pub(super) fn reason(t: &I18n, entry: &ServerEntry, step: TestStep, why: &TestFailure) -> String {
    let address = match &entry.access {
        ServerAccess::Sru(sru) => sru.url.clone(),
        ServerAccess::Z3950(z3950) => z3950.host.clone(),
    };
    match why {
        TestFailure::NoAddress => t.get_with("sources-test-no-address", "address", &address),
        TestFailure::TimedOut => {
            let key = match step {
                TestStep::Name => "sources-test-timed-out-name",
                // A silent connection is what a blocked port looks like.
                TestStep::Connection => "sources-test-timed-out-connection",
                _ => "sources-test-timed-out",
            };
            let own = Duration::from_secs(entry.timeout_seconds.into());
            let limit = NoAnswer::seconds(limit_of(step, address.starts_with("https://"), own));
            t.get_numbers(key, &[("limit", limit)])
        }
        TestFailure::NotListening => t.get_with(
            "sources-test-not-listening",
            "address",
            &list::address(&entry.access),
        ),
        TestFailure::NotPublic => t.get_with("sources-test-not-public", "address", &address),
        TestFailure::Broken => t.get("sources-test-broken"),
        TestFailure::Insecure => t.get_with("sources-test-insecure", "address", &address),
        TestFailure::Refused(said) => t.get_with("sources-test-refused", "said", said),
        TestFailure::NotSent => t.get("sources-test-not-sent"),
        TestFailure::Unreadable => t.get("sources-test-unreadable"),
    }
}
