// SPDX-License-Identifier: GPL-3.0-or-later
//! One search told to the page as it happens, over a single server-sent stream
//! (docs/specs/catalog/copy-cataloging.md, items 15 to 15b). The page that closes the
//! stream, by **Stop** or by leaving, stops the search.

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use askama::Template;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use elzevir_app::drafts::SourceOutcome;
use elzevir_app::source_health::is_network_suspect;
use elzevir_app::source_search::{Listener, SearchEvent, Stop};
use elzevir_app::source_servers::ServerId;
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_web_templates::{
    DraftAnswer, DraftOutcome, I18n, JoinedLines, SearchedServers, SourceSlot,
};
use futures_util::stream;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::AppState;
use crate::staff::current_session;

/// How often a silent stream says it is alive, so that nothing between the two closes it,
/// and a page that left is noticed.
const ALIVE: Duration = Duration::from_secs(5);

/// Who asks: a search can outlive both the session and the permission.
pub(crate) struct Asker {
    pub(crate) state: AppState,
    pub(crate) headers: HeaderMap,
    pub(crate) operator: StaffIdentity,
}

impl Asker {
    /// Refuses once the session, the account or its permission to catalog is gone.
    pub(crate) fn check(&self) -> Result<(), StatusCode> {
        let account = self
            .state
            .inner
            .staff
            .by_login(&self.operator.login)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .ok_or(StatusCode::FORBIDDEN)?;
        let current =
            current_session(&self.state, &self.headers).ok_or(StatusCode::UNAUTHORIZED)?;
        let allowed = current.identity == self.operator
            && account.active
            && account.id == self.operator.id
            && account.login == self.operator.login
            && [Permission::StaffInterface, Permission::Cataloguing]
                .iter()
                .all(|p| self.operator.can(*p) && account.permissions.contains(p));
        allowed.then_some(()).ok_or(StatusCode::FORBIDDEN)
    }
}

/// What the page is told (item 15).
#[derive(Serialize)]
struct Said<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    server: Option<i64>,
    body: &'a str,
}

fn event(name: &str, server: Option<i64>, body: &str) -> Option<Event> {
    // One line of JSON, whatever a server sent.
    Event::default()
        .event(name)
        .json_data(Said { server, body })
        .ok()
}

/// Stops the search when the page closes the stream.
struct Until(Stop);

impl Drop for Until {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// How the servers of a search went.
#[derive(Default)]
struct Tally {
    /// The servers the operator asks.
    listed: AtomicUsize,
    /// Of them, those left alone (item 17b).
    left_alone: AtomicUsize,
    answered: AtomicUsize,
    /// Those that could not even be reached (item 20).
    unreached: AtomicUsize,
}

impl Tally {
    fn count<D>(&self, outcome: &SourceOutcome<D>) {
        let place = match outcome {
            SourceOutcome::NoResponse(why) if why.is_not_asked() => &self.left_alone,
            SourceOutcome::NoResponse(why) if why.is_unreached() => &self.unreached,
            SourceOutcome::NoResponse(_) => return,
            SourceOutcome::Found { .. } | SourceOutcome::Refused(_) => &self.answered,
        };
        place.fetch_add(1, Ordering::Relaxed);
    }

