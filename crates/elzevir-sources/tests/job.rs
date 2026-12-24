// SPDX-License-Identifier: GPL-3.0-or-later
//! One search as one job (docs/specs/catalog/copy-cataloging.md, items 13 to 15a), over
//! twenty simulated servers and without the network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests may panic freely (CLAUDE.md, \"Erros\")"
)]

use std::io::{self, Cursor};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::drafts::{DraftQuery, DraftSource, SourceOutcome, TypedQuery};
use elzevir_app::source_search::{AT_ONCE, NoAnswer, SearchEvent, Stop};
use elzevir_app::source_servers::{QuerySettings, ServerId};
use elzevir_sources::{
    Credentials, DEFAULT_TIMEOUT, Dialer, DraftServer, DraftSources, HttpAnswer, RecordCharset,
    RecordSyntax, Transport, TransportError, Z3950Server,
};

const SERVERS: u8 = 20;
/// Long enough for any machine: a wait that ends by it failed.
const FAILED: Duration = Duration::from_secs(30);

struct NoTransport;

impl Transport for NoTransport {
    fn get(
        &self,
        _: &str,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        Err(TransportError::NoResponse)
    }
}

/// What the servers see: which connections are being opened, the most at one time, and the
/// servers the search already told about.
#[derive(Default)]
struct Seen {
    open: Vec<u8>,
    most: usize,
    answered: Vec<ServerId>,
    started: usize,
}

#[derive(Default)]
struct Network {
    seen: Mutex<Seen>,
    changed: Condvar,
}

impl Network {
    fn change(&self, change: impl FnOnce(&mut Seen)) {
        change(&mut self.seen.lock().unwrap());
        self.changed.notify_all();
    }

    /// Waits until `ready`; an error when it never comes.
    fn wait(&self, ready: impl Fn(&Seen) -> bool) -> io::Result<()> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let (_seen, waited) = self
            .changed
            .wait_timeout_while(seen, FAILED, |seen| !ready(seen))
            .unwrap();
        if waited.timed_out() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

/// Refuses every connection, each once `held` lets it go.
struct Refusing<'a, F> {
    network: &'a Network,
    held: F,
}

impl<F: Fn(&Network, u8) -> io::Result<()> + Send + Sync> Dialer for Refusing<'_, F> {
    type Stream = Cursor<Vec<u8>>;

    fn resolve(&self, host: &str, port: u16, _: Instant) -> io::Result<Vec<SocketAddr>> {
        let number = host.trim_start_matches('z').split('.').next().unwrap();
        let place = number.parse().unwrap();
        Ok(vec![SocketAddr::from(([192, 0, 2, place], port))])
    }

    fn connect(&self, to: &[SocketAddr], _: Instant, _: Instant) -> io::Result<Self::Stream> {
        let IpAddr::V4(address) = to[0].ip() else {
            panic!("{to:?}");
        };
        let [.., server] = address.octets();
        self.network.change(|seen| {
            seen.open.push(server);
            seen.most = seen.most.max(seen.open.len());
            seen.started += 1;
        });
        let held = (self.held)(self.network, server);
        self.network
            .change(|seen| seen.open.retain(|other| *other != server));
        held?;
        Err(io::ErrorKind::ConnectionRefused.into())
    }
}

fn servers() -> Vec<(ServerId, DraftServer)> {
    (0..SERVERS)
        .map(|number| {
            let server = DraftServer::Z3950(Z3950Server {
                name: format!("Server {number}"),
                host: format!("z{number}.library{number}.example"),
                port: 210,
                databases: vec!["books".to_owned()],
                syntax: RecordSyntax::Usmarc,
                charset: RecordCharset::Auto,
                query: QuerySettings::default(),
                own_network: false,
                credentials: Credentials::default(),
                timeout: DEFAULT_TIMEOUT,
            });
            (ServerId(number.into()), server)
        })
        .collect()
}

fn query() -> DraftQuery {
    DraftQuery::new(&TypedQuery {
        title: "rio",
        ..TypedQuery::default()
    })
    .unwrap()
}

#[test]
fn a_slow_server_delays_no_other_and_six_are_asked_at_a_time() {
    let network = Network::default();
    let sources = DraftSources::new(
        servers(),
        NoTransport,
        Refusing {
            network: &network,
            held: |network: &Network, server| {
                // The first six meet, and the first one of all outlasts every other.
                network.wait(|seen| seen.started >= AT_ONCE)?;
                if server == 0 {
                    network.wait(|seen| seen.answered.len() == usize::from(SERVERS) - 1)?;
                }
                Ok(())
            },
        },
    );
    let events = Mutex::new(Vec::new());
    sources.search_each(&query(), 1, &Stop::default(), &|event| {
        let answered = match &event {
            SearchEvent::Answered { server, .. } => Some(*server),
            _ => None,
        };
        events.lock().unwrap().push(event);
        // Only what is already written lets the slow one go.
        if let Some(server) = answered {
            network.change(|seen| seen.answered.push(server));
        }
    });

    let events = events.into_inner().unwrap();
    let SearchEvent::Asking(asked) = &events[0] else {
        panic!("{:?}", events[0]);
    };
    assert_eq!(asked.len(), usize::from(SERVERS));
    assert_eq!(asked[3].name, "Server 3");
    let started = events
        .iter()
        .filter(|event| matches!(event, SearchEvent::Started(_)));
    assert_eq!(started.count(), usize::from(SERVERS));
    let last = SearchEvent::Answered {
        server: ServerId(0),
        outcome: SourceOutcome::NoResponse(NoAnswer::NotListening),
    };
    assert_eq!(events.last(), Some(&last), "the slow one comes last");
    let seen = network.seen.into_inner().unwrap();
    assert_eq!(seen.answered.len(), usize::from(SERVERS));
    assert_eq!(seen.most, AT_ONCE);
}

#[test]
fn a_stopped_search_starts_nothing_more_and_says_nothing_more() {
    let (network, stop) = (Network::default(), Stop::default());
    let sources = DraftSources::new(
        servers(),
        NoTransport,
        Refusing {
            network: &network,
            // Silent until the search stops.
            held: |network: &Network, _| {
                network.wait(|seen| seen.started >= AT_ONCE)?;
                stop.stop();
                Ok(())
            },
        },
    );
    let events = Mutex::new(Vec::new());
    sources.search_each(&query(), 1, &stop, &|event| {
        events.lock().unwrap().push(event);
    });

    assert_eq!(network.seen.lock().unwrap().started, AT_ONCE);
    let events = events.into_inner().unwrap();
    assert_eq!(events.len(), 1 + AT_ONCE);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, SearchEvent::Answered { .. })),
        "{events:?}"
    );
    // One stopped before it starts asks nobody.
    let after = Mutex::new(0);
    sources.search_each(&query(), 1, &stop, &|_| *after.lock().unwrap() += 1);
    assert_eq!(after.into_inner().unwrap(), 1);
}
