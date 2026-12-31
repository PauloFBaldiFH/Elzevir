// SPDX-License-Identifier: GPL-3.0-or-later
//! The Z39.50 client against recorded answers (docs/specs/catalog/z3950-client.md,
//! items 18 to 22). No test touches the network: each connection replays messages kept in
//! `tests/data/z3950-*.ber`, built byte by byte from the standard's ASN.1, since the
//! development environment reaches no Z39.50 server.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helpers fail the test on error"
)]

use std::collections::{BTreeSet, HashMap};
use std::io::{self, Cursor, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use elzevir_app::authority_sources::{AuthorityQuery, AuthoritySource};
use elzevir_app::drafts::{DraftField, DraftQuery, DraftSource, SourceOutcome, TypedQuery};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{QuerySettings, ServerId};
use elzevir_domain::catalog::SubjectKind;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_sources::ber;
use elzevir_sources::z3950;
use elzevir_sources::{
    Credentials, DEFAULT_TIMEOUT, Dialer, DraftServer, DraftSources, HttpAnswer, KeptAnswers,
    RecordCharset, RecordSyntax, Transport, TransportError, Z3950Server,
};

const INIT_ACCEPTED: &[u8] = include_bytes!("data/z3950-init-accepted.ber");
const INIT_REFUSED: &[u8] = include_bytes!("data/z3950-init-refused.ber");
const SEARCH_FOUND: &[u8] = include_bytes!("data/z3950-search-found.ber");
const SEARCH_DIAGNOSTIC: &[u8] = include_bytes!("data/z3950-search-diagnostic.ber");
const PRESENT_RECORDS: &[u8] = include_bytes!("data/z3950-present-records.ber");
const CLOSE: &[u8] = include_bytes!("data/z3950-close.ber");
const SEARCH_ONE: &[u8] = include_bytes!("data/z3950-search-one.ber");
const PRESENT_AUTHORITIES: &[u8] = include_bytes!("data/z3950-present-authorities.ber");

/// No SRU server here.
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

/// What each host answers, in order, and the messages each one received.
#[derive(Default)]
struct Recorded {
    answers: HashMap<&'static str, Vec<&'static [u8]>>,
    received: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

struct Replay {
    host: String,
    answers: Cursor<Vec<u8>>,
    received: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Read for Replay {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.answers.read(buffer)
    }
}

impl Write for Replay {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.received
            .lock()
            .unwrap()
            .entry(self.host.clone())
            .or_default()
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Dialer for Recorded {
    type Stream = Replay;

    fn resolve(&self, host: &str, port: u16, _: Instant) -> io::Result<Vec<SocketAddr>> {
        assert_eq!(port, 210);
        let place = self
            .hosts()
            .iter()
            .position(|known| *known == host)
            .and_then(|place| u8::try_from(place).ok())
            .ok_or(io::ErrorKind::NotFound)?;
        Ok(vec![SocketAddr::from(([192, 0, 2, place], port))])
    }

    fn connect(&self, addresses: &[SocketAddr], _: Instant, _: Instant) -> io::Result<Replay> {
        let IpAddr::V4(address) = addresses.first().unwrap().ip() else {
            return Err(io::ErrorKind::ConnectionRefused.into());
        };
        let [.., place] = address.octets();
        let host = *self.hosts().get(usize::from(place)).unwrap();
        let answers = self.answers.get(host).unwrap();
        Ok(Replay {
            host: host.to_owned(),
            answers: Cursor::new(answers.concat()),
            received: Arc::clone(&self.received),
        })
    }
}

impl Recorded {
    /// The hosts that answer; the place of each is its address.
    fn hosts(&self) -> Vec<&'static str> {
        let mut hosts: Vec<_> = self.answers.keys().copied().collect();
        hosts.sort_unstable();
        hosts
    }

    /// The tags of the messages `host` received, in order.
    fn tags(&self, host: &str) -> Vec<u32> {
        let received = self.received.lock().unwrap();
        let mut rest = received.get(host).unwrap().as_slice();
        let mut tags = Vec::new();
        while !rest.is_empty() {
            let (pdu, after) = ber::read(rest).unwrap();
            tags.push(pdu.number);
            rest = after;
        }
        tags
    }
}

fn server(name: &str, host: &str) -> DraftServer {
    DraftServer::Z3950(Z3950Server {
        name: name.to_owned(),
        host: host.to_owned(),
        port: 210,
        databases: vec!["catalogo".to_owned()],
        syntax: RecordSyntax::Usmarc,
        charset: RecordCharset::Auto,
        query: QuerySettings::default(),
        own_network: false,
        credentials: Credentials::default(),
        timeout: DEFAULT_TIMEOUT,
    })
}

fn sources(
    servers: Vec<DraftServer>,
    answers: Vec<(&'static str, Vec<&'static [u8]>)>,
) -> DraftSources<NoTransport, Recorded> {
    DraftSources::new(
        (0..).map(ServerId).zip(servers).collect(),
        NoTransport,
        Recorded {
            answers: answers.into_iter().collect(),
            ..Recorded::default()
        },
    )
}

fn isbn() -> DraftQuery {
    DraftQuery::new(&TypedQuery {
        isbn: "978-0-00-000000-2",
        ..TypedQuery::default()
    })
    .unwrap()
}

#[test]
fn a_search_brings_the_page_of_each_z3950_server() {
    let asked = sources(
        vec![
            server("Exemplo", "z.example.org"),
            server("Fora", "fora.example.org"),
            server("Recusa", "recusa.example.org"),
            server("Diagnostico", "diag.example.org"),
            server("Fechada", "fechada.example.org"),
        ],
        vec![
            (
                "z.example.org",
                vec![INIT_ACCEPTED, SEARCH_FOUND, PRESENT_RECORDS],
            ),
            ("recusa.example.org", vec![INIT_REFUSED]),
            ("diag.example.org", vec![INIT_ACCEPTED, SEARCH_DIAGNOSTIC]),
            ("fechada.example.org", vec![INIT_ACCEPTED, CLOSE]),
        ],
    );
    let results = asked.search(&isbn(), 1);
    let SourceOutcome::Found {
        total,
        drafts,
        skipped,
        missing,
        ..
    } = &results.first().unwrap().outcome
    else {
        panic!("{:?}", results.first());
    };
    // A record that is not ISO 2709 and one replaced by a diagnostic are counted, and so
    // are the sixteen of the page that never came.
    assert_eq!((*total, drafts.len(), *skipped, *missing), (37, 2, 2, 16));
    assert!(drafts.iter().all(|draft| draft.origin == "z3950:Exemplo"));
    let first = &drafts.first().unwrap().summary;
    assert_eq!(first.title, "O rio das águas claras : romance");
    assert_eq!(first.isbns, ["9780000000002"]);
    // MARC-8 by its leader, brought to UTF-8, each accent joined with its letter.
    let second = drafts.get(1).unwrap();
    assert_eq!(second.summary.title, "Contos do sertão");
    assert_eq!(second.record.marc().unwrap().leader.get(9), Some(&b'a'));
    // Init, Search, the Present, one more for the rest of the page, and Close.
    assert_eq!(asked_tags(&asked, "z.example.org"), [20, 22, 24, 24, 48]);

    let outcomes: Vec<_> = results.iter().skip(1).map(|r| r.outcome.clone()).collect();
    assert_eq!(
        outcomes,
        [
            SourceOutcome::NoResponse(NoAnswer::NoAddress),
            SourceOutcome::Refused("init refused".to_owned()),
            SourceOutcome::Refused("114: 1=7".to_owned()),
            SourceOutcome::Refused("closed by the server (reason 5)".to_owned()),
        ]
    );
    assert_eq!(asked_tags(&asked, "recusa.example.org"), [20, 48]);
}

fn asked_tags(sources: &DraftSources<NoTransport, Recorded>, host: &str) -> Vec<u32> {
    sources.dialer().tags(host)
}

/// The attributes of each Search that `host` received.
fn searches(sources: &DraftSources<NoTransport, Recorded>, host: &str) -> Vec<Vec<u8>> {
    let received = sources.dialer().received.lock().unwrap();
    let mut rest = received.get(host).unwrap().as_slice();
    let mut searches = Vec::new();
    while !rest.is_empty() {
        let (pdu, after) = ber::read(rest).unwrap();
        if pdu.number == 22 {
            let (sent, _) = rest.split_at(rest.len() - after.len());
            searches.push(sent.to_vec());
        }
        rest = after;
    }
    searches
}

/// docs/specs/catalog/copy-cataloging.md, items 16e and 16f.
#[test]
fn a_server_that_does_not_know_an_attribute_is_asked_more_simply() {
    let request = |query: &QuerySettings, field| {
        let databases = ["catalogo".to_owned()];
        z3950::search_request_of(&databases, &[(field, "9780000000002")], query)
    };
    let usual = QuerySettings::default();
    let plain = usual.simpler(true, &BTreeSet::new());
    // 118 is "Unsupported Structure attribute", and 114 the use attribute.
    let structure: &'static [u8] = {
        let mut said = SEARCH_DIAGNOSTIC.to_vec();
        let code = said.iter().rposition(|byte| *byte == 114).unwrap();
        *said.get_mut(code).unwrap() = 118;
        said.leak()
    };
    for (refusal, simpler, loosened) in [
        (
            SEARCH_DIAGNOSTIC,
            request(&usual, DraftField::Any),
            vec![DraftField::Isbn],
        ),
        (structure, request(&plain, DraftField::Isbn), Vec::new()),
    ] {
        let kept = Arc::new(KeptAnswers::default());
        let host = "z.example.org";
        let search = |answers| {
            let asked = sources(vec![server("Exemplo", host)], vec![(host, answers)])
                .keeping(Arc::clone(&kept));
            let result = asked.search_again(ServerId(0), &isbn(), 1).unwrap();
            let SourceOutcome::Found {
                total, loosened, ..
            } = result.outcome
            else {
                panic!("{:?}", result.outcome);
            };
            assert_eq!(total, 37);
            (searches(&asked, host), loosened)
        };
        let first = search(vec![INIT_ACCEPTED, refusal, SEARCH_FOUND, PRESENT_RECORDS]);
        assert_eq!(
            first.0,
            [request(&usual, DraftField::Isbn), simpler.clone()]
        );
        assert_eq!(first.1, loosened);
        // The next search asks at once in the way that was understood.
        let next = search(vec![INIT_ACCEPTED, SEARCH_FOUND, PRESENT_RECORDS]);
        assert_eq!(next, (vec![simpler], loosened));
    }
}

#[test]
fn a_page_past_the_total_asks_for_no_records() {
    let asked = sources(
        vec![server("Exemplo", "z.example.org")],
        vec![("z.example.org", vec![INIT_ACCEPTED, SEARCH_FOUND])],
    );
    let result = asked.search_one(ServerId(0), &isbn(), 3).unwrap();
    assert_eq!(
        result.outcome,
        SourceOutcome::Found {
            kept: None,
            loosened: Vec::new(),
            total: 37,
            drafts: Vec::new(),
            skipped: 0,
            missing: 0,
        }
    );
    assert_eq!(asked_tags(&asked, "z.example.org"), [20, 22, 48]);
}

/// The record titled "Livro `number`", in ISO 2709 and UTF-8.
fn book(number: u32) -> Vec<u8> {
    let field = format!("00\u{1f}aLivro {number}\u{1e}");
    let length = 24 + 12 + 1 + field.len() + 1;
    format!(
        "{length:05}nam a2200037 a 4500245{:04}00000\u{1e}{field}\u{1d}",
        field.len()
    )
    .into_bytes()
}

/// The ISO 2709 `marc` as a record of a Present response, in `syntax`.
fn record_in(syntax: &[u32], marc: &[u8]) -> Vec<u8> {
    let external = ber::element(
        ber::Class::Universal,
        true,
        ber::EXTERNAL,
        &[ber::oid(syntax), ber::context(1, marc)].concat(),
    );
    ber::sequence(&[ber::context_of(1, &[ber::context_of(1, &[external])])])
}

/// A Present response with `numbers`' books, or with diagnostic 14 in place of them all.
fn present_response(numbers: std::ops::RangeInclusive<u32>) -> Vec<u8> {
    let records: Vec<Vec<u8>> = numbers
        .map(|number| record_in(&z3950::USMARC, &book(number)))
        .collect();
    let answer = if records.is_empty() {
        ber::context_of(
            130,
            &[
                ber::oid(&[1, 2, 840, 10003, 4, 1]),
                ber::element(ber::Class::Universal, false, ber::INTEGER, &[14]),
            ],
        )
    } else {
        ber::context_of(28, &records)
    };
    ber::context_of(25, &[answer])
}

/// Page 1 of a server that answers the Presents with `batches`, one after the other: the
/// answer, and the start and count of each Present received.
fn page_in_batches(batches: Vec<Vec<u8>>) -> (SourceOutcome, Vec<(i64, i64)>) {
    let mut answers = vec![INIT_ACCEPTED, SEARCH_FOUND];
    for batch in batches {
        answers.push(Box::leak(batch.into_boxed_slice()));
    }
    let asked = sources(
        vec![server("Exemplo", "z.example.org")],
        vec![("z.example.org", answers)],
    );
    let outcome = asked.search_one(ServerId(0), &isbn(), 1).unwrap().outcome;
    let received = asked.dialer().received.lock().unwrap();
    let mut rest = received.get("z.example.org").unwrap().as_slice();
    let mut presents = Vec::new();
    while !rest.is_empty() {
        let (pdu, after) = ber::read(rest).unwrap();
        if pdu.number == 24 {
            let fields = pdu.children().unwrap();
            let number = |tag| {
                let field = fields.iter().find(|field| field.is_context(tag));
                field.unwrap().integer().unwrap()
            };
            presents.push((number(30), number(29)));
        }
        rest = after;
    }
    (outcome, presents)
}

/// The titles of `outcome` and how many records of its page the server did not send.
fn books(outcome: SourceOutcome) -> Option<(Vec<String>, u32)> {
    match outcome {
        SourceOutcome::Found {
            total: 37,
            drafts,
            skipped: 0,
            missing,
            ..
        } => Some((
            drafts
                .into_iter()
                .map(|draft| draft.summary.title)
                .collect(),
            missing,
        )),
        _ => None,
    }
}

/// Asserts that `outcome` has books 1 to `last`, and `not_sent` records missing.
fn assert_books(outcome: SourceOutcome, last: u32, not_sent: u32) {
    let expected = (1..=last).map(|number| format!("Livro {number}")).collect();
    assert_eq!(books(outcome), Some((expected, not_sent)));
}

#[test]
fn a_page_sent_in_parts_comes_whole() {
    let (outcome, presents) = page_in_batches(vec![
        present_response(1..=2),
        present_response(3..=15),
        present_response(16..=20),
    ]);
    assert_books(outcome, 20, 0);
    assert_eq!(presents, [(1, 20), (3, 18), (16, 5)]);
}

#[test]
#[expect(
    clippy::reversed_empty_ranges,
    reason = "an empty range is the response without records"
)]
fn what_a_server_never_sends_is_counted_and_the_rest_kept() {
    // The connection ends, the server refuses the rest, or repeats what it sent.
    for last in [
        None,
        Some(present_response(1..=0)),
        Some(present_response(1..=2)),
    ] {
        let batches = [Some(present_response(1..=2)), last];
        let (outcome, presents) = page_in_batches(batches.into_iter().flatten().collect());
        assert_books(outcome, 2, 18);
        assert_eq!(presents, [(1, 20), (3, 18)]);
    }
}

