// SPDX-License-Identifier: GPL-3.0-or-later
//! `elzevir draft-search`: asks the servers in use from the command line, so a
//! library can check its servers before cataloguing (docs/specs/catalog/draft-sources.md,
//! item 23), and the HTTP transport and TCP connections the sources talk through.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use clap::Args;
use elzevir_app::authority_sources::{AuthorityDraft, AuthorityQuery, AuthoritySource};
use elzevir_app::basic_records::{BasicAnswers, BasicIsbn};
use elzevir_app::drafts::{DraftQuery, DraftSource, SourceOutcome, SourceResult, TypedQuery};
use elzevir_app::record_address::{AtAddress, RecordAddress};
use elzevir_app::server_test::{ServerTest, ServerTester, TestStep};
use elzevir_app::source_search::{AskedServer, Listener, SearchEvent, Stop, limit_of};
use elzevir_app::source_servers::{
    ServerEntry, ServerId, ServerPassword, ServerRecords, ServerState, is_public,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::SubjectKind;
use elzevir_sources::{
    Dialer, DraftServer, DraftSources, HttpAnswer, KeptAnswers, MAX_RESPONSE_BYTES, MAX_TIMEOUT,
    Pace, Transport, TransportError, WebLatestList, test_server,
};

use elzevir_store::ElzevirStore;
use elzevir_web::AppState;
use jiff::Timestamp;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::config;
use crate::http_client::{agent, any_agent};
use crate::logging::{self, Event};
use crate::source_directory::{self, Directory};
use crate::stoppable::{Connection, agent_until, remaining};

/// `elzevir draft-search`.
#[derive(Args)]
pub(crate) struct DraftSearchArgs {
    /// Institution data directory, whose list of servers is asked.
    #[arg(long)]
    data_dir: PathBuf,
    /// ISBN.
    #[arg(long, default_value = "")]
    isbn: String,
    /// ISSN.
    #[arg(long, default_value = "")]
    issn: String,
    /// Title words.
    #[arg(long, default_value = "")]
    title: String,
    /// Author words.
    #[arg(long, default_value = "")]
    author: String,
    /// Words in any field.
    #[arg(long, default_value = "")]
    any: String,
    /// Year of publication.
    #[arg(long, default_value = "")]
    year: String,
    /// Subject words.
    #[arg(long, default_value = "")]
    subject: String,
    /// Library of Congress call number.
    #[arg(long, default_value = "")]
    lc_call_number: String,
    /// Dewey number.
    #[arg(long, default_value = "")]
    dewey: String,
    /// Number of the record at the other library.
    #[arg(long, default_value = "")]
    control_number: String,
    /// Any standard number, such as an ISBN, an ISSN or a publisher's number.
    #[arg(long, default_value = "")]
    standard_identifier: String,
    /// Page of 20 records, from 1.
    #[arg(long, default_value_t = 1)]
    page: u32,
}

/// The servers in use of the library's list that answer with `records`: from the
/// database, or from `elzevir.toml` until its servers enter the list (item 23).
fn listed(data_dir: &Path, records: ServerRecords) -> Result<Vec<(ServerId, DraftServer)>, String> {
    let list = elzevir_store::source_servers_at(&data_dir.join("elzevir.db"))
        .map_err(|e| e.to_string())?;
    let servers = if let Some(servers) = list {
        let servers = source_directory::settled(data_dir, servers);
        source_directory::asked(data_dir, &servers, &BTreeMap::new(), records)
    } else {
        config::load(data_dir)?
            .draft_sources
            .iter()
            .filter(|entry| {
                entry.records == records
                    && entry.state == ServerState::InUse
                    && entry.can_be_asked()
            })
            .zip(1..)
            .map(|(entry, place)| (ServerId(place), DraftServer::new(entry, None)))
            .collect()
    };
    if servers.is_empty() {
        let kind = match records {
            ServerRecords::Bibliographic => "draft",
            ServerRecords::Authority => "authority",
        };
        return Err(format!("no {kind} source is in use in the library's list"));
    }
    Ok(servers)
}

/// Asks every enabled server and prints what each one answered.
pub(crate) fn run(args: &DraftSearchArgs) -> Result<(), String> {
    let query = DraftQuery::new(&TypedQuery {
        isbn: &args.isbn,
        issn: &args.issn,
        title: &args.title,
        author: &args.author,
        any: &args.any,
        year: &args.year,
        subject: &args.subject,
        lc_call_number: &args.lc_call_number,
        dewey: &args.dewey,
        control_number: &args.control_number,
        standard_identifier: &args.standard_identifier,
    })
    .map_err(|e| e.to_string())?;
    let servers = listed(&args.data_dir, ServerRecords::Bibliographic)?;
    let sources = DraftSources::new(servers, HttpTransport::new()?, TcpDialer::default());
    for result in sources.search(&query, args.page) {
        match result.outcome {
            SourceOutcome::Found {
                total,
                drafts,
                skipped,
                missing,
                // The command line keeps no answers.
                kept: _,
                loosened,
            } => {
                println!("{}: {total} found", result.source);
                for field in loosened {
                    println!("  looked for in any field: {}", field.name());
                }
                for draft in drafts {
                    let summary = draft.summary;
                    let parts: Vec<&str> = [
                        summary.author.as_deref(),
                        summary.edition.as_deref(),
                        summary.publication.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
                    if parts.is_empty() {
                        println!("  {}", summary.title);
                    } else {
                        println!("  {} | {}", summary.title, parts.join(" | "));
                    }
                    if !summary.isbns.is_empty() {
                        println!("    ISBN {}", summary.isbns.join(", "));
                    }
                }
                if skipped > 0 {
                    println!("  not readable: {skipped}");
                }
                if missing > 0 {
                    println!("  not sent by the server: {missing}");
                }
            }
            SourceOutcome::NoResponse(why) => println!("{}: no response: {why}", result.source),
            SourceOutcome::Refused(message) => {
                println!("{}: refused: {message}", result.source);
            }
        }
    }
    Ok(())
}

/// `elzevir authority-search` (fontes-de-autoridade.md, item 15).
#[derive(Args)]
pub(crate) struct AuthoritySearchArgs {
    /// Institution data directory, whose list of servers is asked.
    #[arg(long)]
    data_dir: PathBuf,
    /// The name or heading searched.
    #[arg(long)]
    name: String,
    /// person, family, organization, meeting, title, topic, place, genre-form or period.
    #[arg(long)]
    class: String,
    /// Page of 20 records, from 1.
    #[arg(long, default_value_t = 1)]
    page: u32,
}

/// The classes of the authority panel by their command-line names.
const CLASSES: [(&str, SubjectKind); 9] = [
    ("person", SubjectKind::Person),
    ("family", SubjectKind::Family),
    ("organization", SubjectKind::Organization),
    ("meeting", SubjectKind::Meeting),
    ("title", SubjectKind::Title),
    ("topic", SubjectKind::Topic),
    ("place", SubjectKind::Place),
    ("genre-form", SubjectKind::GenreForm),
    ("period", SubjectKind::Temporal),
];

/// Asks every enabled authority server and prints what each one answered.
pub(crate) fn run_authorities(args: &AuthoritySearchArgs) -> Result<(), String> {
    let kind = CLASSES
        .iter()
        .find(|(name, _)| *name == args.class)
        .map(|(_, kind)| *kind)
        .ok_or_else(|| format!("unknown class {}", args.class))?;
    let query = AuthorityQuery::new(&args.name, kind).map_err(|e| e.to_string())?;
    let servers = listed(&args.data_dir, ServerRecords::Authority)?;
    let sources = DraftSources::new(servers, HttpTransport::new()?, TcpDialer::default());
    for result in sources.search_authorities(&query, args.page) {
        match result.outcome {
            SourceOutcome::Found {
                total,
                drafts,
                skipped,
                missing,
                // The command line keeps no answers.
                kept: _,
                loosened,
            } => {
                println!("{}: {total} found", result.source);
                for field in loosened {
                    println!("  looked for in any field: {}", field.name());
                }
                for draft in drafts {
                    let heading = draft.heading;
                    let class = CLASSES
                        .iter()
                        .find(|(_, kind)| *kind == heading.kind)
                        .map_or("", |(name, _)| name);
                    match heading.identifier {
                        Some(identifier) => {
                            println!("  {} | {class} | {identifier}", heading.heading);
                        }
                        None => println!("  {} | {class}", heading.heading),
                    }
                    if !heading.variants.is_empty() {
                        println!("    see from: {}", heading.variants.join("; "));
                    }
                }
                if skipped > 0 {
                    println!("  not readable: {skipped}");
                }
                if missing > 0 {
                    println!("  not sent by the server: {missing}");
                }
            }
            SourceOutcome::NoResponse(why) => println!("{}: no response: {why}", result.source),
            SourceOutcome::Refused(message) => {
                println!("{}: refused: {message}", result.source);
            }
        }
    }
    Ok(())
}

/// Plain GETs with the system's certificates; SRU servers may still be plain `http`.
pub(crate) struct HttpTransport {
    /// Connects to any address, for the servers of the library's own network.
    agent: ureq::Agent,
    /// Connects only to public addresses.
    public: ureq::Agent,
}

impl HttpTransport {
    /// The transport, or why TLS cannot be set up.
    pub(crate) fn new() -> Result<Self, String> {
        Ok(Self::of(agent(0, MAX_TIMEOUT, false)?.config()))
    }

    /// The transport of the screens, which are there also when TLS cannot be set up.
    fn for_screens() -> Self {
        Self::of(any_agent(0, MAX_TIMEOUT, false).config())
    }

    /// One that nothing stops, with agents of `config`.
    fn of(config: &ureq::config::Config) -> Self {
        Self {
            agent: ureq::Agent::new_with_config(config.clone()),
            public: public_agent(config.clone()),
        }
    }

    /// One like it for a single search, whose connections end with `stop`
    /// (docs/specs/catalog/copy-cataloging.md, item 15a).
    fn for_search(&self, stop: &Stop) -> Self {
        Self {
            agent: agent_until(stop, &self.agent, DefaultResolver::default()),
            public: agent_until(stop, &self.public, PublicOnly::default()),
        }
    }
}

impl HttpTransport {
    /// Fetches `url`, following what it leads to at most [`MAX_REDIRECTS`] times.
    fn follow(
        &self,
        url: &str,
        asked: Headers<'_>,
        own_network: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        let agent = if own_network {
            &self.agent
        } else {
            &self.public
        };
        let started = Instant::now();
        let mut at = url.to_owned();
        // Whether every step so far was for good.
        let mut for_good = true;
        for _ in 0..=MAX_REDIRECTS {
            let left = timeout.saturating_sub(started.elapsed());
            let allowed = Headers {
                authorization: asked.authorization.filter(|_| keeps_login(url, &at)),
                ..asked
            };
            // Behind a proxy no name is looked up here, but an address written as one is.
            if !own_network && is_inside(&at) {
                return Err(TransportError::NotPublic);
            }
            let mut answer = get_one(agent, &at, allowed, left)?;
            let Some(next) = answer.leads_to.take() else {
                answer.read.moved_to = (for_good && at != url).then_some(at);
                return Ok(answer.read);
            };
            for_good &= matches!(answer.read.status, 301 | 308);
            at = next;
        }
        Err(TransportError::NoResponse)
    }
}

impl Transport for HttpTransport {
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        own_network: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        let asked = Headers {
            authorization,
            accept: None,
        };
        self.follow(url, asked, own_network, timeout)
    }

    fn get_as(
        &self,
        url: &str,
        accept: &str,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        let asked = Headers {
            authorization: None,
            accept: Some(accept),
        };
        self.follow(url, asked, false, timeout)
    }

    fn direct(&self) -> bool {
        self.agent.config().proxy().is_none()
    }
}

/// What a request says besides its address.
#[derive(Clone, Copy)]
struct Headers<'a> {
    /// The login, never sent to another host.
    authorization: Option<&'a str>,
    /// The forms of answer it takes, when it takes only some.
    accept: Option<&'a str>,
}

