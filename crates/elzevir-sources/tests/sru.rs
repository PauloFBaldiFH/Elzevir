// SPDX-License-Identifier: GPL-3.0-or-later
//! The SRU client against recorded answers (docs/specs/catalog/draft-sources.md).
//! No test touches the network: the transport is a table of answers.
#![expect(
    clippy::unwrap_used,
    clippy::unnecessary_wraps,
    reason = "integration test: helpers fail the test on error and build transport answers"
)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use elzevir_app::authority_sources::{AuthorityQuery, AuthoritySource};
use elzevir_app::drafts::{
    DraftField, DraftQuery, DraftSource, DraftSummary, SourceOutcome, TypedQuery, approved,
};
use elzevir_app::source_health::{Asked, PauseReason, Sign, Watch};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{PasswordState, ServerId, ServerLogin, ServerPassword};
use elzevir_domain::catalog::SubjectKind;
use elzevir_sources::{
    Credentials, DEFAULT_TIMEOUT, Dialer, DraftServer, DraftSources, HttpAnswer, KeptAnswers,
    SruServer, SruVersion, Transport, TransportError,
};

const TWO_RECORDS: &[u8] = include_bytes!("data/sru-1.2-two-records.xml");
const DIAGNOSTIC: &[u8] = include_bytes!("data/sru-1.2-diagnostic.xml");
const EMPTY: &[u8] = include_bytes!("data/sru-2.0-empty.xml");
const AUTHORITIES: &[u8] = include_bytes!("data/sru-1.2-authorities.xml");

/// Answers by server URL prefix, and remembers what was asked.
struct Recorded {
    answers: Vec<(&'static str, Result<HttpAnswer, TransportError>)>,
    asked: Mutex<Vec<(String, Duration)>>,
    /// The `Authorization` header of each request that had one.
    authorized: Mutex<Vec<String>>,
}

impl Transport for Recorded {
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        _: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        self.asked.lock().unwrap().push((url.to_owned(), timeout));
        let mut authorized = self.authorized.lock().unwrap();
        authorized.extend(authorization.map(str::to_owned));
        self.answers
            .iter()
            .find(|(prefix, _)| url.starts_with(prefix))
            .map_or(Err(TransportError::NoResponse), |(_, answer)| {
                answer.clone()
            })
    }
}

fn ok(body: &[u8]) -> Result<HttpAnswer, TransportError> {
    Ok(HttpAnswer {
        status: 200,
        body: body.to_vec(),
        retry_after: None,
        moved_to: None,
    })
}

fn server(name: &str, url: &str) -> SruServer {
    SruServer {
        name: name.to_owned(),
        url: url.to_owned(),
        version: SruVersion::V1_2,
        record_schema: "marcxml".to_owned(),
        timeout: DEFAULT_TIMEOUT,
        fields: HashMap::from([
            (DraftField::Isbn, "bath.isbn".to_owned()),
            (DraftField::Title, "dc.title".to_owned()),
            (DraftField::Any, "cql.anywhere".to_owned()),
        ]),
        own_network: false,
        credentials: Credentials::default(),
    }
}

/// No Z39.50 server here: every connection is refused.
struct NoDialer;

impl Dialer for NoDialer {
    type Stream = std::io::Cursor<Vec<u8>>;

    fn resolve(&self, _: &str, port: u16, _: Instant) -> std::io::Result<Vec<SocketAddr>> {
        Ok(vec![SocketAddr::from(([192, 0, 2, 1], port))])
    }

    fn connect(&self, _: &[SocketAddr], _: Instant, _: Instant) -> std::io::Result<Self::Stream> {
        Err(std::io::ErrorKind::ConnectionRefused.into())
    }
}

