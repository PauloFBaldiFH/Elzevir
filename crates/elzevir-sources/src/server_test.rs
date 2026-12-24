// SPDX-License-Identifier: GPL-3.0-or-later
//! The test of one server (docs/specs/catalog/copy-cataloging.md, items 5 and 5a to 5e):
//! the same conversation as a search, one step at a time.

use std::io;
use std::time::{Duration, Instant};

use elzevir_app::authority_sources::AuthorityDraft;
use elzevir_app::drafts::{DraftField, ReceivedRecord};
use elzevir_app::server_test::{ServerTest, TestEnd, TestFailure, TestStep};
use elzevir_app::source_servers::{ServerEntry, ServerPassword, ServerRecords};

use crate::z3950_client::{self, Stop};
use crate::{Dialer, DraftServer, SruServer, Transport, TransportError, Unanswered, Z3950Server};

/// How long each step took, while the test runs.
struct Clock {
    deadline: Instant,
    steps: Vec<(TestStep, Duration)>,
}

/// The step that failed, and why.
type Failed = (TestStep, TestFailure);

impl Clock {
    fn new(limit: Duration) -> Self {
        let now = Instant::now();
        Self {
            deadline: now.checked_add(limit).unwrap_or(now),
            steps: Vec::new(),
        }
    }

    /// Runs `step`, timed whether or not it works.
    fn run<R>(
        &mut self,
        step: TestStep,
        work: impl FnOnce(Instant) -> Result<R, TestFailure>,
    ) -> Result<R, Failed> {
        let started = Instant::now();
        let result = work(self.deadline);
        self.steps.push((step, started.elapsed()));
        result.map_err(|why| (step, why))
    }

    /// The time left, or the failure of `step` once there is none.
    fn left(&self, step: TestStep) -> Result<Duration, Failed> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err((step, TestFailure::TimedOut))
        } else {
            Ok(left)
        }
    }
}

/// Tests `server`, asked with `password`: looks for `word` and reads the first record,
/// within its time limit.
#[must_use]
pub fn test_server(
    transport: &impl Transport,
    dialer: &impl Dialer,
    server: &ServerEntry,
    word: &str,
    password: Option<ServerPassword>,
) -> ServerTest {
    let mut clock = Clock::new(Duration::from_secs(server.timeout_seconds.into()));
    let field = match server.records {
        ServerRecords::Bibliographic => DraftField::Title,
        ServerRecords::Authority => DraftField::PersonalName,
    };
    let fields = [(field, word)];
    let read = |record| label(record, server.records);
    let end = match DraftServer::new(server, password) {
        DraftServer::Sru(server) => sru(&mut clock, transport, dialer, &server, &fields, &read),
        DraftServer::Z3950(server) => z3950(&mut clock, dialer, &server, &fields, &read),
    };
    ServerTest {
        end: end.unwrap_or_else(|(step, why)| TestEnd::Failed { step, why }),
        steps: clock.steps,
    }
}

/// The title or the heading of a received record, when a search could use it.
fn label(record: ReceivedRecord, records: ServerRecords) -> Option<String> {
    match records {
        ServerRecords::Bibliographic => record.draft("").map(|draft| draft.summary.title),
        ServerRecords::Authority => {
            AuthorityDraft::of(&record.record, "").map(|draft| draft.heading.heading)
        }
    }
}

/// How the test ends once the search answered `total` and one record was asked for.
fn read_one(
    total: u64,
    records: Vec<ReceivedRecord>,
    skipped: u32,
    read: &impl Fn(ReceivedRecord) -> Option<String>,
) -> Result<TestEnd, TestFailure> {
    match records.into_iter().next() {
        Some(record) => read(record)
            .map(|record| TestEnd::Read { total, record })
            .ok_or(TestFailure::Unreadable),
        None if skipped > 0 => Err(TestFailure::Unreadable),
        None => Err(TestFailure::NotSent),
    }
}

fn z3950(
    clock: &mut Clock,
    dialer: &impl Dialer,
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    read: &impl Fn(ReceivedRecord) -> Option<String>,
) -> Result<TestEnd, Failed> {
    let mut stream = connect(clock, dialer, &server.host, server.port)?;
    let end = z3950_steps(clock, &mut stream, server, fields, read);
    if !matches!(end, Err((_, TestFailure::TimedOut | TestFailure::Broken))) {
        // The Close expects no answer; a server already gone changes nothing.
        z3950_client::close(&mut stream);
    }
    end
}

fn z3950_steps(
    clock: &mut Clock,
    stream: &mut (impl io::Read + io::Write),
    server: &Z3950Server,
    fields: &[(DraftField, &str)],
    read: &impl Fn(ReceivedRecord) -> Option<String>,
) -> Result<TestEnd, Failed> {
    clock.run(TestStep::Greeting, |_| {
        z3950_client::init(stream, server).map_err(stopped)
    })?;
    let total = clock.run(TestStep::Search, |_| {
        z3950_client::search(stream, server, fields).map_err(stopped)
    })?;
    if total == 0 {
        return Ok(TestEnd::NothingFound);
    }
    clock.run(TestStep::Record, |_| {
        let (records, skipped) = z3950_client::present(stream, server, 1, 1).map_err(stopped)?;
        read_one(total, records, skipped, read)
    })
}

