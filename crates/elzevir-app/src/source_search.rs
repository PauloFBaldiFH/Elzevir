// SPDX-License-Identifier: GPL-3.0-or-later
//! One search of the library's servers as one job (docs/specs/catalog/copy-cataloging.md,
//! items 13 to 15b): what happens while it runs, why a server did not answer, and how it
//! is stopped.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::drafts::{Draft, SourceOutcome, SourceResult};
use crate::server_test::TestStep;
use crate::source_health::{Misconfigured, PauseReason};
use crate::source_servers::ServerId;

/// Most servers a search asks at the same time (item 13).
pub const AT_ONCE: usize = 6;
/// Most servers of the same provider a search asks at the same time (item 13a).
pub const AT_ONCE_OF_A_PROVIDER: usize = 2;
/// Most connections all the searches together open to a host (item 13b).
pub const TOGETHER_TO_A_HOST: usize = 2;
/// Most connections all the searches together open to a provider (item 13b).
pub const TOGETHER_TO_A_PROVIDER: usize = 4;
/// Longest wait for the address of a server's name (item 14).
pub const NAME_LIMIT: Duration = Duration::from_secs(2);
/// Longest wait for a connection to open (item 14).
pub const CONNECTION_LIMIT: Duration = Duration::from_secs(3);
/// What an `https` connection may take besides [`CONNECTION_LIMIT`] (item 14).
pub const SECURITY_LIMIT: Duration = Duration::from_secs(3);

/// The longest `step` may take on a server with a time limit of `own`, over an `https`
/// address when `secure` (item 14). The answer has what is left of the server's own limit.
#[must_use]
pub fn limit_of(step: TestStep, secure: bool, own: Duration) -> Duration {
    match step {
        TestStep::Name => NAME_LIMIT.min(own),
        // Opening the connection and checking the certificate share their time.
        TestStep::Connection | TestStep::Security if secure => {
            CONNECTION_LIMIT.saturating_add(SECURITY_LIMIT).min(own)
        }
        TestStep::Connection | TestStep::Security => CONNECTION_LIMIT.min(own),
        TestStep::Greeting | TestStep::Search | TestStep::Record => own,
    }
}

/// One of the servers a search asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedServer {
    /// Which server of the list.
    pub id: ServerId,
    /// Its name.
    pub name: String,
}

/// Why a server did not answer, which also says at what step (item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAnswer {
    /// No address has the server's name.
    NoAddress,
    /// Nothing answers on the server's port.
    NotListening,
    /// The certificate or the encryption is not valid.
    Insecure,
    /// The connection broke, or closed before the answer.
    Broken,
    /// Time ran out.
    TimedOut {
        /// While waiting for this.
        step: TestStep,
        /// The time it had.
        limit: Duration,
    },
    /// It was not asked: it is paused (item 17).
    Paused {
        /// Why.
        why: PauseReason,
        /// Until a search asks it again.
        left: Duration,
    },
    /// It was not asked: its settings are wrong (item 19).
    Misconfigured(Misconfigured),
    /// It was not asked: its address is not public, and it has no exception (item 22).
    NotPublic,
}

impl NoAnswer {
    /// Whether the server was left alone, so it could not have answered.
    #[must_use]
    pub const fn is_not_asked(self) -> bool {
        matches!(
            self,
            Self::Paused { .. } | Self::Misconfigured(_) | Self::NotPublic
        )
    }

    /// Whether the server could not even be reached (item 20).
    #[must_use]
    pub const fn is_unreached(self) -> bool {
        matches!(
            self,
            Self::NoAddress
                | Self::NotListening
                | Self::TimedOut {
                    step: TestStep::Name | TestStep::Connection,
                    ..
                }
        )
    }

    /// Whole minutes a pause of `left` is told as, at least one.
    #[must_use]
    pub const fn minutes(left: Duration) -> u64 {
        left.as_secs().div_ceil(60)
    }

    /// Whole seconds a wait of `limit` is told as, at least one.
    #[must_use]
    pub fn seconds(limit: Duration) -> u64 {
        limit.as_secs().max(1)
    }
}

