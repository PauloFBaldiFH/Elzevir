// SPDX-License-Identifier: GPL-3.0-or-later
//! The test of one server, step by step (docs/specs/catalog/copy-cataloging.md, items 5
//! and 5a to 5e), against the recorded answers of the two clients. No test touches the
//! network.
#![expect(
    clippy::panic,
    clippy::unnecessary_wraps,
    clippy::unwrap_used,
    reason = "integration test: helpers fail the test on error and build transport answers"
)]

use std::collections::BTreeMap;
use std::io::{self, Cursor, Read, Write};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use elzevir_app::server_test::{ServerTest, TestEnd, TestFailure, TestStep};
use elzevir_app::source_servers::{
    QuerySettings, RecordCharset, RecordSyntax, ServerAccess, ServerEntry, ServerLogin,
    ServerRecords, ServerState, SruAccess, SruVersion, Z3950Access,
};
use elzevir_sources::{Dialer, HttpAnswer, Transport, TransportError, test_server};

const INIT_ACCEPTED: &[u8] = include_bytes!("data/z3950-init-accepted.ber");
const INIT_REFUSED: &[u8] = include_bytes!("data/z3950-init-refused.ber");
const SEARCH_FOUND: &[u8] = include_bytes!("data/z3950-search-found.ber");
const SEARCH_DIAGNOSTIC: &[u8] = include_bytes!("data/z3950-search-diagnostic.ber");
const PRESENT_RECORDS: &[u8] = include_bytes!("data/z3950-present-records.ber");
const PRESENT_AUTHORITIES: &[u8] = include_bytes!("data/z3950-present-authorities.ber");
const TWO_RECORDS: &[u8] = include_bytes!("data/sru-1.2-two-records.xml");
const DIAGNOSTIC: &[u8] = include_bytes!("data/sru-1.2-diagnostic.xml");
const EMPTY: &[u8] = include_bytes!("data/sru-2.0-empty.xml");
const AUTHORITIES: &[u8] = include_bytes!("data/sru-1.2-authorities.xml");

/// One server and how it behaves.
struct Simulated {
    resolves: Result<(), io::ErrorKind>,
    /// The address of its name.
    at: [u8; 4],
    connects: Result<(), io::ErrorKind>,
    /// The messages of a Z39.50 server; what comes after them is `then`.
    messages: Vec<&'static [u8]>,
    then: Option<io::ErrorKind>,
    /// The answer of an SRU server.
    answer: Result<HttpAnswer, TransportError>,
    direct: bool,
    asked: Mutex<Vec<String>>,
}

impl Default for Simulated {
    fn default() -> Self {
        Self {
            resolves: Ok(()),
            at: [192, 0, 2, 1],
            connects: Ok(()),
            messages: Vec::new(),
            then: None,
            answer: Err(TransportError::NoResponse),
            direct: true,
            asked: Mutex::default(),
        }
    }
}

struct Conversation {
    answers: Cursor<Vec<u8>>,
    then: Option<io::ErrorKind>,
}

impl Read for Conversation {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match (self.answers.read(buffer)?, self.then) {
            (0, Some(kind)) => Err(kind.into()),
            (read, _) => Ok(read),
        }
    }
}

impl Write for Conversation {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Dialer for Simulated {
    type Stream = Conversation;

    fn resolve(&self, _: &str, port: u16, _: Instant) -> io::Result<Vec<SocketAddr>> {
        self.resolves?;
        Ok(vec![SocketAddr::from((self.at, port))])
    }

    fn connect(&self, _: &[SocketAddr], _: Instant, _: Instant) -> io::Result<Conversation> {
        self.connects?;
        Ok(Conversation {
            answers: Cursor::new(self.messages.concat()),
            then: self.then,
        })
    }
}

impl Transport for Simulated {
    fn get(
        &self,
        url: &str,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        self.asked.lock().unwrap().push(url.to_owned());
        self.answer.clone()
    }

