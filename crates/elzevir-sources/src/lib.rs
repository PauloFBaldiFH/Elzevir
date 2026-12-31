// SPDX-License-Identifier: GPL-3.0-or-later
//! Draft sources at the edge: the SRU and Z39.50 clients behind the application's
//! [`DraftSource`] port (docs/specs/catalog/draft-sources.md and cliente-z3950.md).
//! The HTTP transport and the TCP connection are ports of their own, so this crate holds
//! the protocols and nothing that talks to the network; the binary gives it the clients.

mod address;
pub mod ber;
mod cql;
mod credentials;
mod directory;
pub mod iso18626;
mod job;
mod kept;
mod last_resort;
mod latest_list;
mod manner;
mod oai;
mod response;
mod server_test;
pub mod z3950;
mod z3950_client;
pub mod z3950_server;

use std::borrow::Cow;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use elzevir_app::authority_sources::{AuthorityDraft, AuthorityQuery, AuthoritySource};
use elzevir_app::basic_records::{BasicAnswers, BasicIsbn};
use elzevir_app::drafts::{
    DRAFTS_PER_PAGE, Draft, DraftField, DraftQuery, DraftSource, MAX_DRAFT_PAGE, ReceivedRecord,
    SourceOutcome, SourceResult,
};
use elzevir_app::record_address::{AtAddress, RecordAddress};
use elzevir_app::server_test::TestStep;
use elzevir_app::source_health::{Asked, Sign, Watch};
use elzevir_app::source_search::{AskedServer, Listener, NoAnswer, SearchEvent, Stop, limit_of};
use elzevir_app::source_servers::{
    DEFAULT_TIMEOUT_SECONDS, MAX_ADDRESS_CHARS, MAX_TIMEOUT_SECONDS, ServerAccess, ServerEntry,
    ServerId, ServerPassword,
};

use jiff::Timestamp;
use job::{Place, Places};
use kept::Question;
use manner::{MOST_ATTEMPTS, Manner, Unknown};

pub use address::{ACCEPTED, TIME_LIMIT, record_at};
pub use cql::cql;
pub use credentials::Credentials;
pub use directory::WebDirectories;
pub use elzevir_app::source_servers::{RecordCharset, RecordSyntax, SruVersion};
pub use job::Pace;
pub use kept::KeptAnswers;
pub use latest_list::WebLatestList;
pub use oai::OaiRepository;
pub use response::{MAX_RESPONSE_BYTES, ParsedResponse, SentRecord, parse};
pub use server_test::test_server;
pub use z3950_client::{Dialer, Z3950Server, to_utf8};

/// Longest time limit a server may have.
pub const MAX_TIMEOUT: Duration = Duration::from_secs(MAX_TIMEOUT_SECONDS as u64);
/// Time limit of a server that sets none.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(DEFAULT_TIMEOUT_SECONDS as u64);

/// One SRU server of the institution, as a search asks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SruServer {
    /// Name shown in the origin, `sru:<name>`.
    pub name: String,
    /// Base URL, `http` or `https`, without a query string.
    pub url: String,
    /// SRU version.
    pub version: SruVersion,
    /// Record schema asked for, `marcxml` unless set.
    pub record_schema: String,
    /// How long the server has to answer.
    pub timeout: Duration,
    /// The server's CQL index of each query field (Koha `sru_fields`).
    pub fields: HashMap<DraftField, String>,
    /// Whether it may be on the library's own network.
    pub own_network: bool,
    /// Who it is told is asking.
    pub credentials: Credentials,
}

/// One draft server of the institution, SRU or Z39.50, in the order of its list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftServer {
    /// An SRU server.
    Sru(SruServer),
    /// A Z39.50 server.
    Z3950(Z3950Server),
}