impl fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAddress => f.write_str("no address for the name"),
            Self::NotListening => f.write_str("nothing answers on the port"),
            Self::Insecure => f.write_str("the certificate is not valid"),
            Self::Broken => f.write_str("the connection closed before the answer"),
            Self::TimedOut { step, limit } => {
                write!(
                    f,
                    "no {} in {} s",
                    match step {
                        TestStep::Name => "address for the name",
                        TestStep::Connection | TestStep::Security => "connection",
                        TestStep::Greeting | TestStep::Search | TestStep::Record => "answer",
                    },
                    Self::seconds(*limit)
                )
            }
            Self::NotPublic => f.write_str(
                "not asked: its address is inside a private network, \
                     and nobody said that it is on the library's own",
            ),
            Self::Paused { why, left } => write!(
                f,
                "not asked for {} more minutes, because it {}",
                Self::minutes(*left),
                match why {
                    PauseReason::Failures => "did not answer several times",
                    PauseReason::Blocked => "blocks this program",
                    PauseReason::AskedForLess => "asked for fewer requests",
                }
            ),
            Self::Misconfigured(what) => write!(
                f,
                "not asked until its settings change: {}",
                match what {
                    Misconfigured::NoAddress => "no address has its name",
                    Misconfigured::NotListening => "nothing answers on its port",
                    Misconfigured::Insecure => "its certificate is not valid",
                }
            ),
        }
    }
}

/// What happens in a search, in the order it happens (item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEvent<D = Draft> {
    /// The search starts, and these are its servers to the end, in the order of the list.
    Asking(Vec<AskedServer>),
    /// The turn of this server came.
    Started(ServerId),
    /// This server answered, or will not.
    Answered {
        /// Which server.
        server: ServerId,
        /// What it answered.
        outcome: SourceOutcome<D>,
    },
}

/// Who hears a search. Several servers may answer at the same time.
pub type Listener<'a, D = Draft> = dyn Fn(SearchEvent<D>) + Sync + 'a;

/// The answers of a whole search, in the order of its servers.
pub fn gathered<D: Send>(search: impl FnOnce(&Listener<'_, D>)) -> Vec<SourceResult<D>> {
    let heard = Mutex::new((Vec::new(), Vec::new()));
    search(&|event| {
        // What was heard before a panic is still whole: each event is one step.
        let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            SearchEvent::Asking(servers) => heard.0 = servers,
            SearchEvent::Started(_) => {}
            SearchEvent::Answered { server, outcome } => heard.1.push((server, outcome)),
        }
    });
    let (servers, mut answers) = heard.into_inner().unwrap_or_else(PoisonError::into_inner);
    servers
        .into_iter()
        .filter_map(|server| {
            let place = answers.iter().position(|(id, _)| *id == server.id)?;
            Some(SourceResult {
                source: server.name,
                outcome: answers.swap_remove(place).1,
            })
        })
        .collect()
}

/// Asks `servers` one after the other with `ask`, until the last one or `stop`.
pub(crate) fn one_by_one<D>(
    servers: Vec<AskedServer>,
    stop: &Stop,
    hear: &Listener<'_, D>,
    ask: impl Fn(ServerId) -> Option<SourceResult<D>>,
) {
    let ids: Vec<_> = servers.iter().map(|server| server.id).collect();
    hear(SearchEvent::Asking(servers));
    for server in ids {
        if stop.is_stopped() {
            return;
        }
        hear(SearchEvent::Started(server));
        if let Some(result) = ask(server) {
            let outcome = result.outcome;
            hear(SearchEvent::Answered { server, outcome });
        }
    }
}

/// The way to stop a search under way (item 15a). Its clones stop the same search.
#[derive(Clone, Default)]
pub struct Stop {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    stopped: AtomicBool,
    last: AtomicU64,
    open: Mutex<Vec<(u64, Close)>>,
}

/// Closes something the search holds open.
type Close = Box<dyn FnOnce() + Send>;