#[test]
fn an_answer_with_an_indefinite_length_is_read() {
    // The same Init response with the outer length left open and closed by two zeros.
    let (init, _) = ber::read(INIT_ACCEPTED).unwrap();
    let open = [&[0xB5, 0x80][..], init.content, &[0, 0]].concat();
    let asked = sources(
        vec![server("Exemplo", "z.example.org")],
        vec![(
            "z.example.org",
            vec![Box::leak(open.into_boxed_slice()), SEARCH_DIAGNOSTIC],
        )],
    );
    assert_eq!(
        asked.search_one(ServerId(0), &isbn(), 1).unwrap().outcome,
        SourceOutcome::Refused("114: 1=7".to_owned())
    );
}

#[test]
fn a_server_that_stops_midway_gave_no_response() {
    let asked = sources(
        vec![server("Exemplo", "z.example.org")],
        vec![("z.example.org", vec![INIT_ACCEPTED, &SEARCH_FOUND[..5]])],
    );
    assert_eq!(
        asked.search_one(ServerId(0), &isbn(), 1).unwrap().outcome,
        SourceOutcome::NoResponse(NoAnswer::Broken)
    );
}

#[test]
fn an_authority_search_asks_by_the_class_and_reads_the_heading() {
    let asked = sources(
        vec![server("Autoridades", "auth.example.org")],
        vec![(
            "auth.example.org",
            vec![INIT_ACCEPTED, SEARCH_ONE, PRESENT_AUTHORITIES],
        )],
    );
    let query = AuthorityQuery::new("Rio Paraná", SubjectKind::Place).unwrap();
    let result = asked.search_one_authority(ServerId(0), &query, 1).unwrap();
    let SourceOutcome::Found {
        total,
        drafts,
        skipped,
        missing,
        ..
    } = result.outcome
    else {
        panic!("{:?}", result.outcome);
    };
    assert_eq!((total, drafts.len(), skipped, missing), (1, 1, 0, 0));
    let draft = drafts.first().unwrap();
    assert_eq!(draft.origin, "z3950:Autoridades");
    assert_eq!(draft.heading.kind, SubjectKind::Place);
    // MARC-8 by its leader, brought to UTF-8, each accent joined with its letter.
    assert_eq!(draft.heading.heading, "Paraná, Rio");
    assert_eq!(
        draft.heading.identifier.as_deref(),
        Some("(XX-Ex)sh00000003")
    );
    assert_eq!(draft.heading.variants, ["Rio Paraná"]);
    // A place is a subject heading: Bib-1 use attribute 21 (Koha `subject`).
    let received = asked.dialer().received.lock().unwrap();
    let sent = received.get("auth.example.org").unwrap();
    let use_21 = [0x30, 0x08, 0x9F, 0x78, 0x01, 0x01, 0x9F, 0x79, 0x01, 0x15];
    assert!(sent.windows(use_21.len()).any(|bytes| bytes == use_21));
    let name = "Rio Paraná".as_bytes();
    assert!(sent.windows(name.len()).any(|bytes| bytes == name));
}