impl DraftServer {
    /// The server of `entry`, asked with `password` when one is kept for it.
    #[must_use]
    pub fn new(entry: &ServerEntry, password: Option<ServerPassword>) -> Self {
        let credentials = Credentials::new(&entry.login, password);
        let name = entry.name.clone();
        let timeout = Duration::from_secs(entry.timeout_seconds.into());
        match entry.access.clone() {
            ServerAccess::Sru(sru) => Self::Sru(SruServer {
                name,
                url: sru.url,
                version: sru.version,
                record_schema: sru.record_schema,
                timeout,
                fields: sru.fields.into_iter().collect(),
                own_network: entry.own_network,
                credentials,
            }),
            ServerAccess::Z3950(z3950) => Self::Z3950(Z3950Server {
                name,
                host: z3950.host,
                port: z3950.port,
                databases: z3950.databases,
                syntax: z3950.syntax,
                charset: z3950.charset,
                query: z3950.query,
                own_network: entry.own_network,
                credentials,
                timeout,
            }),
        }
    }

    /// The server's name.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Sru(server) => &server.name,
            Self::Z3950(server) => &server.name,
        }
    }

    /// Where the records it sends say that they came from.
    fn origin(&self) -> String {
        match self {
            Self::Sru(server) => format!("sru:{}", server.name),
            Self::Z3950(server) => format!("z3950:{}", server.name),
        }
    }

    /// Where it is.
    fn place(&self) -> Place {
        Place::of(match self {
            Self::Sru(server) => host_and_port(&server.url).map_or("", |(host, _)| host),
            Self::Z3950(server) => &server.host,
        })
    }
}

/// What the transport got back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpAnswer {
    /// HTTP status.
    pub status: u16,
    /// Body, at most [`MAX_RESPONSE_BYTES`].
    pub body: Vec<u8>,
    /// How long the server asks to be left alone, by its `Retry-After`.
    pub retry_after: Option<Duration>,
    /// Where the answer came from, when the server said it moved there for good.
    pub moved_to: Option<String>,
}

/// Why the transport got nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The connection failed, or closed before the answer.
    #[error("no response")]
    NoResponse,
    /// The time limit ran out.
    #[error("no response in time")]
    TimedOut {
        /// While waiting for this.
        step: TestStep,
    },
    /// No address has the server's name.
    #[error("unknown name")]
    UnknownName,
    /// Nothing answers on the server's port.
    #[error("connection refused")]
    NotListening,
    /// The certificate or the encryption is not valid.
    #[error("the connection is not secure")]
    Insecure,
    /// The address is not public, and the server has no exception.
    #[error("the address is inside a private network")]
    NotPublic,
    /// The body is longer than [`MAX_RESPONSE_BYTES`].
    #[error("response too large")]
    TooLarge,
}

/// A plain HTTP GET with a time limit and a body limit.
pub trait Transport: Send + Sync {
    /// Fetches `url`, with `authorization` in the header of that name. Another host the
    /// answer may lead to never gets it. Without `own_network`, neither `url` nor an address
    /// it leads to may be of a private network
    /// (docs/specs/catalog/copy-cataloging.md, item 22).
    ///
    /// # Errors
    ///
    /// When nothing usable came back in time.
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        own_network: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError>;

    /// Fetches `url` in one of the forms of `accept`, an `Accept` header, from public
    /// addresses alone. A transport that cannot say what it accepts takes what comes.
    ///
    /// # Errors
    ///
    /// When nothing usable came back in time.
    fn get_as(
        &self,
        url: &str,
        accept: &str,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        let _ = accept;
        self.get(url, None, false, timeout)
    }

    /// Whether it connects to the servers themselves. Through a proxy, the proxy finds and
    /// reaches them, and this computer may not be able to.
    fn direct(&self) -> bool {
        true
    }
}

impl<T: Transport> Transport for &T {
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        own_network: bool,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        (**self).get(url, authorization, own_network, timeout)
    }

    fn get_as(
        &self,
        url: &str,
        accept: &str,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        (**self).get_as(url, accept, timeout)
    }

    fn direct(&self) -> bool {
        (**self).direct()
    }
}