    fn direct(&self) -> bool {
        self.direct
    }
}

fn entry(records: ServerRecords, access: ServerAccess) -> ServerEntry {
    ServerEntry {
        name: "Vizinha".to_owned(),
        records,
        access,
        timeout_seconds: 10,
        country: None,
        state: ServerState::Listed,
        login: ServerLogin::default(),
        own_network: false,
    }
}

fn z3950(records: ServerRecords) -> ServerEntry {
    entry(
        records,
        ServerAccess::Z3950(Z3950Access {
            host: "z.example.org".to_owned(),
            port: 210,
            databases: vec!["livros".to_owned()],
            syntax: RecordSyntax::Usmarc,
            charset: RecordCharset::Auto,
            query: QuerySettings::default(),
        }),
    )
}

fn sru(records: ServerRecords) -> ServerEntry {
    entry(
        records,
        ServerAccess::Sru(SruAccess {
            url: "https://sru.example.org/cat".to_owned(),
            version: SruVersion::V1_2,
            record_schema: "marcxml".to_owned(),
            fields: BTreeMap::new(),
        }),
    )
}

fn page(status: u16, body: &[u8]) -> Result<HttpAnswer, TransportError> {
    Ok(HttpAnswer {
        status,
        body: body.to_vec(),
        retry_after: None,
        moved_to: None,
    })
}

fn run(simulated: &Simulated, server: &ServerEntry) -> ServerTest {
    test_server(simulated, simulated, server, "vida", None)
}

fn steps(test: &ServerTest) -> Vec<TestStep> {
    test.steps.iter().map(|(step, _)| *step).collect()
}

/// The step that failed, which is the last one that ran, and why.
fn failed(simulated: &Simulated, server: &ServerEntry) -> (TestStep, TestFailure) {
    let test = run(simulated, server);
    let TestEnd::Failed { step, why } = test.end.clone() else {
        panic!("the test worked: {test:?}");
    };
    (step, why)
}

#[test]
fn a_z3950_server_that_works_shows_the_record_it_sent() {
    use TestStep::{Connection, Greeting, Name, Record, Search};
    let simulated = Simulated {
        messages: vec![INIT_ACCEPTED, SEARCH_FOUND, PRESENT_RECORDS],
        ..Simulated::default()
    };
    let test = run(&simulated, &z3950(ServerRecords::Bibliographic));
    assert_eq!(steps(&test), [Name, Connection, Greeting, Search, Record]);
    let TestEnd::Read { total, record } = test.end else {
        panic!("not read: {test:?}");
    };
    assert!(total > 0);
    assert!(!record.is_empty());

    let simulated = Simulated {
        messages: vec![INIT_ACCEPTED, SEARCH_FOUND, PRESENT_AUTHORITIES],
        ..Simulated::default()
    };
    let test = run(&simulated, &z3950(ServerRecords::Authority));
    assert!(matches!(test.end, TestEnd::Read { .. }), "{test:?}");
}

#[test]
fn a_z3950_test_names_the_step_that_failed() {
    let server = z3950(ServerRecords::Bibliographic);
    let cases = [
        (
            Simulated {
                resolves: Err(io::ErrorKind::Other),
                ..Simulated::default()
            },
            (TestStep::Name, TestFailure::NoAddress),
        ),
        (
            Simulated {
                connects: Err(io::ErrorKind::ConnectionRefused),
                ..Simulated::default()
            },
            (TestStep::Connection, TestFailure::NotListening),
        ),
        (
            Simulated {
                connects: Err(io::ErrorKind::TimedOut),
                ..Simulated::default()
            },
            (TestStep::Connection, TestFailure::TimedOut),
        ),
        (
            Simulated::default(),
            (TestStep::Greeting, TestFailure::Broken),
        ),
        (
            Simulated {
                messages: vec![INIT_REFUSED],
                ..Simulated::default()
            },
            (
                TestStep::Greeting,
                TestFailure::Refused("init refused".to_owned()),
            ),
        ),
        (
            Simulated {
                messages: vec![INIT_ACCEPTED],
                then: Some(io::ErrorKind::WouldBlock),
                ..Simulated::default()
            },
            (TestStep::Search, TestFailure::TimedOut),
        ),
        (
            Simulated {
                messages: vec![INIT_ACCEPTED, SEARCH_FOUND],
                then: Some(io::ErrorKind::ConnectionReset),
                ..Simulated::default()
            },
            (TestStep::Record, TestFailure::Broken),
        ),
        (
            // An authority record is no title to bring.
            Simulated {
                messages: vec![INIT_ACCEPTED, SEARCH_FOUND, PRESENT_RECORDS],
                ..Simulated::default()
            },
            (TestStep::Record, TestFailure::Unreadable),
        ),
    ];
    let last = cases.len() - 1;
    for (place, (simulated, expected)) in cases.iter().enumerate() {
        let server = if place == last {
            &z3950(ServerRecords::Authority)
        } else {
            &server
        };
        assert_eq!(&failed(simulated, server), expected);
        assert_eq!(steps(&run(simulated, server)).last(), Some(&expected.0));
    }

    let simulated = Simulated {
        messages: vec![INIT_ACCEPTED, SEARCH_DIAGNOSTIC],
        ..Simulated::default()
    };
    let (step, why) = failed(&simulated, &server);
    assert_eq!(step, TestStep::Search);
    assert!(matches!(why, TestFailure::Refused(said) if !said.is_empty()));
}

#[test]
fn an_sru_test_asks_once_for_one_record() {
    use TestStep::{Connection, Name, Search};
    let simulated = Simulated {
        answer: page(200, TWO_RECORDS),
        ..Simulated::default()
    };
    let test = run(&simulated, &sru(ServerRecords::Bibliographic));
    assert_eq!(steps(&test), [Name, Connection, Search]);
    assert!(
        matches!(test.end, TestEnd::Read { total: 37, .. }),
        "{test:?}"
    );
    let asked = simulated.asked.into_inner().unwrap();
    assert_eq!(asked.len(), 1);
    let url = asked.first().unwrap();
    assert!(url.contains("maximumRecords=1&"), "{url}");
    assert!(url.contains("vida"), "{url}");

    let simulated = Simulated {
        answer: page(200, EMPTY),
        ..Simulated::default()
    };
    let test = run(&simulated, &sru(ServerRecords::Bibliographic));
    assert_eq!(test.end, TestEnd::NothingFound);

    let simulated = Simulated {
        answer: page(200, AUTHORITIES),
        ..Simulated::default()
    };
    let test = run(&simulated, &sru(ServerRecords::Authority));
    assert!(matches!(test.end, TestEnd::Read { .. }), "{test:?}");
}

#[test]
fn an_sru_test_names_the_step_that_failed() {
    let server = sru(ServerRecords::Bibliographic);
    let silent = |answer| Simulated {
        answer,
        ..Simulated::default()
    };
    for (answer, expected) in [
        (
            Err(TransportError::TimedOut {
                step: TestStep::Search,
            }),
            (TestStep::Search, TestFailure::TimedOut),
        ),
        (
            Err(TransportError::Insecure),
            (TestStep::Security, TestFailure::Insecure),
        ),
        (
            page(403, b""),
            (
                TestStep::Search,
                TestFailure::Refused("HTTP 403".to_owned()),
            ),
        ),
        (
            page(200, AUTHORITIES),
            (TestStep::Record, TestFailure::Unreadable),
        ),
    ] {
        assert_eq!(failed(&silent(answer), &server), expected);
    }
    let refusal = silent(page(200, DIAGNOSTIC));
    let (step, why) = failed(&refusal, &server);
    assert_eq!(step, TestStep::Search);
    // The administrator sees the refusal: a test does not work around it (item 16g).
    assert_eq!(refusal.asked.lock().unwrap().len(), 1);
    assert!(matches!(why, TestFailure::Refused(said) if !said.is_empty()));

    let unknown = Simulated {
        resolves: Err(io::ErrorKind::Other),
        ..Simulated::default()
    };
    assert_eq!(
        failed(&unknown, &server),
        (TestStep::Name, TestFailure::NoAddress)
    );
    assert!(unknown.asked.into_inner().unwrap().is_empty());
}

/// docs/specs/catalog/copy-cataloging.md, item 22b.
#[test]
fn a_test_says_that_the_address_is_inside_and_asks_nothing() {
    for mut server in [
        z3950(ServerRecords::Bibliographic),
        sru(ServerRecords::Bibliographic),
    ] {
        let inside = Simulated {
            at: [10, 0, 0, 7],
            connects: Err(io::ErrorKind::ConnectionRefused),
            ..Simulated::default()
        };
        let expected = (TestStep::Name, TestFailure::NotPublic);
        assert_eq!(failed(&inside, &server), expected);
        server.own_network = true;
        let expected = (TestStep::Connection, TestFailure::NotListening);
        assert_eq!(failed(&inside, &server), expected);
        assert!(inside.asked.into_inner().unwrap().is_empty());
    }
}

#[test]
fn behind_a_proxy_only_the_request_is_judged() {
    let simulated = Simulated {
        resolves: Err(io::ErrorKind::Other),
        direct: false,
        answer: page(200, TWO_RECORDS),
        ..Simulated::default()
    };
    let test = run(&simulated, &sru(ServerRecords::Bibliographic));
    assert_eq!(steps(&test), [TestStep::Search]);
    assert!(matches!(test.end, TestEnd::Read { .. }), "{test:?}");
}