impl Stop {
    /// Stops the search: what has not started never does, and what is open closes.
    pub fn stop(&self) {
        let open = {
            let mut open = self.open();
            self.inner.stopped.store(true, Ordering::SeqCst);
            std::mem::take(&mut *open)
        };
        for (_, close) in open {
            close();
        }
    }

    /// Whether the search was stopped.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.inner.stopped.load(Ordering::SeqCst)
    }

    /// Runs `close` when the search stops, at once if it already did, unless what this
    /// returns is dropped before.
    pub fn on_stop(&self, close: impl FnOnce() + Send + 'static) -> Open {
        let mut open = self.open();
        // Read under the lock, so that a stop at this moment finds it open or stopped.
        if self.is_stopped() {
            drop(open);
            close();
        } else {
            let id = self.inner.last.fetch_add(1, Ordering::Relaxed);
            open.push((id, Box::new(close)));
            return Open {
                stop: self.clone(),
                id: Some(id),
            };
        }
        Open {
            stop: self.clone(),
            id: None,
        }
    }

    fn open(&self) -> std::sync::MutexGuard<'_, Vec<(u64, Close)>> {
        // Nothing runs under the lock that could leave the list half changed.
        self.inner
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stop")
            .field("stopped", &self.is_stopped())
            .finish_non_exhaustive()
    }
}

/// Something a search holds open. Once dropped, a stop leaves it alone.
#[derive(Debug)]
#[must_use = "dropping it forgets what to close"]
pub struct Open {
    stop: Stop,
    id: Option<u64>,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            let mut open = self.stop.open();
            let place = open.iter().position(|(other, _)| *other == id);
            let closed = place.map(|place| open.swap_remove(place));
            // What it holds may end here, outside the lock.
            drop(open);
            drop(closed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_closes_what_is_open_and_nothing_else() {
        let closed = Arc::new(Mutex::new(Vec::new()));
        let close = |name: &'static str| {
            let closed = Arc::clone(&closed);
            move || closed.lock().unwrap().push(name)
        };
        let stop = Stop::default();
        let first = stop.on_stop(close("first"));
        let ended = stop.on_stop(close("ended"));
        drop(ended);
        assert!(!stop.is_stopped());

        stop.clone().stop();
        assert!(stop.is_stopped());
        assert_eq!(*closed.lock().unwrap(), ["first"]);
        // One that opens at the last moment closes too, and a second stop closes nothing.
        let late = stop.on_stop(close("late"));
        stop.stop();
        assert_eq!(*closed.lock().unwrap(), ["first", "late"]);
        drop((first, late));
    }

    #[test]
    fn the_answers_of_a_whole_search_come_in_the_order_of_its_servers() {
        let server = |id, name: &str| AskedServer {
            id: ServerId(id),
            name: name.to_owned(),
        };
        let answers = gathered::<Draft>(|hear| {
            hear(SearchEvent::Asking(vec![
                server(7, "Slow"),
                server(3, "Stopped"),
                server(5, "Quick"),
            ]));
            for id in [5, 7] {
                hear(SearchEvent::Started(ServerId(id)));
                hear(SearchEvent::Answered {
                    server: ServerId(id),
                    outcome: SourceOutcome::Refused(id.to_string()),
                });
            }
        });
        let names: Vec<_> = answers.iter().map(|a| a.source.as_str()).collect();
        assert_eq!(names, ["Slow", "Quick"]);
        let said: Vec<_> = answers.into_iter().map(|a| a.outcome).collect();
        assert_eq!(
            said,
            [
                SourceOutcome::Refused("7".to_owned()),
                SourceOutcome::Refused("5".to_owned())
            ]
        );
    }

    #[test]
    fn a_wait_is_told_with_its_step_and_its_time() {
        let timed_out = |step, limit| NoAnswer::TimedOut { step, limit }.to_string();
        assert_eq!(
            timed_out(TestStep::Name, NAME_LIMIT),
            "no address for the name in 2 s"
        );
        assert_eq!(
            timed_out(TestStep::Connection, CONNECTION_LIMIT),
            "no connection in 3 s"
        );
        assert_eq!(
            timed_out(TestStep::Search, Duration::from_millis(300)),
            "no answer in 1 s"
        );
    }
}