/// The institution's draft servers, SRU and Z39.50, asked together.
pub struct DraftSources<T, D> {
    servers: Vec<(ServerId, DraftServer)>,
    transport: T,
    dialer: D,
    watch: Option<Arc<dyn Watch>>,
    pace: Arc<Pace>,
    kept: Option<Arc<KeptAnswers>>,
}

impl<T: Transport, D: Dialer> DraftSources<T, D> {
    /// The sources of `servers`, in priority order: SRU over `transport`, Z39.50 over
    /// connections from `dialer`.
    #[must_use]
    pub fn new(servers: Vec<(ServerId, DraftServer)>, transport: T, dialer: D) -> Self {
        Self {
            servers,
            transport,
            dialer,
            watch: None,
            pace: Arc::default(),
            kept: None,
        }
    }

    /// The same sources, whose health `watch` keeps: the ones it leaves alone are not asked,
    /// and it hears what the others say (docs/specs/catalog/copy-cataloging.md, items 17 to
    /// 21).
    #[must_use]
    pub fn watched_by(mut self, watch: Arc<dyn Watch>) -> Self {
        self.watch = Some(watch);
        self
    }

    /// The same sources, at the `pace` of the other searches that share it (docs/specs/catalog/
    /// copy-cataloging.md, item 13b).
    #[must_use]
    pub fn paced_by(mut self, pace: Arc<Pace>) -> Self {
        self.pace = pace;
        self
    }

    /// The same sources, which keep their answers in `kept` and ask nobody what is there
    /// (docs/specs/catalog/copy-cataloging.md, items 16 to 16b).
    #[must_use]
    pub fn keeping(mut self, kept: Arc<KeptAnswers>) -> Self {
        self.kept = Some(kept);
        self
    }

