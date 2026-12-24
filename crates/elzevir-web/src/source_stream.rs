// SPDX-License-Identifier: GPL-3.0-or-later
//! One search told to the page as it happens, over a single server-sent stream
//! (docs/specs/catalog/copy-cataloging.md, items 15 to 15b). The page that closes the
//! stream, by **Stop** or by leaving, stops the search.

use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use askama::Template;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use elzevir_app::drafts::SourceOutcome;
use elzevir_app::source_search::{Listener, SearchEvent, Stop};
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_web_templates::{DraftAnswer, DraftOutcome, I18n, SearchedServers, SourceSlot};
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

/// Runs `search` and tells the page each of its events, the answers as `shown` puts them.
/// The stream ends with the search.
pub(crate) fn told<D: Send + 'static>(
    who: Asker,
    search: impl FnOnce(&Stop, &Listener<'_, D>) + Send + 'static,
    shown: impl Fn(&I18n, SourceOutcome<D>) -> DraftOutcome + Send + Sync + 'static,
) -> Response {
    let (say, said) = mpsc::unbounded_channel::<Event>();
    let stop = Stop::default();
    let until = Until(stop.clone());
    tokio::task::spawn_blocking(move || {
        let t = &who.state.inner.i18n;
        let (asked, answered) = (AtomicU64::new(0), AtomicU64::new(0));
        let tell = |event: Option<Event>| {
            // Nobody listens any more.
            if event.is_none_or(|event| say.send(event).is_err()) {
                stop.stop();
            }
        };
        search(&stop, &|event_of_search| match event_of_search {
            SearchEvent::Asking(servers) => {
                asked.store(count(servers.len()), Ordering::Relaxed);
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
                if !matches!(outcome, SourceOutcome::NoResponse(_)) {
                    answered.fetch_add(1, Ordering::Relaxed);
                }
                let outcome = shown(t, outcome);
                tell(event(
                    "answer",
                    Some(server.0),
                    &html(&DraftAnswer { t, outcome }),
                ));
            }
        });
        if !stop.is_stopped() {
            let (asked, answered) = (asked.into_inner(), answered.into_inner());
            let numbers = [("answered", answered), ("asked", asked)];
            let mut text = t.get_numbers("draft-search-ended", &numbers);
            if answered < asked {
                text.push(' ');
                text.push_str(&t.get("draft-search-silent"));
            }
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