    /// How the search ended, and the next step when some did not answer (item 15).
    fn summary(self, t: &I18n) -> String {
        let left_alone = self.left_alone.into_inner();
        let asked = self.listed.into_inner().saturating_sub(left_alone);
        let answered = self.answered.into_inner();
        let mut parts = Vec::new();
        if asked > 0 || left_alone == 0 {
            let numbers = [("answered", count(answered)), ("asked", count(asked))];
            parts.push(t.get_numbers("draft-search-ended", &numbers));
        }
        if left_alone > 0 {
            parts.push(t.get_numbers("draft-search-left", &[("servers", count(left_alone))]));
        }
        if is_network_suspect(asked, self.unreached.into_inner()) {
            parts.push(t.get("draft-search-network"));
        } else if answered < asked {
            parts.push(t.get("draft-search-silent"));
        }
        parts.join(" ")
    }
}

/// Runs `search` and tells the page each of its events, the answers as `shown` puts them.
/// The stream ends with the search.
pub(crate) fn told<D: Send + 'static>(
    who: Asker,
    search: impl FnOnce(&Stop, &Listener<'_, D>) + Send + 'static,
    shown: impl Fn(&I18n, ServerId, SourceOutcome<D>) -> (DraftOutcome, Option<JoinedLines>)
    + Send
    + Sync
    + 'static,
) -> Response {
    let (say, said) = mpsc::unbounded_channel::<Event>();
    let stop = Stop::default();
    let until = Until(stop.clone());
    tokio::task::spawn_blocking(move || {
        let t = &who.state.inner.i18n;
        let tally = Tally::default();
        let tell = |event: Option<Event>| {
            // Nobody listens any more.
            if event.is_none_or(|event| say.send(event).is_err()) {
                stop.stop();
            }
        };
        search(&stop, &|event_of_search| match event_of_search {
            SearchEvent::Asking(servers) => {
                tally.listed.store(servers.len(), Ordering::Relaxed);
                let slots = servers
                    .into_iter()
                    .map(|server| SourceSlot {
                        server: server.id.0,
                        name: server.name,
                    })
                    .collect();
                tell(event("servers", None, &html(&SearchedServers { slots })));
            }
            SearchEvent::Started(server) => tell(event("started", Some(server.0), "")),
            SearchEvent::Answered { server, outcome } => {
                if who.check().is_err() {
                    stop.stop();
                    return;
                }
                tally.count(&outcome);
                let (outcome, joined) = shown(t, server, outcome);
                tell(event(
                    "answer",
                    Some(server.0),
                    &html(&DraftAnswer { t, outcome, joined }),
                ));
            }
        });
        if !stop.is_stopped() {
            let text = tally.summary(t);
            tell(event("ended", None, &text));
        }
    });
    let events = stream::unfold((said, until), |(mut said, until)| async {
        let event = said.recv().await?;
        Some((Ok::<_, Infallible>(event), (said, until)))
    });
    let mut response = Sse::new(events)
        .keep_alive(KeepAlive::new().interval(ALIVE))
        .into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    // A proxy that gathers the answer before passing it on would undo the stream.
    headers.insert("x-accel-buffering", header::HeaderValue::from_static("no"));
    response
}

/// The page's piece; an empty one when it cannot be drawn, which its own test would show.
fn html(piece: &impl Template) -> String {
    piece.render().unwrap_or_default()
}

fn count(servers: usize) -> u64 {
    u64::try_from(servers).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use elzevir_app::drafts::Draft;
    use elzevir_app::source_health::{Misconfigured, PauseReason};
    use elzevir_app::source_search::NoAnswer;

    use super::*;

    /// docs/specs/catalog/copy-cataloging.md, items 15, 17b and 20.
    #[test]
    fn the_summary_counts_only_who_was_asked() {
        let t = I18n::english().unwrap();
        let summary = |outcomes: Vec<SourceOutcome<Draft>>| {
            let tally = Tally::default();
            tally.listed.store(outcomes.len(), Ordering::Relaxed);
            for outcome in &outcomes {
                tally.count(outcome);
            }
            tally.summary(&t)
        };
        let answered = || SourceOutcome::Refused("no".to_owned());
        let silent = SourceOutcome::NoResponse;
        let paused = || {
            silent(NoAnswer::Paused {
                why: PauseReason::Failures,
                left: Duration::from_mins(5),
            })
        };
        let wrong = || silent(NoAnswer::Misconfigured(Misconfigured::NoAddress));
        assert_eq!(
            summary(vec![answered(), paused(), wrong()]),
            "Search finished: 1 of 1 server answered. 2 servers were left out: each line says why."
        );
        assert_eq!(
            summary(vec![paused()]),
            "1 server was left out: its line says why."
        );
        let broken = summary(vec![answered(), silent(NoAnswer::Broken)]);
        assert!(
            broken.contains("1 of 2 servers answered. Next step: use"),
            "{broken}"
        );
        let unreached = || silent(NoAnswer::NoAddress);
        let network = summary(vec![answered(), unreached(), unreached()]);
        assert!(network.contains("The library’s network"), "{network}");
    }
}