/// A UNIMARC book in ISO 2709 whose `100` declares `charset`.
fn unimarc_book(charset: &str, title: &[u8]) -> Vec<u8> {
    let field = |tag: [u8; 3], value: &[u8]| Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: vec![Subfield {
            code: b'a',
            value: value.to_vec(),
        }],
    };
    let coded = format!("{:<26}{charset}    ba", "20261222d2019    m  y0porb");
    let record = Record {
        leader: *b"00000nam  2200000   4500",
        fields: vec![
            field(*b"100", coded.as_bytes()),
            field(*b"200", title),
            field(*b"995", b"local"),
        ],
    };
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

/// The titles a server set to `syntax` and `charset` brings when it sends `records`, how
/// many were unreadable, and the syntax it was asked for.
fn titles_of(
    syntax: RecordSyntax,
    charset: RecordCharset,
    records: &[Vec<u8>],
) -> (Vec<String>, u32, Vec<u8>) {
    let present = ber::context_of(25, &[ber::context_of(28, records)]);
    let mut unimarc = server("Exemplo", "z.example.org");
    if let DraftServer::Z3950(server) = &mut unimarc {
        server.syntax = syntax;
        server.charset = charset;
    }
    let asked = sources(
        vec![unimarc],
        vec![(
            "z.example.org",
            vec![
                INIT_ACCEPTED,
                SEARCH_FOUND,
                Box::leak(present.into_boxed_slice()),
            ],
        )],
    );
    let SourceOutcome::Found {
        drafts, skipped, ..
    } = asked.search_one(ServerId(0), &isbn(), 1).unwrap().outcome
    else {
        return Default::default();
    };
    let received = asked.dialer().received.lock().unwrap();
    let mut rest = received.get("z.example.org").unwrap().as_slice();
    let mut asked_for = Vec::new();
    while !rest.is_empty() {
        let (pdu, after) = ber::read(rest).unwrap();
        if pdu.number == 24 && asked_for.is_empty() {
            let fields = pdu.children().unwrap();
            let field = fields.iter().find(|field| field.is_context(104)).unwrap();
            asked_for = field.content.to_vec();
        }
        rest = after;
    }
    let titles = drafts.into_iter().map(|d| d.summary.title).collect();
    (titles, skipped, asked_for)
}