    /// The transport the SRU sources talk through.
    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }

    /// The dialer the Z39.50 sources connect through.
    #[must_use]
    pub const fn dialer(&self) -> &D {
        &self.dialer
    }

    /// What `server` answers for page `page` of the filled `fields`, each record read by
    /// `read` with its origin, and what that says about its health.
    fn ask<R>(
        &self,
        server: &DraftServer,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> (SourceOutcome<R>, Told) {
        let now = Timestamp::now();
        let learned = self.kept.as_ref().and_then(|kept| kept.manner(server, now));
        let manner = learned.clone().unwrap_or_default();
        let (answer, told) = match server {
            DraftServer::Sru(server) => ask_sru(&self.transport, server, fields, page, manner),
            DraftServer::Z3950(server) => {
                let (answer, sign) = z3950_client::ask(&self.dialer, server, fields, page, manner);
                (answer, sign.into())
            }
        };
        let outcome = match answer {
            Answer::Found(mut found, manner) => {
                found.loosened = manner.loosened(fields);
                if let Some(kept) = &self.kept {
                    if learned.unwrap_or_default() != manner {
                        kept.learn(server, manner, now);
                    }
                    kept.keep(
                        Question::new(server, fields, page),
                        &found,
                        Timestamp::now(),
                    );
                }
                found.outcome(&server.origin(), None, read)
            }
            Answer::NoResponse(why) => SourceOutcome::NoResponse(why),
            Answer::Refused(message) => SourceOutcome::Refused(message),
        };
        (outcome, told)
    }

    /// What `server` sent lately for the same question, read again by `read`.
    fn kept<R>(
        &self,
        server: &DraftServer,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &dyn Fn(ReceivedRecord, &str) -> Option<R>,
    ) -> Option<SourceOutcome<R>> {
        let asked = Question::new(server, fields, page);
        let (found, at) = self.kept.as_ref()?.page(&asked, Timestamp::now())?;
        Some(found.outcome(&server.origin(), Some(at), read))
    }

    /// Every server asked, each when its turn comes, until the last one or `stop`
    /// (docs/specs/catalog/copy-cataloging.md, items 13 to 15a).
    fn ask_each<R: Send>(
        &self,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
        stop: &Stop,
        hear: &Listener<'_, R>,
    ) {
        hear(SearchEvent::Asking(self.asked()));
        let mut asked = Vec::new();
        for (id, server) in &self.servers {
            let known = self
                .kept(server, fields, page, read)
                .or_else(|| self.left_alone(*id).map(SourceOutcome::NoResponse));
            match known {
                Some(outcome) => hear(SearchEvent::Answered {
                    server: *id,
                    outcome,
                }),
                None => asked.push((*id, server)),
            }
        }
        let signs = Mutex::new(Vec::new());
        job::each_in_turn(&self.places(&asked), &self.pace, stop, &|index| {
            let Some((id, server)) = asked.get(index).copied() else {
                return;
            };
            hear(SearchEvent::Started(id));
            let (outcome, sign) = self.timed(id, server, fields, page, read);
            // What a stop interrupted is no answer of the server's.
            if !stop.is_stopped() {
                // Each push is one step, so a panic leaves the list whole.
                signs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(sign);
                hear(SearchEvent::Answered {
                    server: id,
                    outcome,
                });
            }
        });
        self.heard(signs.into_inner().unwrap_or_else(PoisonError::into_inner));
    }

    /// Where the servers `asked` are, and the providers among them asked more slowly.
    fn places(&self, asked: &[(ServerId, &DraftServer)]) -> Places {
        let slower = |id| self.watch.as_ref().is_some_and(|watch| watch.is_slower(id));
        Places {
            each: asked.iter().map(|(_, server)| server.place()).collect(),
            slower: asked
                .iter()
                .filter(|(id, _)| slower(*id))
                .map(|(_, server)| server.place())
                .collect(),
        }
    }

    fn left_alone(&self, server: ServerId) -> Option<NoAnswer> {
        self.watch.as_ref()?.leave_alone(server)
    }

    fn heard(&self, asked: Vec<Asked>) {
        if let Some(watch) = &self.watch
            && !asked.is_empty()
        {
            watch.heard(asked);
        }
    }

    /// Asks `server`, and says how it went.
    fn timed<R>(
        &self,
        id: ServerId,
        server: &DraftServer,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> (SourceOutcome<R>, Asked) {
        let started = Instant::now();
        // A panicking parser would be a bug; the server then counts as silent.
        let (outcome, told) =
            catch_unwind(AssertUnwindSafe(|| self.ask(server, fields, page, read))).unwrap_or_else(
                |_| {
                    let why = NoAnswer::Broken;
                    (SourceOutcome::NoResponse(why), Sign::Silent(why).into())
                },
            );
        let asked = Asked {
            server: id,
            sign: told.sign,
            took: started.elapsed(),
            moved_to: told.moved_to,
        };
        (outcome, asked)
    }

    /// One server asked alone, `anew` even when its answer is kept.
    fn ask_one<R>(
        &self,
        (server, anew): (ServerId, bool),
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> Option<SourceResult<R>> {
        let (id, server) = self.servers.iter().find(|(id, _)| *id == server)?;
        let known = (!anew)
            .then(|| self.kept(server, fields, page, read))
            .flatten()
            .or_else(|| self.left_alone(*id).map(SourceOutcome::NoResponse));
        let outcome = if let Some(known) = known {
            known
        } else {
            let (outcome, asked) = self.timed(*id, server, fields, page, read);
            self.heard(vec![asked]);
            outcome
        };
        Some(SourceResult {
            source: server.name().to_owned(),
            outcome,
        })
    }

    /// The servers, in their order.
    fn asked(&self) -> Vec<AskedServer> {
        self.servers
            .iter()
            .map(|(id, server)| AskedServer {
                id: *id,
                name: server.name().to_owned(),
            })
            .collect()
    }
}

/// The searchRetrieve URL of page `page` of `query` on `server` (spec item 11).
#[must_use]
pub fn sru_url(server: &SruServer, query: &DraftQuery, page: u32) -> String {
    sru_url_of(
        server,
        &query.fields().collect::<Vec<_>>(),
        first_of(page),
        DRAFTS_PER_PAGE,
    )
}

/// The searchRetrieve URL of `count` records from position `start` of the filled `fields`
/// on `server`.
fn sru_url_of(server: &SruServer, fields: &[(DraftField, &str)], start: u64, count: u32) -> String {
    let (version, packing) = match server.version {
        SruVersion::V1_2 => ("1.2", "recordPacking=xml"),
        SruVersion::V2_0 => ("2.0", "recordXMLEscaping=xml"),
    };
    format!(
        "{}?operation=searchRetrieve&version={version}&query={}&startRecord={start}\
         &maximumRecords={count}&recordSchema={}&{packing}",
        server.url,
        cql::encode(&cql::cql_of(fields.iter().copied(), &server.fields)),
        cql::encode(&server.record_schema),
    )
}

/// What the SRU `server` answers. A server may send fewer records than asked, so the rest
/// of the page is asked for again, all within the server's time limit (spec item 12a).
fn ask_sru(
    transport: &impl Transport,
    server: &SruServer,
    fields: &[(DraftField, &str)],
    page: u32,
    manner: Manner,
) -> (Answer, Told) {
    let started = Instant::now();
    let (answer, server, manner) = match sru_understood(transport, server, fields, page, manner) {
        Ok(understood) => understood,
        Err(Unanswered::Silent(error)) => {
            let secure = server.url.starts_with("https://");
            let why = no_answer(error, secure, server.timeout);
            return (Answer::NoResponse(why), Sign::Silent(why).into());
        }
        Err(Unanswered::Refused(message, sign)) => {
            return (Answer::Refused(message), sign.into());
        }
        Err(Unanswered::NotUnderstood(message)) => {
            return (Answer::Refused(message), Sign::Answered.into());
        }
    };
    let server = &*server;
    let mut found = Page::new(page, answer.total);
    let mut more = found.add(answer.records, answer.skipped);
    while more && found.missing() > 0 {
        let left = server.timeout.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        let url = sru_url_of(server, fields, found.next(), found.missing());
        // What already came is worth more than a failure after it.
        more = retrieve(transport, server, &url, left)
            .is_ok_and(|answer| found.add(answer.records, answer.skipped));
    }
    let told = Told {
        sign: Sign::Answered,
        moved_to: answer.moved_to,
    };
    (Answer::Found(found, manner), told)
}

/// The first answer of `server` to the search in the way `manner` says and, while it does not
/// know an index, without it, all within its time limit; with it, the server as it was asked
/// and the way it was understood (docs/specs/catalog/copy-cataloging.md, item 16e).
fn sru_understood<'a>(
    transport: &impl Transport,
    server: &'a SruServer,
    fields: &[(DraftField, &str)],
    page: u32,
    mut manner: Manner,
) -> Result<(Retrieved, Cow<'a, SruServer>, Manner), Unanswered> {
    let started = Instant::now();
    let mut left = server.timeout;
    let mut refusal = None;
    for _ in 0..MOST_ATTEMPTS {
        let mut asked = Cow::Borrowed(server);
        if !manner.in_any.is_empty() {
            // A field with no index of its own is looked for in any field (item 8.3 of
            // draft-sources.md).
            let indexes = &mut asked.to_mut().fields;
            indexes.retain(|field, _| !manner.in_any.contains(field));
        }
        let url = sru_url_of(&asked, fields, first_of(page), DRAFTS_PER_PAGE);
        match retrieve(transport, server, &url, left) {
            Ok(answer) => return Ok((answer, asked, manner)),
            Err(Unanswered::NotUnderstood(message)) => {
                let index = |field| server.fields.get(&field).cloned();
                let next = manner.simpler(&Unknown::Index(message.clone()), fields, index);
                // The first refusal is the one of the search as it was set up.
                let first = refusal.get_or_insert(message).clone();
                let Some(next) = next else {
                    return Err(Unanswered::NotUnderstood(first));
                };
                manner = next;
                left = server.timeout.saturating_sub(started.elapsed());
            }
            // A server that goes silent after its refusal did answer.
            Err(unanswered) => {
                return Err(refusal.map_or(unanswered, Unanswered::NotUnderstood));
            }
        }
    }
    Err(Unanswered::NotUnderstood(refusal.unwrap_or_default()))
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

/// Why `server` did not answer, in the application's terms.
fn no_answer(error: TransportError, secure: bool, timeout: Duration) -> NoAnswer {
    match error {
        TransportError::UnknownName => NoAnswer::NoAddress,
        TransportError::NotListening => NoAnswer::NotListening,
        TransportError::Insecure => NoAnswer::Insecure,
        TransportError::NotPublic => NoAnswer::NotPublic,
        TransportError::NoResponse | TransportError::TooLarge => NoAnswer::Broken,
        TransportError::TimedOut { step } => NoAnswer::TimedOut {
            step,
            limit: limit_of(step, secure, timeout),
        },
    }
}

/// Why a searchRetrieve brought no records.
pub(crate) enum Unanswered {
    /// Nothing came back.
    Silent(TransportError),
    /// The server refused, or its answer cannot be taken, and what that says of it.
    Refused(String, Sign),
    /// The server refused because it does not have an index it was asked for.
    NotUnderstood(String),
}

/// What one searchRetrieve brought.
pub(crate) struct Retrieved {
    /// How many records the search found.
    pub(crate) total: u64,
    /// The readable ones of this answer.
    pub(crate) records: Vec<ReceivedRecord>,
    /// How many were not readable.
    pub(crate) skipped: u32,
    /// The server's new address, when it said it moved for good.
    moved_to: Option<String>,
}

/// What asking a server told about it.
struct Told {
    sign: Sign,
    moved_to: Option<String>,
}

impl From<Sign> for Told {
    fn from(sign: Sign) -> Self {
        Self {
            sign,
            moved_to: None,
        }
    }
}

/// The address to suggest in place of `kept` when a request ended at `address`: without what
/// the search added to it. `None` when there is nothing better to suggest (docs/specs/catalog/
/// copy-cataloging.md, item 19a).
fn new_address(kept: &str, address: &str) -> Option<String> {
    let address = address.split(['?', '#']).next()?;
    let is_secure = |url: &str| url.starts_with("https://");
    let fits = address != kept
        && !address.contains('@')
        && address.chars().count() <= MAX_ADDRESS_CHARS
        && (is_secure(address) || !is_secure(kept))
        && host_and_port(address).is_some();
    fits.then(|| address.to_owned())
}

/// One searchRetrieve.
fn retrieve(
    transport: &impl Transport,
    server: &SruServer,
    url: &str,
    timeout: Duration,
) -> Result<Retrieved, Unanswered> {
    let authorization = server.credentials.authorization();
    let answer = transport
        .get(
            url,
            authorization.as_ref().map(|text| text.as_str()),
            server.own_network,
            timeout,
        )
        .map_err(|error| match error {
            TransportError::TooLarge => Unanswered::Refused(error.to_string(), Sign::Answered),
            silent => Unanswered::Silent(silent),
        })?;
    let sign = || sign_of(&answer);
    if !(200..300).contains(&answer.status) {
        let message = format!("HTTP {}", answer.status);
        return Err(Unanswered::Refused(message, sign()));
    }
    match parse(&answer.body) {
        Ok(ParsedResponse::Diagnostic {
            message,
            unknown_index,
        }) => {
            let message = server.credentials.hidden_in(message);
            Err(if unknown_index {
                Unanswered::NotUnderstood(message)
            } else {
                Unanswered::Refused(message, sign())
            })
        }
        Ok(ParsedResponse::Records {
            total,
            records,
            mut skipped,
        }) => {
            let records = records
                .into_iter()
                .filter_map(|record| {
                    let received = match record {
                        SentRecord::Marc(record) => ReceivedRecord::of_utf8(record),
                        SentRecord::Rdf(document) => ReceivedRecord::bibframe(document),
                    };
                    if received.is_none() {
                        skipped = skipped.saturating_add(1);
                    }
                    received
                })
                .collect();
            Ok(Retrieved {
                total,
                records,
                skipped,
                moved_to: answer
                    .moved_to
                    .and_then(|address| new_address(&server.url, &address)),
            })
        }
        Err(problem) => Err(Unanswered::Refused(problem.to_string(), sign())),
    }
}

/// What an answer without records says about the server's health
/// (docs/specs/catalog/copy-cataloging.md, items 17a and 18).
fn sign_of(answer: &HttpAnswer) -> Sign {
    let has = |words: &[u8]| {
        answer
            .body
            .windows(words.len())
            .any(|part| part.eq_ignore_ascii_case(words))
    };
    // The page that asks for a proof of being a person comes with any status.
    let is_page = has(b"<html");
    match answer.status {
        _ if is_page && (has(b"captcha") || has(b"challenge")) => Sign::Blocked,
        403 => Sign::Blocked,
        429 | 503 => Sign::AskedForLess(answer.retry_after),
        // "System temporarily unavailable".
        200..300 if has(b"info:srw/diagnostic/1/2<") => Sign::AskedForLess(None),
        _ => Sign::Answered,
    }
}

/// The position, from 1, of the first record of page `page`.
fn first_of(page: u32) -> u64 {
    u64::from(page.clamp(1, MAX_DRAFT_PAGE) - 1) * u64::from(DRAFTS_PER_PAGE) + 1
}

/// What a server answered, its records still as they came.
pub(crate) enum Answer {
    /// The records of the page, and the way the server was asked.
    Found(Page, Manner),
    /// Nothing usable in time.
    NoResponse(NoAnswer),
    /// A refusal, in its words.
    Refused(String),
}

/// The records of one page, gathered from as many answers as the server takes to send them.
#[derive(Clone)]
pub(crate) struct Page {
    total: u64,
    start: u64,
    /// Records the page holds, by the server's total.
    wanted: u32,
    records: Vec<ReceivedRecord>,
    skipped: u32,
    /// The fields whose words were looked for in any field.
    loosened: Vec<DraftField>,
}

impl Page {
    /// Page `page` of `total` records, still empty.
    pub(crate) fn new(page: u32, total: u64) -> Self {
        let start = first_of(page);
        let left = (total + 1).saturating_sub(start);
        Self {
            total,
            start,
            wanted: u32::try_from(left).map_or(DRAFTS_PER_PAGE, |left| left.min(DRAFTS_PER_PAGE)),
            records: Vec::new(),
            skipped: 0,
            loosened: Vec::new(),
        }
    }

    /// Whether the search found nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.total == 0 && self.received() == 0
    }

    /// Records received so far, readable or not.
    pub(crate) fn received(&self) -> u32 {
        u32::try_from(self.records.len())
            .unwrap_or(u32::MAX)
            .saturating_add(self.skipped)
    }

    /// Records of the page not received yet.
    pub(crate) fn missing(&self) -> u32 {
        self.wanted.saturating_sub(self.received())
    }

    /// The position of the next record to ask for.
    pub(crate) fn next(&self) -> u64 {
        self.start + u64::from(self.received())
    }

    /// Takes one answer. `false` when asking again would bring nothing new: the answer is
    /// empty, or the server ignores the position and repeats the page from its start.
    pub(crate) fn add(&mut self, mut records: Vec<ReceivedRecord>, skipped: u32) -> bool {
        let first = self.received() == 0;
        if records.is_empty() && skipped == 0 {
            return false;
        }
        if !first {
            if !records.is_empty() && records.first() == self.records.first() {
                return false;
            }
            // Asked for the rest only; a server that sends more repeats the next page.
            records.truncate(usize::try_from(self.missing()).unwrap_or(usize::MAX));
        }
        self.records.append(&mut records);
        self.skipped = self.skipped.saturating_add(skipped);
        true
    }

    /// The drafts `read` makes of the records, each with `origin`; a record it cannot read
    /// is counted in `skipped`. `kept` says when they came, for the ones kept since.
    pub(crate) fn outcome<R>(
        self,
        origin: &str,
        kept: Option<Timestamp>,
        read: &dyn Fn(ReceivedRecord, &str) -> Option<R>,
    ) -> SourceOutcome<R> {
        let missing = self.missing();
        let mut skipped = self.skipped;
        let drafts = self
            .records
            .into_iter()
            .filter_map(|record| {
                let draft = read(record, origin);
                if draft.is_none() {
                    skipped = skipped.saturating_add(1);
                }
                draft
            })
            .collect();
        SourceOutcome::Found {
            total: self.total,
            drafts,
            skipped,
            missing,
            kept,
            loosened: self.loosened,
        }
    }
}

/// A bibliographic draft of `received`, when the list can summarize it.
fn bibliographic(received: ReceivedRecord, origin: &str) -> Option<Draft> {
    received.draft(origin)
}

/// An authority draft of `received`, when it is a MARC21 authority record with a heading.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the same reader type as `bibliographic`, which keeps the record"
)]
fn authority(received: ReceivedRecord, origin: &str) -> Option<AuthorityDraft> {
    AuthorityDraft::of(received.record.marc()?, origin)
}