fn sources(
    servers: Vec<SruServer>,
    answers: Vec<(&'static str, Result<HttpAnswer, TransportError>)>,
) -> DraftSources<Recorded, NoDialer> {
    DraftSources::new(
        (0..)
            .map(ServerId)
            .zip(servers.into_iter().map(DraftServer::Sru))
            .collect(),
        Recorded {
            answers,
            asked: Mutex::new(Vec::new()),
            authorized: Mutex::default(),
        },
        NoDialer,
    )
}

fn isbn_and_title() -> DraftQuery {
    DraftQuery::new(&TypedQuery {
        isbn: "978-0-00-000000-2",
        title: "rio",
        ..TypedQuery::default()
    })
    .unwrap()
}

/// Leaves alone the first server, and hears the others.
#[derive(Default)]
struct Watched {
    heard: Mutex<Vec<Vec<(i64, Sign)>>>,
}

const PAUSED: NoAnswer = NoAnswer::Paused {
    why: PauseReason::Failures,
    left: Duration::from_mins(4),
};

impl Watch for Watched {
    fn leave_alone(&self, server: ServerId) -> Option<NoAnswer> {
        (server == ServerId(0)).then_some(PAUSED)
    }

    fn is_slower(&self, _: ServerId) -> bool {
        false
    }

    fn heard(&self, asked: Vec<Asked>) {
        let mut signs: Vec<_> = asked.iter().map(|one| (one.server.0, one.sign)).collect();
        signs.sort_by_key(|(server, _)| *server);
        self.heard.lock().unwrap().push(signs);
    }
}

/// docs/specs/catalog/copy-cataloging.md, items 17 to 19.
#[test]
fn a_search_leaves_a_paused_server_alone_and_says_how_the_others_went() {
    let answer = |status, body: &str, retry_after| {
        Ok(HttpAnswer {
            status,
            body: body.as_bytes().to_vec(),
            retry_after,
            moved_to: None,
        })
    };
    let busy = "<searchRetrieveResponse><numberOfRecords>0</numberOfRecords><diagnostics>
        <diagnostic><uri>info:srw/diagnostic/1/2</uri><message>later</message></diagnostic>
        </diagnostics></searchRetrieveResponse>";
    let wait = Some(Duration::from_secs(90));
    let page = "<!DOCTYPE html><HTML><title>Security Challenge</title></HTML>";
    let cases = [
        ("https://s0.example.org/", ok(TWO_RECORDS), Sign::Answered),
        ("https://s1.example.org/", ok(EMPTY), Sign::Answered),
        ("https://s2.example.org/", ok(DIAGNOSTIC), Sign::Answered),
        (
            "https://s3.example.org/",
            answer(404, "", None),
            Sign::Answered,
        ),
        (
            "https://s4.example.org/",
            answer(403, "", None),
            Sign::Blocked,
        ),
        (
            "https://s5.example.org/",
            answer(200, page, None),
            Sign::Blocked,
        ),
        (
            "https://s6.example.org/",
            answer(503, page, wait),
            Sign::Blocked,
        ),
        (
            "https://s7.example.org/",
            answer(429, "", wait),
            Sign::AskedForLess(wait),
        ),
        (
            "https://s8.example.org/",
            answer(503, "", None),
            Sign::AskedForLess(None),
        ),
        (
            "https://s9.example.org/",
            answer(200, busy, None),
            Sign::AskedForLess(None),
        ),
        (
            "https://s10.example.org/",
            Err(TransportError::Insecure),
            Sign::Silent(NoAnswer::Insecure),
        ),
    ];
    let servers = cases
        .iter()
        .map(|(url, ..)| server(url, url.trim_end_matches('/')))
        .collect();
    let answers = cases
        .iter()
        .map(|(url, answer, _)| (url.trim_end_matches('/'), answer.clone()))
        .collect();
    let watch = Arc::new(Watched::default());
    let sources = sources(servers, answers).watched_by(Arc::clone(&watch) as _);

    let results = sources.search(&isbn_and_title(), 1);
    assert_eq!(results.len(), cases.len(), "each has its line");
    assert_eq!(results[0].outcome, SourceOutcome::NoResponse(PAUSED));
    let alone = |server| sources.search_one(ServerId(server), &isbn_and_title(), 1);
    assert_eq!(alone(0).unwrap().outcome, results[0].outcome);
    assert_eq!(alone(4).unwrap().outcome, results[4].outcome);
    assert!(
        !sources
            .transport()
            .asked
            .lock()
            .unwrap()
            .iter()
            .any(|asked| asked.0.contains("s0.")),
        "a paused server is sent nothing"
    );

    // One line per search, with everybody who was asked.
    let heard = watch.heard.lock().unwrap();
    let expected: Vec<_> = (1..)
        .zip(cases.iter().skip(1))
        .map(|(id, (.., sign))| (id, *sign))
        .collect();
    assert_eq!(*heard, [expected, vec![(4, Sign::Blocked)]]);
}

/// docs/specs/catalog/copy-cataloging.md, items 16 to 16b.
#[test]
fn a_repeated_search_sends_nothing_until_it_is_asked_again() {
    let servers = || {
        vec![
            server("Quieta", "https://quieta.example.org/sru"),
            server("Exemplo", "https://sru.example.org/cat"),
            server("Vazia", "https://vazia.example.org/sru"),
            server("Recusa", "https://recusa.example.org/sru"),
        ]
    };
    // A page that is not whole is not kept, so here the server has just what it sends.
    let whole = String::from_utf8_lossy(TWO_RECORDS).replace(">37<", ">3<");
    // "Query syntax error": there is no simpler way to ask.
    let refusal = String::from_utf8_lossy(DIAGNOSTIC).replace("1/16", "1/10");
    let answers = || {
        vec![
            ("https://quieta.example.org/", ok(whole.as_bytes())),
            ("https://sru.example.org/", ok(whole.as_bytes())),
            ("https://vazia.example.org/", ok(EMPTY)),
            ("https://recusa.example.org/", ok(refusal.as_bytes())),
        ]
    };
    let kept = Arc::new(KeptAnswers::default());
    let first = sources(servers(), answers()).keeping(Arc::clone(&kept));
    let query = isbn_and_title();
    let when = |outcome: &SourceOutcome| match outcome {
        SourceOutcome::Found { kept, .. } => *kept,
        _ => None,
    };
    let sent = first.search(&query, 1);
    assert!(sent.iter().all(|one| when(&one.outcome).is_none()));
    assert_eq!(asked_urls(&first).len(), 4);

    // Another search of the library, which leaves the first server alone.
    let watch = Arc::new(Watched::default());
    let second = sources(servers(), answers())
        .keeping(Arc::clone(&kept))
        .watched_by(Arc::clone(&watch) as _);
    let again = second.search(&query, 1);
    let urls: Vec<_> = asked_urls(&second)
        .into_iter()
        .map(|(url, _)| url)
        .collect();
    assert!(
        matches!(&urls[..], [url] if url.starts_with("https://recusa.")),
        "a refusal is not kept: {urls:?}"
    );
    assert_eq!(*watch.heard.lock().unwrap(), [[(3, Sign::Answered)]]);
    for (before, mut after) in sent.iter().zip(again).take(3) {
        assert!(when(&after.outcome).is_some(), "{after:?}");
        if let SourceOutcome::Found { kept, .. } = &mut after.outcome {
            *kept = None;
        }
        assert_eq!(before.outcome, after.outcome);
    }

    // Asked again, the server itself answers, unless it is left alone.
    let alone = |server| second.search_one(ServerId(server), &query, 1).unwrap();
    let anew = |server| second.search_again(ServerId(server), &query, 1).unwrap();
    assert!(when(&alone(1).outcome).is_some());
    assert_eq!(asked_urls(&second).len(), 1);
    assert_eq!(anew(1).outcome, sent[1].outcome);
    assert_eq!(asked_urls(&second).len(), 2);
    assert_eq!(anew(0).outcome, SourceOutcome::NoResponse(PAUSED));
    assert!(when(&alone(0).outcome).is_some(), "it is still kept");
    // Another page is another question.
    assert!(when(&second.search_one(ServerId(1), &query, 2).unwrap().outcome).is_none());
}

/// Has no index of ISBN, and says so to whoever asks for it.
struct NoIsbn {
    asked: Mutex<Vec<String>>,
}

impl Transport for NoIsbn {
    fn get(
        &self,
        url: &str,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        self.asked.lock().unwrap().push(url.to_owned());
        ok(if url.contains("bath.isbn") {
            DIAGNOSTIC
        } else {
            TWO_RECORDS
        })
    }
}

/// docs/specs/catalog/copy-cataloging.md, items 16e and 16f.
#[test]
fn a_server_without_an_index_is_asked_again_for_the_words_anywhere() {
    let kept = Arc::new(KeptAnswers::default());
    let ask = |changed: bool| {
        let mut server = server("Exemplo", "https://sru.example.org/cat");
        if changed {
            server.record_schema = "marc21".to_owned();
        }
        let transport = NoIsbn {
            asked: Mutex::default(),
        };
        let sources = DraftSources::new(
            vec![(ServerId(0), DraftServer::Sru(server))],
            transport,
            NoDialer,
        )
        .keeping(Arc::clone(&kept));
        let found = sources.search_again(ServerId(0), &isbn_and_title(), 1);
        let SourceOutcome::Found {
            total, loosened, ..
        } = found.unwrap().outcome
        else {
            panic!("the server answers without the index");
        };
        assert_eq!((total, &loosened[..]), (37, &[DraftField::Isbn][..]));
        let asked = sources.transport().asked.lock().unwrap();
        // The rest of the page is asked for in the same way.
        let usual = asked.iter().filter(|url| url.contains("bath.isbn")).count();
        assert!(asked.len() > usual);
        for url in asked.iter().skip(usual) {
            assert!(url.contains("cql.anywhere"), "{url}");
            assert!(url.contains("dc.title"), "{url}");
        }
        usual
    };
    assert_eq!(ask(false), 1, "as Koha asks, and then more simply");
    assert_eq!(ask(false), 0, "the way it understood is remembered");
    assert_eq!(ask(true), 1, "a changed server is asked as Koha asks");
}

/// docs/specs/catalog/copy-cataloging.md, item 16e.
#[test]
fn a_server_that_refuses_every_index_is_asked_three_times_at_most() {
    let asked = sources(
        vec![server("Recusa", "https://recusa.example.org/sru")],
        vec![("https://recusa.example.org/", ok(DIAGNOSTIC))],
    );
    let outcome = asked
        .search_one(ServerId(0), &isbn_and_title(), 1)
        .unwrap()
        .outcome;
    assert!(
        matches!(&outcome, SourceOutcome::Refused(said) if said.contains("bath.isbn")),
        "{outcome:?}"
    );
    assert_eq!(asked_urls(&asked).len(), 3);
}

#[test]
fn a_search_brings_each_servers_drafts_with_their_origin() {
    let mut slow = server("Lenta", "https://lenta.example.org/sru");
    slow.timeout = Duration::from_secs(3);
    let asked = sources(
        vec![
            server("Exemplo", "https://sru.example.org/cat"),
            slow,
            server("Recusa", "http://recusa.example.org/sru"),
            server("Fora", "https://fora.example.org/sru"),
            server("Vazia", "https://vazia.example.org/sru"),
        ],
        vec![
            ("https://sru.example.org/cat?", ok(TWO_RECORDS)),
            (
                "https://lenta.example.org/",
                Err(TransportError::NoResponse),
            ),
            ("http://recusa.example.org/", ok(DIAGNOSTIC)),
            (
                "https://fora.example.org/",
                Ok(HttpAnswer {
                    status: 503,
                    body: Vec::new(),
                    retry_after: None,
                    moved_to: None,
                }),
            ),
            ("https://vazia.example.org/", ok(EMPTY)),
        ],
    );
    let results = asked.search(&isbn_and_title(), 2);
    let names: Vec<_> = results
        .iter()
        .map(|result| result.source.as_str())
        .collect();
    assert_eq!(names, ["Exemplo", "Lenta", "Recusa", "Fora", "Vazia"]);
    let listed: Vec<_> = asked.sources().into_iter().map(|one| one.name).collect();
    assert_eq!(listed, names);
    // One server alone answers as it does among the others.
    assert_eq!(
        asked.search_one(ServerId(2), &isbn_and_title(), 2).as_ref(),
        results.get(2)
    );
    assert_eq!(asked.search_one(ServerId(5), &isbn_and_title(), 2), None);

    let SourceOutcome::Found {
        total,
        drafts,
        skipped,
        missing,
        ..
    } = &results[0].outcome
    else {
        panic!("{:?}", results[0].outcome);
    };
    // The third record has a broken leader: left out and counted. The recording repeats the
    // same three when asked for the rest, so the other fourteen of page 2 never came.
    assert_eq!((*total, drafts.len(), *skipped, *missing), (37, 2, 1, 14));
    assert!(drafts.iter().all(|draft| draft.origin == "sru:Exemplo"));
    assert_eq!(
        drafts[0].summary,
        DraftSummary {
            title: "O rio das águas claras : romance".to_owned(),
            author: Some("Lemos, Teodora, 1950-".to_owned()),
            edition: Some("2. ed".to_owned()),
            publication: Some("Curitiba · Editora Exemplo · 2020".to_owned()),
            isbns: vec!["9780000000002".to_owned()],
        },
        "{:?}",
        drafts[0].summary
    );
    assert_eq!(drafts[1].summary.title, "Contos do interior \"reunidos\"");
    assert_eq!(
        results[1].outcome,
        SourceOutcome::NoResponse(NoAnswer::Broken)
    );
    assert_eq!(
        results[2].outcome,
        SourceOutcome::Refused("bath.isbn: Unsupported index".to_owned())
    );
    assert_eq!(
        results[3].outcome,
        SourceOutcome::Refused("HTTP 503".to_owned())
    );
    assert_eq!(
        results[4].outcome,
        SourceOutcome::Found {
            kept: None,
            loosened: Vec::new(),
            total: 0,
            drafts: Vec::new(),
            skipped: 0,
            missing: 0,
        }
    );
}

#[test]
fn the_request_carries_the_koha_cql_the_page_and_each_servers_time_limit() {
    let mut slow = server("Lenta", "https://lenta.example.org/sru");
    slow.timeout = Duration::from_secs(3);
    slow.version = SruVersion::V2_0;
    let asked = sources(
        vec![server("Exemplo", "https://sru.example.org/cat"), slow],
        Vec::new(),
    );
    asked.search(&isbn_and_title(), 2);
    let mut seen = asked_urls(&asked);
    seen.sort();
    assert_eq!(
        seen,
        [
            (
                "https://lenta.example.org/sru?operation=searchRetrieve&version=2.0\
                 &query=bath.isbn%3D%229780000000002%22%20and%20dc.title%3D%22rio%22\
                 &startRecord=21&maximumRecords=20&recordSchema=marcxml&recordXMLEscaping=xml"
                    .to_owned(),
                Duration::from_secs(3)
            ),
            (
                "https://sru.example.org/cat?operation=searchRetrieve&version=1.2\
                 &query=bath.isbn%3D%229780000000002%22%20and%20dc.title%3D%22rio%22\
                 &startRecord=21&maximumRecords=20&recordSchema=marcxml&recordPacking=xml"
                    .to_owned(),
                DEFAULT_TIMEOUT
            ),
        ]
    );
}

fn asked_urls(sources: &DraftSources<Recorded, NoDialer>) -> Vec<(String, Duration)> {
    sources.transport().asked.lock().unwrap().clone()
}

/// docs/specs/catalog/copy-cataloging.md, item 10b.
#[test]
fn a_server_with_a_login_is_sent_it_and_its_password_shows_nowhere() {
    let login = ServerLogin {
        name: "library".to_owned(),
        password: PasswordState::Kept("0".to_owned()),
        ..ServerLogin::default()
    };
    let mut closed = server("Fechada", "https://closed.example.org/sru");
    closed.credentials = Credentials::new(&login, ServerPassword::new("hush"));
    let open = server("Aberta", "https://open.example.org/sru");
    let refusal = "<searchRetrieveResponse><diagnostics><diagnostic>\
                   <uri>info:srw/diagnostic/1/3</uri><details>library/hush</details>\
                   <message>Authentication error</message>\
                   </diagnostic></diagnostics></searchRetrieveResponse>";
    let sources = sources(
        vec![closed, open],
        vec![
            ("https://closed.example.org/", ok(refusal.as_bytes())),
            ("https://open.example.org/", ok(EMPTY)),
        ],
    );
    let results = sources.search(&isbn_and_title(), 1);
    let SourceOutcome::Refused(said) = &results[0].outcome else {
        panic!("{results:?}");
    };
    assert!(said.contains("***") && !said.contains("hush"), "{said}");
    // Only the server with a login gets the header: "library:hush".
    let authorized = sources.transport().authorized.lock().unwrap().clone();
    assert_eq!(authorized, ["Basic bGlicmFyeTpodXNo"]);
}

/// A server with 25 records that sends at most ten at a time.
struct TenAtATime {
    asked: Mutex<Vec<(u32, u32, Duration)>>,
    /// The first position it does not answer for.
    silent_from: u32,
}

impl Transport for TenAtATime {
    fn get(
        &self,
        url: &str,
        _: Option<&str>,
        _: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        let number = |name: &str| -> u32 {
            let (_, value) = url.split_once(name).unwrap();
            value.split('&').next().unwrap().parse().unwrap()
        };
        let (start, count) = (number("&startRecord="), number("&maximumRecords="));
        self.asked.lock().unwrap().push((start, count, timeout));
        if start >= self.silent_from {
            return Err(TransportError::NoResponse);
        }
        let records: Vec<String> = (start..start + count.min(10))
            .map(|number| {
                format!(
                    "<record><recordData><record xmlns=\"http://www.loc.gov/MARC21/slim\">\
                     <leader>00000nam a2200000 a 4500</leader>\
                     <datafield tag=\"245\" ind1=\"0\" ind2=\"0\">\
                     <subfield code=\"a\">Livro {number}</subfield></datafield>\
                     </record></recordData></record>"
                )
            })
            .collect();
        let records = records.concat();
        ok(format!(
            "<searchRetrieveResponse><numberOfRecords>25</numberOfRecords>\
             <records>{records}</records></searchRetrieveResponse>"
        )
        .as_bytes())
    }
}

#[test]
fn a_page_sent_in_parts_comes_whole_within_the_time_limit() {
    for (silent_from, titles, missing) in [(100, 20, 0), (11, 10, 10)] {
        let asked = DraftSources::new(
            vec![(
                ServerId(1),
                DraftServer::Sru(server("Dez", "https://dez.example.org/")),
            )],
            TenAtATime {
                asked: Mutex::new(Vec::new()),
                silent_from,
            },
            NoDialer,
        );
        let SourceOutcome::Found {
            total: 25,
            drafts,
            skipped: 0,
            missing: not_sent,
            ..
        } = asked.search(&isbn_and_title(), 1).remove(0).outcome
        else {
            panic!("not found");
        };
        let expected: Vec<String> = (1..=titles).map(|n| format!("Livro {n}")).collect();
        let found: Vec<String> = drafts.into_iter().map(|d| d.summary.title).collect();
        assert_eq!((found, not_sent), (expected, missing));
        let requests = asked.transport().asked.lock().unwrap();
        let [(1, 20, whole), (11, 10, rest)] = requests.as_slice() else {
            panic!("{requests:?}");
        };
        // The second request only has what the first one left of the server's time.
        assert_eq!(*whole, DEFAULT_TIMEOUT);
        assert!(rest < whole, "{rest:?}");
    }
}

#[test]
fn answers_that_are_not_sru_are_refusals() {
    let asked = sources(
        vec![server("Html", "https://html.example.org/")],
        vec![(
            "https://html.example.org/",
            ok(b"<html><body>oops</body></html>"),
        )],
    );
    assert_eq!(
        asked.search(&isbn_and_title(), 1)[0].outcome,
        SourceOutcome::Refused("not an SRU searchRetrieve response".to_owned())
    );
    let doctype = sources(
        vec![server("Dtd", "https://dtd.example.org/")],
        vec![(
            "https://dtd.example.org/",
            ok(b"<!DOCTYPE x [<!ENTITY a \"b\">]><x>&a;</x>"),
        )],
    );
    assert_eq!(
        doctype.search(&isbn_and_title(), 1)[0].outcome,
        SourceOutcome::Refused("unreadable SRU response".to_owned())
    );
}

#[test]
fn an_authority_search_uses_the_index_of_the_class_and_skips_other_records() {
    let mut authorities = server("Autoridades", "https://auth.example.org/sru");
    authorities.fields = HashMap::from([
        (DraftField::PersonalName, "local.personalName".to_owned()),
        (DraftField::Any, "cql.anywhere".to_owned()),
    ]);
    let asked = sources(
        vec![authorities],
        vec![("https://auth.example.org/", ok(AUTHORITIES))],
    )
    .keeping(Arc::default());
    let query = AuthorityQuery::new("Lemos", SubjectKind::Person).unwrap();
    let results = asked.search_authorities(&query, 1);
    assert_eq!(asked.authority_sources()[0].name, "Autoridades");
    let SourceOutcome::Found {
        total,
        drafts,
        skipped,
        missing,
        ..
    } = &results.first().unwrap().outcome
    else {
        panic!("{results:?}");
    };
    // The bibliographic record is not an authority: left out and counted.
    assert_eq!((*total, drafts.len(), *skipped, *missing), (3, 2, 1, 0));
    let headings: Vec<_> = drafts
        .iter()
        .map(|draft| draft.heading.heading.as_str())
        .collect();
    assert_eq!(
        headings,
        ["Lemos, Teodora, 1950-", "Lemos, Teodoro, 1901-1977"]
    );
    assert_eq!(
        drafts.first().unwrap().heading.identifier.as_deref(),
        Some("(XX-Ex)n  00000001")
    );
    let (url, _) = asked_urls(&asked).pop().unwrap();
    assert!(
        url.contains("query=local.personalName%3D%22Lemos%22&"),
        "{url}"
    );
    // The same name again asks nobody, unless the server itself is wanted (item 16 of
    // copy-cataloging.md).
    asked.search_one_authority(ServerId(0), &query, 1);
    assert_eq!(asked_urls(&asked).len(), 1);
    asked.search_authority_again(ServerId(0), &query, 1);
    assert_eq!(asked_urls(&asked).len(), 2);
    // A family has no index of its own here: `any` stands in.
    asked.search_one_authority(
        ServerId(0),
        &AuthorityQuery::new("Lemos", SubjectKind::Family).unwrap(),
        1,
    );
    let (url, _) = asked_urls(&asked).pop().unwrap();
    assert!(url.contains("query=cql.anywhere%3D%22Lemos%22&"), "{url}");
}

/// A UNIMARC book as an SRU server sends it, with the elements' `prefix`, the `attributes`
/// of its record, and its `title`.
fn unimarc_xml(prefix: &str, attributes: &str, title: &str) -> String {
    let field = |tag: &str, code: &str, value: &str| {
        format!(
            "<{prefix}datafield tag=\"{tag}\" ind1=\" \" ind2=\" \">\
             <{prefix}subfield code=\"{code}\">{value}</{prefix}subfield></{prefix}datafield>"
        )
    };
    let fields = [
        field("010", "a", "9780000000002"),
        field("200", "a", title),
        field("210", "c", "Margem"),
        field("995", "f", "000123"),
    ]
    .concat();
    format!(
        "<srw:record><srw:recordData><{prefix}record{attributes}>\
         <{prefix}leader>     nam  22        450 </{prefix}leader>{fields}\
         </{prefix}record></srw:recordData></srw:record>"
    )
}

#[test]
fn unimarc_records_are_drafts_in_each_layout_servers_use() {
    let marcxchange = |version: u8| {
        format!(
            " xmlns:mxc=\"info:lc/xmlns/marcxchange-v{version}\" format=\"UNIMARC\" \
             type=\"Bibliographic\" id=\"exemplo\""
        )
    };
    let records = [
        unimarc_xml("mxc:", &marcxchange(2), "Com MarcXchange 2"),
        unimarc_xml("mxc:", &marcxchange(1), "Com MarcXchange 1"),
        unimarc_xml(
            "",
            " xmlns=\"http://www.loc.gov/MARC21/slim\"",
            "Com o nome de MARCXML",
        ),
        unimarc_xml("", "", "Sem nome de layout"),
        // An authority record is not a book.
        unimarc_xml(
            "mxc:",
            " xmlns:mxc=\"info:lc/xmlns/marcxchange-v2\" type=\"Authority\"",
            "Autoridade",
        ),
    ]
    .concat();
    let body = format!(
        "<srw:searchRetrieveResponse xmlns:srw=\"http://www.loc.gov/zing/srw/\">\
         <srw:numberOfRecords>5</srw:numberOfRecords><srw:records>{records}</srw:records>\
         </srw:searchRetrieveResponse>"
    );
    let asked = sources(
        vec![server("Unimarc", "https://u.example.org/")],
        vec![("https://u.example.org/", ok(body.as_bytes()))],
    );
    let SourceOutcome::Found {
        drafts,
        skipped: 1,
        missing: 0,
        ..
    } = asked.search(&isbn_and_title(), 1).remove(0).outcome
    else {
        panic!("not found");
    };
    let titles: Vec<_> = drafts.iter().map(|d| d.summary.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Com MarcXchange 2",
            "Com MarcXchange 1",
            "Com o nome de MARCXML",
            "Sem nome de layout"
        ]
    );
    for draft in drafts {
        assert_eq!(draft.summary.isbns, ["9780000000002"]);
        assert_eq!(draft.summary.publication.as_deref(), Some("Margem"));
        assert_eq!(draft.original.unwrap().family, "UNIMARC");
    }
}

