// SPDX-License-Identifier: GPL-3.0-or-later
//! Draft sources at the edge: the SRU and Z39.50 clients behind the application's
//! [`DraftSource`] port (docs/specs/catalog/draft-sources.md and cliente-z3950.md).
//! The HTTP transport and the TCP connection are ports of their own, so this crate holds
//! the protocols and nothing that talks to the network; the binary gives it the clients.

pub mod ber;
mod cql;
mod credentials;
mod response;
mod server_test;
pub mod z3950;
mod z3950_client;
pub mod z3950_server;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use elzevir_app::authority_sources::{AuthorityDraft, AuthorityQuery, AuthoritySource};
use elzevir_app::drafts::{
    DRAFTS_PER_PAGE, Draft, DraftField, DraftQuery, DraftSource, MAX_DRAFT_PAGE, ReceivedRecord,
    SourceOutcome, SourceResult,
};

use elzevir_app::source_servers::{
    DEFAULT_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS, ServerAccess, ServerEntry, ServerPassword,
};

pub use cql::cql;
pub use credentials::Credentials;
pub use elzevir_app::source_servers::{RecordCharset, RecordSyntax, SruVersion};
pub use response::{MAX_RESPONSE_BYTES, ParsedResponse, parse};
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
}

/// What the transport got back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpAnswer {
    /// HTTP status.
    pub status: u16,
    /// Body, at most [`MAX_RESPONSE_BYTES`].
    pub body: Vec<u8>,
}

/// Why the transport got nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The connection failed, or closed before the answer.
    #[error("no response")]
    NoResponse,
    /// The time limit ran out.
    #[error("no response in time")]
    TimedOut,
    /// No address has the server's name.
    #[error("unknown name")]
    UnknownName,
    /// Nothing answers on the server's port.
    #[error("connection refused")]
    NotListening,
    /// The certificate or the encryption is not valid.
    #[error("the connection is not secure")]
    Insecure,
    /// The body is longer than [`MAX_RESPONSE_BYTES`].
    #[error("response too large")]
    TooLarge,
}

/// A plain HTTP GET with a time limit and a body limit.
pub trait Transport: Send + Sync {
    /// Fetches `url`, with `authorization` in the header of that name. Another host the
    /// answer may lead to never gets it.
    ///
    /// # Errors
    ///
    /// When nothing usable came back in time.
    fn get(
        &self,
        url: &str,
        authorization: Option<&str>,
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError>;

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
        timeout: Duration,
    ) -> Result<HttpAnswer, TransportError> {
        (**self).get(url, authorization, timeout)
    }

    fn direct(&self) -> bool {
        (**self).direct()
    }
}

/// The institution's draft servers, SRU and Z39.50, asked together.
pub struct DraftSources<T, D> {
    servers: Vec<DraftServer>,
    transport: T,
    dialer: D,
}