/// Most times one request follows a server that says the answer is elsewhere.
const MAX_REDIRECTS: u8 = 3;

/// The answer of one address.
struct Answered {
    read: HttpAnswer,
    /// Where it says that the answer is.
    leads_to: Option<String>,
}

/// Whether a login sent to `first` may go to `next`: the same host, and never out of `https`.
fn keeps_login(first: &str, next: &str) -> bool {
    let read = |url: &str| url::Url::parse(url).ok();
    match (read(first), read(next)) {
        (Some(first), Some(next)) => {
            let same_port = first.port_or_known_default() == next.port_or_known_default();
            let secured = first.scheme() == "http" && next.scheme() == "https";
            first.host() == next.host()
                && (secured || (same_port && first.scheme() == next.scheme()))
        }
        _ => false,
    }
}

/// An agent of `config` that connects only to public addresses
/// (docs/specs/catalog/copy-cataloging.md, item 22).
pub(crate) fn public_agent(config: ureq::config::Config) -> ureq::Agent {
    ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly::default())
}

/// Looks up a name and keeps its public addresses, so that the address checked is the one
/// connected to, on every redirection too.
#[derive(Debug, Default)]
struct PublicOnly(DefaultResolver);

/// A name whose addresses are all inside a private network.
#[derive(Debug, thiserror::Error)]
#[error("the address is inside a private network")]
pub(crate) struct NotPublic;

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        // The proxy of the library is its own, and usually inside its network.
        if config.proxy().is_some_and(|proxy| proxy.uri() == uri) {
            return Ok(found);
        }
        let mut public = self.empty();
        for address in found.iter().filter(|address| is_public(address.ip())) {
            public.push(*address);
        }
        if public.is_empty() {
            return Err(io::Error::other(NotPublic).into());
        }
        Ok(public)
    }
}