impl<T: Transport, D: Dialer> DraftSource for DraftSources<T, D> {
    fn sources(&self) -> Vec<AskedServer> {
        self.asked()
    }

    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        let fields: Vec<_> = query.fields().collect();
        self.ask_one((server, false), &fields, page, &bibliographic)
    }

    fn search_again(
        &self,
        server: ServerId,
        query: &DraftQuery,
        page: u32,
    ) -> Option<SourceResult> {
        let fields: Vec<_> = query.fields().collect();
        self.ask_one((server, true), &fields, page, &bibliographic)
    }

    fn search_each(&self, query: &DraftQuery, page: u32, stop: &Stop, hear: &Listener<'_>) {
        let fields: Vec<_> = query.fields().collect();
        self.ask_each(&fields, page, &bibliographic, stop, hear);
    }

    fn record_at(&self, address: &RecordAddress) -> Option<AtAddress> {
        Some(record_at(&self.transport, address))
    }

    fn basic_records(&self, isbn: &BasicIsbn) -> BasicAnswers {
        last_resort::basic_records(&self.transport, &self.pace.last_resorts, isbn)
    }
}

impl<T: Transport, D: Dialer> AuthoritySource for DraftSources<T, D> {
    fn authority_sources(&self) -> Vec<AskedServer> {
        self.asked()
    }