impl<T: Transport, D: Dialer> DraftSources<T, D> {
    /// The sources of `servers`, in priority order: SRU over `transport`, Z39.50 over
    /// connections from `dialer`.
    #[must_use]
    pub const fn new(servers: Vec<DraftServer>, transport: T, dialer: D) -> Self {
        Self {
            servers,
            transport,
            dialer,
        }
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
    /// `read` with its origin.
    fn ask<R>(
        &self,
        server: &DraftServer,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> SourceOutcome<R> {
        match server {
            DraftServer::Sru(server) => ask_sru(&self.transport, server, fields, page, read),
            DraftServer::Z3950(server) => {
                z3950_client::ask(&self.dialer, server, fields, page, read)
            }
        }
    }

    /// Every server asked at once, one thread each: a slow one never holds the others
    /// (spec item 4).
    fn ask_all<R: Send>(
        &self,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> Vec<SourceResult<R>> {
        std::thread::scope(|scope| {
            let asked: Vec<_> = self
                .servers
                .iter()
                .map(|server| {
                    (
                        server,
                        scope.spawn(move || self.ask(server, fields, page, read)),
                    )
                })
                .collect();
            asked
                .into_iter()
                .map(|(server, handle)| SourceResult {
                    source: server.name().to_owned(),
                    // A panicking parser would be a bug; the server then counts as silent.
                    outcome: handle.join().unwrap_or(SourceOutcome::NoResponse),
                })
                .collect()
        })
    }

    /// Server `index` asked alone.
    fn ask_one<R>(
        &self,
        index: usize,
        fields: &[(DraftField, &str)],
        page: u32,
        read: &(dyn Fn(ReceivedRecord, &str) -> Option<R> + Sync),
    ) -> Option<SourceResult<R>> {
        let server = self.servers.get(index)?;
        Some(SourceResult {
            source: server.name().to_owned(),
            outcome: self.ask(server, fields, page, read),
        })
    }

    fn names(&self) -> Vec<String> {
        self.servers
            .iter()
            .map(|server| server.name().to_owned())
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
fn ask_sru<R>(
    transport: &impl Transport,
    server: &SruServer,
    fields: &[(DraftField, &str)],
    page: u32,
    read: &dyn Fn(ReceivedRecord, &str) -> Option<R>,
) -> SourceOutcome<R> {
    let started = Instant::now();
    let first = sru_url_of(server, fields, first_of(page), DRAFTS_PER_PAGE);
    let (total, records, skipped) = match retrieve(transport, server, &first, server.timeout) {
        Ok(answer) => answer,
        Err(Unanswered::Silent(_)) => return SourceOutcome::NoResponse,
        Err(Unanswered::Refused(message)) => return SourceOutcome::Refused(message),
    };
    let mut found = Page::new(page, total);
    let mut more = found.add(records, skipped);
    while more && found.missing() > 0 {
        let left = server.timeout.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        let url = sru_url_of(server, fields, found.next(), found.missing());
        // What already came is worth more than a failure after it.
        more = retrieve(transport, server, &url, left)
            .is_ok_and(|(_, records, skipped)| found.add(records, skipped));
    }
    found.outcome(&format!("sru:{}", server.name), read)
}

/// Why a searchRetrieve brought no records.
pub(crate) enum Unanswered {
    /// Nothing came back.
    Silent(TransportError),
    /// The server refused, or its answer cannot be taken.
    Refused(String),
}

/// One searchRetrieve: the total, the readable records and how many were not.
fn retrieve(
    transport: &impl Transport,
    server: &SruServer,
    url: &str,
    timeout: Duration,
) -> Result<(u64, Vec<ReceivedRecord>, u32), Unanswered> {
    let authorization = server.credentials.authorization();
    let answer = transport
        .get(
            url,
            authorization.as_ref().map(|text| text.as_str()),
            timeout,
        )
        .map_err(|error| match error {
            TransportError::TooLarge => Unanswered::Refused(error.to_string()),
            silent => Unanswered::Silent(silent),
        })?;
    if !(200..300).contains(&answer.status) {
        return Err(Unanswered::Refused(format!("HTTP {}", answer.status)));
    }
    match parse(&answer.body) {
        Ok(ParsedResponse::Diagnostic(message)) => {
            Err(Unanswered::Refused(server.credentials.hidden_in(message)))
        }
        Ok(ParsedResponse::Records {
            total,
            records,
            mut skipped,
        }) => {
            let records = records
                .into_iter()
                .filter_map(|record| {
                    let received = ReceivedRecord::of_utf8(record);
                    if received.is_none() {
                        skipped = skipped.saturating_add(1);
                    }
                    received
                })
                .collect();
            Ok((total, records, skipped))
        }
        Err(problem) => Err(Unanswered::Refused(problem.to_string())),
    }
}

/// The position, from 1, of the first record of page `page`.
fn first_of(page: u32) -> u64 {
    u64::from(page.clamp(1, MAX_DRAFT_PAGE) - 1) * u64::from(DRAFTS_PER_PAGE) + 1
}

/// The records of one page, gathered from as many answers as the server takes to send them.
pub(crate) struct Page {
    total: u64,
    start: u64,
    /// Records the page holds, by the server's total.
    wanted: u32,
    records: Vec<ReceivedRecord>,
    skipped: u32,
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
        }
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
    /// is counted in `skipped`.
    pub(crate) fn outcome<R>(
        self,
        origin: &str,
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
    AuthorityDraft::of(&received.record, origin)
}

impl<T: Transport, D: Dialer> DraftSource for DraftSources<T, D> {
    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        self.ask_all(&query.fields().collect::<Vec<_>>(), page, &bibliographic)
    }

    fn sources(&self) -> Vec<String> {
        self.names()
    }

    fn search_one(&self, index: usize, query: &DraftQuery, page: u32) -> Option<SourceResult> {
        self.ask_one(
            index,
            &query.fields().collect::<Vec<_>>(),
            page,
            &bibliographic,
        )
    }
}

impl<T: Transport, D: Dialer> AuthoritySource for DraftSources<T, D> {
    fn search_authorities(
        &self,
        query: &AuthorityQuery,
        page: u32,
    ) -> Vec<SourceResult<AuthorityDraft>> {
        self.ask_all(&[(query.field(), query.name())], page, &authority)
    }

    fn authority_sources(&self) -> Vec<String> {
        self.names()
    }

    fn search_one_authority(
        &self,
        index: usize,
        query: &AuthorityQuery,
        page: u32,
    ) -> Option<SourceResult<AuthorityDraft>> {
        self.ask_one(index, &[(query.field(), query.name())], page, &authority)
    }
}