/// Whether the host of `url` is written as an address that is not public.
pub(crate) fn is_inside(url: &str) -> bool {
    let host = url::Url::parse(url).ok();
    match host.as_ref().and_then(url::Url::host) {
        Some(url::Host::Ipv4(address)) => !is_public(address.into()),
        Some(url::Host::Ipv6(address)) => !is_public(address.into()),
        Some(url::Host::Domain(_)) | None => false,
    }
}

/// Whether `error` was caused by an `E`.
pub(crate) fn is_cause<E: std::error::Error + 'static>(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(<dyn std::error::Error + Send + Sync>::is::<E>)
}

/// Asks one address, following nothing.
fn get_one(
    agent: &ureq::Agent,
    url: &str,
    asked: Headers<'_>,
    timeout: Duration,
) -> Result<Answered, TransportError> {
    let within = |step| limit_of(step, url.starts_with("https://"), timeout);
    let mut request = agent.get(url);
    if let Some(authorization) = asked.authorization {
        request = request.header("Authorization", authorization);
    }
    if let Some(accept) = asked.accept {
        // A site that is no server of the list is told which program asks.
        let name = concat!("Elzevir/", env!("CARGO_PKG_VERSION"));
        request = request.header("Accept", accept).header("User-Agent", name);
    }
    let mut response = request
        .config()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(timeout))
        .timeout_resolve(Some(within(TestStep::Name)))
        .timeout_connect(Some(within(TestStep::Connection)))
        .build()
        .call()
        .map_err(|error| unanswered(&error))?;
    let status = response.status().as_u16();
    let leads_to = matches!(status, 301 | 302 | 303 | 307 | 308)
        .then(|| response.headers().get("location")?.to_str().ok())
        .flatten()
        .and_then(|next| Some(url::Url::parse(url).ok()?.join(next).ok()?.into()));
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| retry_after(value.to_str().ok()?, Timestamp::now()));
    let body = response
        .body_mut()
        .with_config()
        .limit(u64::try_from(MAX_RESPONSE_BYTES).unwrap_or(u64::MAX))
        .read_to_vec()
        .map_err(|error| unanswered(&error))?;
    Ok(Answered {
        read: HttpAnswer {
            status,
            body,
            retry_after,
            moved_to: None,
        },
        leads_to,
    })
}