    fn search_one_authority(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        let fields = [(query.field(), query.name())];
        self.ask_one((server, false), &fields, page, &authority)
    }

    fn search_authority_again(
        &self,
        server: ServerId,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        let fields = [(query.field(), query.name())];
        self.ask_one((server, true), &fields, page, &authority)
    }

    fn search_each_authority(
        &self,
        query: &AuthorityQuery,
        page: u32,
        stop: &Stop,
        hear: &Listener<'_, AuthorityDraft>,
    ) {
        let fields = [(query.field(), query.name())];
        self.ask_each(&fields, page, &authority, stop, hear);
    }
}

#[cfg(test)]
mod tests {
    use super::new_address;

    /// docs/specs/catalog/copy-cataloging.md, item 19a.
    #[test]
    fn a_new_address_is_suggested_without_what_the_search_added() {
        let kept = "https://old.example.org/sru";
        for (address, expected) in [
            (
                "https://new.example.org/cat?operation=searchRetrieve&query=rio",
                Some("https://new.example.org/cat"),
            ),
            (
                "https://new.example.org/cat",
                Some("https://new.example.org/cat"),
            ),
            ("https://old.example.org/sru?operation=searchRetrieve", None),
            ("http://new.example.org/cat", None),
            ("https://ana:secret@new.example.org/cat", None),
        ] {
            assert_eq!(new_address(kept, address).as_deref(), expected, "{address}");
        }
        let plain = "http://old.example.org/sru";
        assert_eq!(
            new_address(plain, "https://old.example.org/sru?query=rio").as_deref(),
            Some(kept)
        );
    }
}