#[test]
fn a_unimarc_server_is_asked_for_unimarc_and_its_records_are_drafts() {
    let records = [
        // ISO 5426: acute accent (0xC2) before the letter.
        record_in(&z3950::UNIMARC, &unimarc_book("0103", b"Caf\xC2e")),
        record_in(&z3950::UNIMARC, &unimarc_book("50  ", "Chá".as_bytes())),
        // Says UTF-8 and is not.
        record_in(&z3950::UNIMARC, &unimarc_book("50  ", b"Caf\xC2e")),
        // A server may answer MARC21 all the same.
        record_in(&z3950::USMARC, &book(7)),
    ];
    let (titles, skipped, asked_for) =
        titles_of(RecordSyntax::Unimarc, RecordCharset::Auto, &records);
    assert_eq!(titles, ["Café", "Chá", "Livro 7"]);
    assert_eq!(skipped, 1);
    assert_eq!(asked_for, ber::oid_content(&z3950::UNIMARC));

    // The character set of the server wins over what the records declare.
    let (titles, skipped, _) = titles_of(
        RecordSyntax::Unimarc,
        RecordCharset::Iso5426,
        &records[2..3],
    );
    assert_eq!((titles, skipped), (vec!["Café".to_owned()], 0));
}

#[test]
fn a_unimarc_record_under_the_name_of_marc21_is_read_as_unimarc() {
    let records = [record_in(
        &z3950::USMARC,
        &unimarc_book("50  ", "Chá".as_bytes()),
    )];
    let (titles, skipped, asked_for) =
        titles_of(RecordSyntax::Usmarc, RecordCharset::Auto, &records);
    assert_eq!((titles, skipped), (vec!["Chá".to_owned()], 0));
    assert_eq!(asked_for, ber::oid_content(&z3950::USMARC));
}