/// The wait a `Retry-After` of `value` asks for at `now`: seconds, or the date it ends.
fn retry_after(value: &str, now: Timestamp) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let until = jiff::fmt::rfc2822::parse(value).ok()?.timestamp();
    Some(Duration::try_from(until.duration_since(now)).unwrap_or(Duration::ZERO))
}

/// Why a request got nothing, in the port's terms.
fn unanswered(error: &ureq::Error) -> TransportError {
    match error {
        ureq::Error::BodyExceedsLimit(_) => TransportError::TooLarge,
        ureq::Error::Timeout(limit) => TransportError::TimedOut {
            step: match limit {
                ureq::Timeout::Resolve => TestStep::Name,
                ureq::Timeout::Connect => TestStep::Connection,
                _ => TestStep::Search,
            },
        },
        ureq::Error::HostNotFound => TransportError::UnknownName,
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => {
            TransportError::Insecure
        }
        ureq::Error::Io(error) => match error.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => TransportError::TimedOut {
                step: TestStep::Search,
            },
            io::ErrorKind::ConnectionRefused => TransportError::NotListening,
            _ if is_cause::<NotPublic>(error) => TransportError::NotPublic,
            // The TLS library reports a certificate it refuses as the cause of an I/O error.
            _ if is_cause::<rustls::Error>(error) => TransportError::Insecure,
            _ => TransportError::NoResponse,
        },
        _ => TransportError::NoResponse,
    }
}

/// Plain TCP connections to Z39.50 servers, without TLS (cliente-z3950.md, item 24).
/// Its connections end when the search they serve stops.
#[derive(Default)]
pub(crate) struct TcpDialer {
    stop: Stop,
}

/// The test of one server from the screen (docs/specs/catalog/copy-cataloging.md, item 5).
pub(crate) struct Tester {
    transport: HttpTransport,
    /// The data folder, where the passwords are.
    folder: PathBuf,
}

impl Tester {
    /// The tester, or why TLS cannot be set up.
    pub(crate) fn new(folder: &Path) -> Result<Self, String> {
        Ok(Self {
            transport: HttpTransport::new()?,
            folder: folder.to_owned(),
        })
    }
}

impl ServerTester for Tester {
    fn test(
        &self,
        server: &ServerEntry,
        word: &str,
        password: Option<&ServerPassword>,
    ) -> ServerTest {
        let password = password
            .cloned()
            .or_else(|| source_directory::password(&self.folder, server));
        test_server(
            &self.transport,
            &TcpDialer::default(),
            server,
            word,
            password,
        )
    }
}

/// A TCP connection whose every read and write must end before the conversation's
/// deadline.
pub(crate) struct DeadlineStream {
    connection: Connection,
    deadline: Instant,
}