/// The BIBFRAME fixture of the mapping, as a document of its own.
const BOOK: &str = include_str!("../../elzevir-app/tests/data/bibframe/book.rdf");

/// A response in BIBFRAME: the records as `sent`, in the envelope of the Library of Congress.
fn bibframe_response(sent: &[&str]) -> Vec<u8> {
    let records: Vec<_> = sent
        .iter()
        .map(|sent| {
            format!(
                "<zs:record><zs:recordSchema>bibframe2</zs:recordSchema><zs:recordData>{sent}\
                 </zs:recordData></zs:record>"
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\"?><zs:searchRetrieveResponse \
         xmlns:zs=\"http://www.loc.gov/zing/srw/\"><zs:numberOfRecords>{}</zs:numberOfRecords>\
         <zs:records>{}</zs:records></zs:searchRetrieveResponse>",
        sent.len(),
        records.concat()
    )
    .into_bytes()
}

/// docs/specs/catalog/copy-cataloging.md, items 32 to 33c.
#[test]
fn a_bibframe_answer_is_read_with_its_work_and_its_instance() {
    let (_, book) = BOOK.split_once("?>").unwrap();
    // The same resources with no `rdf:RDF` around them, and the namespaces said further up.
    let (start, inside) = book.split_once("<rdf:RDF").unwrap();
    assert!(start.trim().is_empty());
    let (names, inside) = inside.split_once('>').unwrap();
    let inside = inside.trim_end().strip_suffix("</rdf:RDF>").unwrap();
    let bare = format!("</zs:recordData></zs:record><zs:record{names}><zs:recordData>{inside}");
    let unreadable = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>";
    let body = bibframe_response(&[book, &bare, unreadable]);
    let mut asked = server("Example", "https://sru.example.org/");
    asked.record_schema = "bibframe2".to_owned();
    let sources = sources(vec![asked], vec![("https://sru.example.org/", ok(&body))]);

    let results = sources.search(&isbn_and_title(), 1);

    let SourceOutcome::Found {
        drafts, skipped, ..
    } = &results[0].outcome
    else {
        panic!("the server answered: {results:?}");
    };
    assert_eq!((drafts.len(), *skipped), (2, 1));
    for draft in drafts {
        assert_eq!(draft.summary.title, "O rio das águas claras : romance");
        assert_eq!(draft.summary.isbns, ["9780000000002"]);
        let new = approved(draft).unwrap();
        assert_eq!(new.instance.origin.as_deref(), Some("sru:Example"));
        let original = new.instance.original.unwrap();
        assert_eq!(&*original.family, "BIBFRAME");
        // What is kept can be read again by itself.
        let kept = std::str::from_utf8(&original.bytes).unwrap();
        assert!(kept.contains("O rio das águas claras"));
        assert!(elzevir_app::rdf::read_rdf_xml(&original.bytes).is_ok());
    }
    let (asked, _) = sources.transport().asked.lock().unwrap()[0].clone();
    assert!(asked.contains("recordSchema=bibframe2"), "{asked}");
}