/// Says where a name leads, and refuses every connection.
struct Leads {
    to: Vec<IpAddr>,
    connected: Mutex<Vec<IpAddr>>,
}

impl Dialer for &Leads {
    type Stream = Replay;

    fn resolve(&self, _: &str, port: u16, _: Instant) -> io::Result<Vec<SocketAddr>> {
        let at = |address: &IpAddr| SocketAddr::new(*address, port);
        Ok(self.to.iter().map(at).collect())
    }

    fn connect(&self, addresses: &[SocketAddr], _: Instant, _: Instant) -> io::Result<Replay> {
        let tried = addresses.iter().map(SocketAddr::ip);
        self.connected.lock().unwrap().extend(tried);
        Err(io::ErrorKind::ConnectionRefused.into())
    }
}

/// docs/specs/catalog/copy-cataloging.md, items 22 to 22b.
#[test]
fn a_name_that_leads_inside_the_library_is_asked_only_with_the_exception() {
    let ip = |text: &str| -> IpAddr { text.parse().unwrap() };
    let (inside, outside) = (ip("192.168.0.10"), ip("192.0.2.7"));
    for (to, own_network, expected, connected) in [
        (vec![inside, ip("::1")], false, NoAnswer::NotPublic, vec![]),
        (
            vec![inside, outside],
            false,
            NoAnswer::NotListening,
            vec![outside],
        ),
        (
            vec![inside, outside],
            true,
            NoAnswer::NotListening,
            vec![inside, outside],
        ),
    ] {
        let leads = Leads {
            to,
            connected: Mutex::default(),
        };
        let DraftServer::Z3950(mut asked) = server("Vizinha", "z.example.org") else {
            panic!("a Z39.50 server");
        };
        asked.own_network = own_network;
        let asked = vec![(ServerId(1), DraftServer::Z3950(asked))];
        let results = DraftSources::new(asked, NoTransport, &leads).search(&isbn(), 1);
        let SourceOutcome::NoResponse(why) = results[0].outcome else {
            panic!("{results:?}");
        };
        assert_eq!(why, expected);
        assert_eq!(why.is_not_asked(), expected == NoAnswer::NotPublic);
        assert_eq!(*leads.connected.lock().unwrap(), connected);
    }
}