fn sru(
    clock: &mut Clock,
    transport: &impl Transport,
    dialer: &impl Dialer,
    server: &SruServer,
    fields: &[(DraftField, &str)],
    read: &impl Fn(ReceivedRecord) -> Option<String>,
) -> Result<TestEnd, Failed> {
    if transport.direct()
        && let Some((host, port)) = host_and_port(&server.url)
    {
        // Only to know which step fails and what it costs; the request has a connection of
        // its own.
        drop(connect(clock, dialer, host, port)?);
    }
    let left = clock.left(TestStep::Search)?;
    let url = crate::sru_url_of(server, fields, 1, 1);
    let started = Instant::now();
    let answer = crate::retrieve(transport, server, &url, left);
    let took = started.elapsed();
    let (step, result) = match answer {
        Ok((0, ..)) => (TestStep::Search, Ok(TestEnd::NothingFound)),
        Ok((total, records, skipped)) => match read_one(total, records, skipped, read) {
            Ok(end) => (TestStep::Search, Ok(end)),
            Err(why) => (TestStep::Search, Err((TestStep::Record, why))),
        },
        Err(unanswered) => {
            let (step, why) = silent(unanswered);
            (step, Err((step, why)))
        }
    };
    clock.steps.push((step, took));
    result
}

/// Name and connection, the steps both protocols start with.
fn connect<D: Dialer>(
    clock: &mut Clock,
    dialer: &D,
    host: &str,
    port: u16,
) -> Result<D::Stream, Failed> {
    let addresses = clock.run(TestStep::Name, |deadline| {
        match dialer.resolve(host, port, deadline) {
            Ok(addresses) if !addresses.is_empty() => Ok(addresses),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(TestFailure::TimedOut),
            Ok(_) | Err(_) => Err(TestFailure::NoAddress),
        }
    })?;
    clock.run(TestStep::Connection, |deadline| {
        dialer
            .connect(&addresses, deadline)
            .map_err(|error| broken(error.kind()))
    })
}

/// The host and the port of an SRU address, without the brackets of an IPv6 one.
fn host_and_port(url: &str) -> Option<(&str, u16)> {
    let (rest, default) = match url.strip_prefix("https://") {
        Some(rest) => (rest, 443),
        None => (url.strip_prefix("http://")?, 80),
    };
    let authority = rest.split('/').next()?;
    let place = authority.rsplit('@').next()?;
    let (host, port) = match place.strip_prefix('[') {
        Some(inner) => {
            let (host, after) = inner.split_once(']')?;
            (host, after.strip_prefix(':'))
        }
        None => match place.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (place, None),
        },
    };
    let port = match port {
        Some(port) => port.parse().ok()?,
        None => default,
    };
    (!host.is_empty()).then_some((host, port))
}

const fn broken(kind: io::ErrorKind) -> TestFailure {
    match kind {
        // A socket whose time ran out says "would block" on Unix.
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => TestFailure::TimedOut,
        io::ErrorKind::ConnectionRefused => TestFailure::NotListening,
        _ => TestFailure::Broken,
    }
}

fn stopped(stop: Stop) -> TestFailure {
    match stop {
        Stop::Silent(kind) => broken(kind),
        Stop::Refused(message) => TestFailure::Refused(message),
    }
}

/// The step an unanswered request stopped at, and why. The steps before the search fail
/// here only through a proxy, or when the server changed between the two connections.
fn silent(unanswered: Unanswered) -> Failed {
    match unanswered {
        Unanswered::Refused(message) => (TestStep::Search, TestFailure::Refused(message)),
        Unanswered::Silent(error) => match error {
            TransportError::UnknownName => (TestStep::Name, TestFailure::NoAddress),
            TransportError::NotListening => (TestStep::Connection, TestFailure::NotListening),
            TransportError::Insecure => (TestStep::Security, TestFailure::Insecure),
            TransportError::TimedOut => (TestStep::Search, TestFailure::TimedOut),
            TransportError::NoResponse | TransportError::TooLarge => {
                (TestStep::Search, TestFailure::Broken)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_sru_address_says_its_host_and_port() {
        for (url, expected) in [
            (
                "https://sru.example.org/cat",
                Some(("sru.example.org", 443)),
            ),
            ("http://sru.example.org", Some(("sru.example.org", 80))),
            (
                "http://sru.example.org:8080/a:b",
                Some(("sru.example.org", 8080)),
            ),
            ("http://[2001:db8::1]:7090/x", Some(("2001:db8::1", 7090))),
            ("https://[2001:db8::1]", Some(("2001:db8::1", 443))),
            ("http://sru.example.org:port/", None),
            ("http://:80/", None),
        ] {
            assert_eq!(host_and_port(url), expected, "{url}");
        }
    }
}