/// What `lookup` finds, or a time-out error at `deadline`. The system's name lookup takes no
/// time limit of its own, so it runs apart; one that outlives the wait ends by itself, when
/// the system gives up.
fn addresses(
    deadline: Instant,
    lookup: impl FnOnce() -> io::Result<Vec<SocketAddr>> + Send + 'static,
) -> io::Result<Vec<SocketAddr>> {
    let (found, wait) = mpsc::channel();
    std::thread::Builder::new()
        .name("z3950-name".to_owned())
        // Nobody waits for an answer after the deadline.
        .spawn(move || found.send(lookup()).ok())?;
    wait.recv_timeout(remaining(deadline)?)
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

impl Dialer for TcpDialer {
    type Stream = DeadlineStream;

    fn resolve(&self, host: &str, port: u16, deadline: Instant) -> io::Result<Vec<SocketAddr>> {
        let name = host.to_owned();
        addresses(deadline, move || {
            Ok((name.as_str(), port).to_socket_addrs()?.collect())
        })
    }

    fn connect(
        &self,
        addresses: &[SocketAddr],
        by: Instant,
        deadline: Instant,
    ) -> io::Result<DeadlineStream> {
        Ok(DeadlineStream {
            connection: Connection::open(addresses, by, &self.stop)?,
            deadline,
        })
    }
}

impl Read for DeadlineStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.connection.read(buffer, Some(self.deadline))
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.connection.write(bytes, Some(self.deadline))
    }

    fn flush(&mut self) -> io::Result<()> {
        // Nothing is kept back here.
        Ok(())
    }
}

/// The sources the staff screen asks, each answer logged with the source's position,
/// outcome and time, never the query (docs/specs/catalog/capture-station.md, item 15,
/// and fontes-de-autoridade.md, item 24).
struct LoggedSources {
    list: Arc<Directory>,
    staff: StaffId,
    records: ServerRecords,
    transport: Arc<HttpTransport>,
    pace: Arc<Pace>,
    kept: Arc<KeptAnswers>,
    instance: Arc<str>,
}

/// The line of the log for a server's position, its outcome and its time in milliseconds.
type Logged = fn(u64, &'static str, u64) -> Event;

const DRAFT: Logged = |position, outcome, millis| Event::DraftSourceAnswered {
    position,
    outcome,
    millis,
};
const AUTHORITY: Logged = |position, outcome, millis| Event::AuthoritySourceAnswered {
    position,
    outcome,
    millis,
};

/// The sources of each operator, over one transport.
struct OperatorSources {
    list: Arc<Directory>,
    transport: Arc<HttpTransport>,
    pace: Arc<Pace>,
    kept: Arc<KeptAnswers>,
    instance: Arc<str>,
}

/// Connects the screens to the servers of `list`: the searches of each operator, the screen
/// that keeps the list and its test.
pub(crate) fn connect(
    state: AppState,
    store: &Arc<ElzevirStore>,
    list: &Arc<Directory>,
    instance: &str,
) -> AppState {
    let sources = Arc::new(OperatorSources::new(Arc::clone(list), instance));
    let of_authorities = Arc::clone(&sources);
    let tester = Tester {
        transport: HttpTransport::for_screens(),
        folder: list.folder().to_owned(),
    };
    state
        .with_draft_sources_of(move |staff| sources.of(staff, ServerRecords::Bibliographic))
        .with_authority_sources_of(move |staff| of_authorities.of(staff, ServerRecords::Authority))
        .with_source_servers(Arc::clone(list) as _)
        .with_server_discovery(Arc::clone(store) as _)
        .with_latest_servers(Arc::new(WebLatestList(HttpTransport::for_screens())))
        .with_server_tester(Arc::new(tester))
}

impl OperatorSources {
    /// The servers of `list`, logged under the server's `instance`.
    pub(crate) fn new(list: Arc<Directory>, instance: &str) -> Self {
        Self {
            list,
            transport: Arc::new(HttpTransport::for_screens()),
            pace: Arc::default(),
            kept: Arc::default(),
            instance: instance.into(),
        }
    }

    /// The servers that answer with `records` and that `staff` asks.
    pub(crate) fn of(&self, staff: StaffId, records: ServerRecords) -> Arc<LoggedSources> {
        Arc::new(LoggedSources {
            list: Arc::clone(&self.list),
            staff,
            records,
            transport: Arc::clone(&self.transport),
            pace: Arc::clone(&self.pace),
            kept: Arc::clone(&self.kept),
            instance: Arc::clone(&self.instance),
        })
    }
}

impl LoggedSources {
    /// The servers the operator asks now.
    fn now(&self) -> DraftSources<&HttpTransport, TcpDialer> {
        let servers = self.list.asked(self.staff, self.records);
        DraftSources::new(servers, &*self.transport, TcpDialer::default())
            .watched_by(Arc::clone(&self.list) as _)
            .paced_by(Arc::clone(&self.pace))
            .keeping(Arc::clone(&self.kept))
    }

    /// The same servers for a search that `stop` may end, each connection its own.
    fn until(&self, stop: &Stop) -> DraftSources<HttpTransport, TcpDialer> {
        let servers = self.list.asked(self.staff, self.records);
        let dialer = TcpDialer { stop: stop.clone() };
        DraftSources::new(servers, self.transport.for_search(stop), dialer)
            .watched_by(Arc::clone(&self.list) as _)
            .paced_by(Arc::clone(&self.pace))
            .keeping(Arc::clone(&self.kept))
    }

    /// Tells `hear` what `search` says, each answer logged as `event` on its way.
    fn overheard<R>(
        &self,
        hear: &Listener<'_, R>,
        event: Logged,
        search: impl FnOnce(&Listener<'_, R>),
    ) {
        // Where each server is in the order, and when its turn came.
        let turns = Mutex::new(Vec::<(ServerId, Instant)>::new());
        // Each change is one step, so a panic leaves the list whole.
        let turns = || turns.lock().unwrap_or_else(PoisonError::into_inner);
        search(&|said| {
            match &said {
                SearchEvent::Asking(servers) => {
                    turns().extend(servers.iter().map(|server| (server.id, Instant::now())));
                }
                SearchEvent::Started(server) => {
                    if let Some(turn) = turns().iter_mut().find(|(id, _)| id == server) {
                        turn.1 = Instant::now();
                    }
                }
                SearchEvent::Answered { server, outcome } => {
                    let mut turns = turns().clone().into_iter().enumerate();
                    if let Some((index, (_, started))) = turns.find(|(_, (id, _))| id == server) {
                        self.log(index, outcome, started, event);
                    }
                }
            }
            hear(said);
        });
    }

    /// Logs the answer of source `index`, asked at `started`, as `event`.
    fn log<R>(&self, index: usize, outcome: &SourceOutcome<R>, started: Instant, event: Logged) {
        let position = u64::try_from(index).map_or(u64::MAX, |index| index.saturating_add(1));
        let outcome = match outcome {
            SourceOutcome::Found { kept: Some(_), .. } => "kept",
            SourceOutcome::Found { kept: None, .. } => "found",
            SourceOutcome::NoResponse(_) => "no_response",
            SourceOutcome::Refused(_) => "refused",
        };
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        logging::emit(&self.instance, event(position, outcome, millis));
    }
}

impl LoggedSources {
    /// Logs what an address outside the list of servers answered, as position 0.
    fn log_address(&self, answer: &AtAddress, started: Instant) {
        let outcome = match answer {
            AtAddress::Found(_) => "found",
            AtAddress::NoResponse(_) => "no_response",
            AtAddress::Status(_) | AtAddress::NoRecord => "refused",
        };
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        logging::emit(&self.instance, DRAFT(0, outcome, millis));
    }
}

impl DraftSource for LoggedSources {
    fn sources(&self) -> Vec<AskedServer> {
        self.now().sources()
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        let (sources, started) = (self.now(), Instant::now());
        let index = sources.sources().iter().position(|one| one.id == server)?;
        let result = sources.search_one(server, query, page)?;
        self.log(index, &result.outcome, started, DRAFT);
        Some(result)
    }

    fn search_again(
        &self,
        server: ServerId,
        query: &DraftQuery,
        page: u32,
    ) -> Option<SourceResult> {
        let (sources, started) = (self.now(), Instant::now());
        let index = sources.sources().iter().position(|one| one.id == server)?;
        let result = sources.search_again(server, query, page)?;
        self.log(index, &result.outcome, started, DRAFT);
        Some(result)
    }

    fn search_each(&self, query: &DraftQuery, page: u32, stop: &Stop, hear: &Listener<'_>) {
        self.overheard(hear, DRAFT, |hear| {
            self.until(stop).search_each(query, page, stop, hear);
        });
    }

    fn record_at(&self, address: &RecordAddress) -> Option<AtAddress> {
        let started = Instant::now();
        let read = DraftSource::record_at(&self.now(), address)?;
        self.log_address(&read, started);
        Some(read)
    }

    fn basic_records(&self, isbn: &BasicIsbn) -> BasicAnswers {
        let started = Instant::now();
        let answers = self.now().basic_records(isbn);
        if let Some((_, last)) = answers.last() {
            self.log_address(last, started);
        }
        answers
    }
}

impl AuthoritySource for LoggedSources {
    fn authority_sources(&self) -> Vec<AskedServer> {
        self.now().authority_sources()
    }

    fn search_one_authority(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        let (sources, started) = (self.now(), Instant::now());
        let servers = sources.authority_sources();
        let index = servers.iter().position(|one| one.id == server)?;
        let result = sources.search_one_authority(server, query, page)?;
        self.log(index, &result.outcome, started, AUTHORITY);
        Some(result)
    }

    fn search_authority_again(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        let (sources, started) = (self.now(), Instant::now());
        let servers = sources.authority_sources();
        let index = servers.iter().position(|one| one.id == server)?;
        let result = sources.search_authority_again(server, query, page)?;
        self.log(index, &result.outcome, started, AUTHORITY);
        Some(result)
    }

    fn search_each_authority(
        &self,
        query: &AuthorityQuery,
        page: u32,
        stop: &Stop,
        hear: &Listener<'_, AuthorityDraft>,
    ) {
        self.overheard(hear, AUTHORITY, |hear| {
            self.until(stop)
                .search_each_authority(query, page, stop, hear);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpStream;

    use super::*;

    /// docs/specs/catalog/copy-cataloging.md, item 18.
    #[test]
    fn a_server_says_how_long_to_wait_in_seconds_or_by_a_date() {
        let now: Timestamp = "2026-12-23T12:00:00Z".parse().unwrap();
        for (value, expected) in [
            ("120", Some(120)),
            (" 0 ", Some(0)),
            ("Wed, 23 Dec 2026 12:10:00 GMT", Some(600)),
            ("Tue, 22 Dec 2026 12:10:00 GMT", Some(0)),
            ("soon", None),
            ("-5", None),
        ] {
            let wait = retry_after(value, now).map(|wait| wait.as_secs());
            assert_eq!(wait, expected, "{value}");
        }
    }

    #[test]
    fn a_name_lookup_that_hangs_ends_at_the_deadline() {
        let (release, held) = mpsc::channel::<()>();
        let started = Instant::now();
        let answer = addresses(started + Duration::from_millis(50), move || {
            // Hangs until the test lets it go.
            held.recv().ok();
            Ok(Vec::new())
        });
        assert_eq!(answer.unwrap_err().kind(), io::ErrorKind::TimedOut);
        drop(release);

        let found = SocketAddr::from(([192, 0, 2, 1], 210));
        let later = Instant::now() + Duration::from_mins(1);
        assert_eq!(addresses(later, move || Ok(vec![found])).unwrap(), [found]);
        let failed = addresses(later, || Err(io::ErrorKind::NotFound.into()));
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    /// A server that answers each request, in order, with one of `answers`, and says what
    /// each one asked.
    fn answering(answers: Vec<String>) -> (SocketAddr, mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (heard, requests) = mpsc::channel();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                heard.send(served(&mut stream, &answer)).unwrap();
            }
        });
        (address, requests)
    }

    /// Reads one request of `stream` and answers it.
    fn served(stream: &mut TcpStream, answer: &str) -> String {
        let mut request = Vec::new();
        let mut part = [0_u8; 1024];
        while !request.ends_with(b"\r\n\r\n") {
            let read = stream.read(&mut part).unwrap();
            assert_ne!(read, 0, "the connection closed before a whole request");
            request.extend(part.iter().take(read));
        }
        stream.write_all(answer.as_bytes()).unwrap();
        String::from_utf8(request).unwrap()
    }

    /// A transport that goes through no proxy, whatever this computer has.
    fn direct() -> HttpTransport {
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .build();
        HttpTransport::of(&config)
    }

    /// docs/specs/catalog/copy-cataloging.md, items 22 and 22c.
    #[test]
    fn a_server_without_the_exception_leads_to_no_private_address() {
        let limit = Duration::from_secs(20);
        let found = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nrows";
        let (inside, asked) = answering(vec![found.to_owned()]);
        let port = inside.port();
        // A name, an address, and an address written so as not to look like one.
        for host in ["localhost", "127.0.0.1", "127.1", "2130706433"] {
            let answer = direct().get(&format!("http://{host}:{port}/a"), None, false, limit);
            assert_eq!(answer, Err(TransportError::NotPublic), "{host}");
        }
        assert!(asked.try_recv().is_err(), "nothing was asked");
        let url = format!("http://localhost:{port}/a");
        assert_eq!(direct().get(&url, None, true, limit).unwrap().status, 200);
        assert!(asked.recv_timeout(limit).unwrap().starts_with("GET /a "));

        // The library's proxy is on its network: what is public goes through it, and what
        // it says that the answer is inside is not followed.
        let inwards = format!(
            "HTTP/1.1 301 X\r\nLocation: http://127.0.0.1:{port}/a\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = listener.local_addr().unwrap();
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let opened = served(&mut stream, "HTTP/1.1 200 OK\r\n\r\n");
            (opened, served(&mut stream, &inwards))
        });
        let config = ureq::Agent::config_builder()
            .proxy(Some(ureq::Proxy::new(&format!("http://{proxy}")).unwrap()))
            .http_status_as_error(false)
            .build();
        let behind = HttpTransport::of(&config);
        let answer = behind.get_as("http://sru.example.org/cat", "text/turtle", limit);
        assert_eq!(answer, Err(TransportError::NotPublic));
        let (opened, request) = asked.join().unwrap();
        assert!(
            opened.starts_with("CONNECT sru.example.org:80 "),
            "{opened}"
        );
        assert!(request.starts_with("GET /cat "), "{request}");
        assert!(request.contains("accept: text/turtle\r\n"), "{request}");
    }

    /// docs/specs/catalog/copy-cataloging.md, item 19a.
    #[test]
    fn a_move_for_good_is_told_and_no_login_goes_to_another_server() {
        let leads = |status, place: &str| {
            format!(
                "HTTP/1.1 {status} X\r\nLocation: {place}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        };
        let found =
            || "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nrows".to_owned();
        let direct = direct();
        let get = |address: SocketAddr| {
            let url = format!("http://{address}/old?q=1");
            direct.get(&url, Some("Basic c2VjcmV0"), true, Duration::from_secs(20))
        };
        let has_login = |request: &str| request.to_lowercase().contains("authorization: basic");

        // Within the server the login goes along; to another one it does not.
        let (new, asked_new) = answering(vec![found()]);
        let there = format!("http://{new}/new?q=1");
        let (old, asked_old) = answering(vec![leads(301, "/middle?q=1"), leads(308, &there)]);
        let answer = get(old).unwrap();
        assert_eq!((answer.status, &answer.body[..]), (200, &b"rows"[..]));
        assert_eq!(answer.moved_to, Some(there));
        let requests: Vec<String> = asked_old.iter().chain(asked_new.iter()).collect();
        let starts = ["GET /old?q=1 ", "GET /middle?q=1 ", "GET /new?q=1 "];
        for (request, start) in requests.iter().zip(starts) {
            assert!(request.starts_with(start), "{request}");
        }
        let logins: Vec<bool> = requests.iter().map(|request| has_login(request)).collect();
        assert_eq!(logins, [true, true, false]);

        for (first, next, expected) in [
            ("http://a.example/x", "https://a.example/x", true),
            ("https://a.example/x", "http://a.example/x", false),
            ("https://a.example/x", "https://a.example:8443/x", false),
            ("https://a.example/x", "https://b.example/x", false),
        ] {
            assert_eq!(keeps_login(first, next), expected, "{first} {next}");
        }

        // One step that is not for good suggests nothing, and nobody is followed for ever.
        let (old, _asked) = answering(vec![leads(301, "/a"), leads(302, "/b"), found()]);
        assert_eq!(get(old).unwrap().moved_to, None);
        let (old, _asked) = answering(vec![leads(301, "/round"); 4]);
        assert!(get(old).is_err());
    }

    /// docs/specs/catalog/copy-cataloging.md, item 15a.
    #[test]
    fn a_stopped_search_closes_its_connections() {
        use std::net::TcpListener;

        use elzevir_app::source_servers::{
            ServerAccess, ServerLogin, SruAccess, SruVersion, Z3950Access,
        };

        // Two servers that take the connection and never answer.
        let (accepted, connections) = mpsc::channel();
        let silent = || {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let accepted = accepted.clone();
            std::thread::spawn(move || accepted.send(listener.accept().unwrap().0).unwrap());
            address
        };
        let entry = |name: &str, access| ServerEntry {
            name: name.to_owned(),
            records: ServerRecords::Bibliographic,
            access,
            timeout_seconds: 60,
            country: None,
            state: ServerState::InUse,
            login: ServerLogin::default(),
            own_network: true,
        };
        let z3950 = silent();
        let entries = [
            entry(
                "Z",
                ServerAccess::Z3950(Z3950Access {
                    host: z3950.ip().to_string(),
                    port: z3950.port(),
                    databases: vec!["books".to_owned()],
                    syntax: elzevir_sources::RecordSyntax::Usmarc,
                    charset: elzevir_sources::RecordCharset::Auto,
                    query: elzevir_app::source_servers::QuerySettings::default(),
                }),
            ),
            entry(
                "S",
                ServerAccess::Sru(SruAccess {
                    url: format!("http://localhost:{}/sru", silent().port()),
                    version: SruVersion::V1_2,
                    record_schema: "marcxml".to_owned(),
                    fields: BTreeMap::new(),
                }),
            ),
        ];
        let stop = Stop::default();
        let servers = entries
            .iter()
            .zip(1..)
            .map(|(entry, id)| (ServerId(id), DraftServer::new(entry, None)))
            .collect();
        let sources = DraftSources::new(
            servers,
            direct().for_search(&stop),
            TcpDialer { stop: stop.clone() },
        );
        let query = DraftQuery::new(&TypedQuery {
            title: "rio",
            ..TypedQuery::default()
        })
        .unwrap();

        let limit = Duration::from_secs(20);
        std::thread::scope(|scope| {
            let search = scope.spawn(|| {
                let answers = Mutex::new(0);
                sources.search_each(&query, 1, &stop, &|event| {
                    if matches!(event, SearchEvent::Answered { .. }) {
                        *answers.lock().unwrap() += 1;
                    }
                });
                answers.into_inner().unwrap()
            });
            let mut open: Vec<_> = (0..2)
                .map(|_| connections.recv_timeout(limit).unwrap())
                .collect();
            let stopped = Instant::now();
            stop.stop();
            for connection in &mut open {
                // Whatever was asked, then the end: a read that times out would be an error.
                connection.set_read_timeout(Some(limit)).unwrap();
                connection.read_to_end(&mut Vec::new()).unwrap();
            }
            assert_eq!(search.join().unwrap(), 0, "a stopped server gave no answer");
            assert!(stopped.elapsed() < limit, "and the search waited for none");
        });
    }
}
