// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers records are copied from (docs/specs/catalog/copy-cataloging.md,
//! section 1): what a server is, what may be written about it, and the port that keeps
//! the list.

use std::collections::BTreeMap;
use std::fmt;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::drafts::DraftField;
use crate::server_discovery::DiscoveryCommand;
use crate::source_health::{DaySums, Health, Heard};
use crate::staff::StaffId;

mod list_file;
mod login;
mod query;
mod reach;

pub use list_file::{
    Cells, LineProblem, ListFormat, ListLine, ListRead, ListUnreadable, MAX_LIST_BYTES,
    MAX_LIST_SERVERS, Standing, compact, read_compact, read_list, standings, write_list,
};
pub use login::{MAX_LOGIN_CHARS, PasswordState, ServerLogin, ServerPassword};
pub use query::{MAX_ATTRIBUTES, QueryAttributes, QuerySettings, usual_attributes};
pub use reach::is_public;

/// Most characters of a server's name.
pub const MAX_NAME_CHARS: usize = 80;
/// Most characters of a Z39.50 database name.
pub const MAX_DATABASE_CHARS: usize = 64;
/// Most characters of an address, a record schema or the index of a field.
pub const MAX_ADDRESS_CHARS: usize = 2_000;
/// Longest time limit a server may have, in seconds.
pub const MAX_TIMEOUT_SECONDS: u8 = 60;
/// Time limit of a server that sets none, in seconds.
pub const DEFAULT_TIMEOUT_SECONDS: u8 = 10;
/// The port of a Z39.50 server that names none.
pub const DEFAULT_Z3950_PORT: u16 = 210;

/// Most servers one search asks, the first in the order of the list (item 6).
pub const MAX_ASKED: usize = 20;

/// A server of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ServerId(pub i64);

/// Reads and writes the stable names of an enum without data.
macro_rules! named {
    ($type:ty { $($variant:ident => $name:literal),+ $(,)? }) => {
        impl $type {
            /// Stable name, in storage and in `elzevir.toml`.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }

            /// Parses a stable name.
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

/// What a server answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerRecords {
    /// Bibliographic records, for the capture station.
    Bibliographic,
    /// Authority records, for the "+ Authority" form.
    Authority,
}

named!(ServerRecords { Bibliographic => "bibliographic", Authority => "authority" });

impl ServerRecords {
    /// Refuses a search field that a server of these records is never asked. `any` serves
    /// both kinds of server, as does `subject`; every other field belongs to one.
    fn searched_by(self, field: DraftField) -> Result<(), ServerProblem> {
        if field.searches(self) {
            Ok(())
        } else {
            Err(ServerProblem::Field {
                field,
                records: self,
            })
        }
    }
}

/// Whether a server is asked and shown (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerState {
    /// Asked by a search.
    InUse,
    /// In the list and not asked.
    Listed,
    /// Out of the list, kept with its settings; never asked.
    Hidden,
}

named!(ServerState { InUse => "in_use", Listed => "listed", Hidden => "hidden" });

/// The SRU versions a server may speak.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SruVersion {
    /// SRU 1.2, the default.
    #[default]
    V1_2,
    /// SRU 2.0.
    V2_0,
}

named!(SruVersion { V1_2 => "1.2", V2_0 => "2.0" });

/// The record syntax a Z39.50 server is asked for (Koha `z3950servers.syntax`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordSyntax {
    /// USMARC, that is, MARC21.
    #[default]
    Usmarc,
    /// UNIMARC.
    Unimarc,
}

named!(RecordSyntax { Usmarc => "usmarc", Unimarc => "unimarc" });

/// The character set the records of a Z39.50 server are read in
/// (docs/specs/catalog/z3950-client.md, item 21).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordCharset {
    /// What the record says: in MARC21, UTF-8 when leader position 09 is `a` and MARC-8
    /// otherwise; in UNIMARC, the character set of `100`.
    #[default]
    Auto,
    /// Always UTF-8.
    Utf8,
    /// Always MARC-8. Only MARC21 uses it.
    Marc8,
    /// Always ISO 5426. Only UNIMARC uses it.
    Iso5426,
}

named!(RecordCharset {
    Auto => "auto", Utf8 => "utf-8", Marc8 => "marc-8", Iso5426 => "iso-5426",
});

/// How an SRU server is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SruAccess {
    /// Base URL, `http` or `https`, without a query string.
    pub url: String,
    /// SRU version.
    pub version: SruVersion,
    /// Record schema asked for.
    pub record_schema: String,
    /// The server's CQL index of each search field (Koha `sru_fields`).
    pub fields: BTreeMap<DraftField, String>,
}

/// How a Z39.50 server is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Z3950Access {
    /// Host name or address, without scheme or port.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// The databases searched, at least one.
    pub databases: Vec<String>,
    /// The record syntax asked for.
    pub syntax: RecordSyntax,
    /// How the records' characters are read.
    pub charset: RecordCharset,
    /// The attributes it is asked with. Absent in a History written before they existed.
    #[serde(default)]
    pub query: QuerySettings,
}

/// The protocol of a server, with what each one needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerAccess {
    /// SRU, over HTTP.
    Sru(SruAccess),
    /// Z39.50.
    Z3950(Z3950Access),
}

impl ServerAccess {
    /// The protocol's name, which starts the origin of a record: `sru` or `z3950`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Sru(_) => "sru",
            Self::Z3950(_) => "z3950",
        }
    }
}

/// What the library wrote about a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    /// Its name, unique among the servers of its protocol, because it is the origin
    /// written in a record: `sru:<name>` or `z3950:<name>` (item 2).
    pub name: String,
    /// What it answers with.
    pub records: ServerRecords,
    /// How it is asked.
    pub access: ServerAccess,
    /// How long it has to answer, in seconds.
    pub timeout_seconds: u8,
    /// Its country, two capital letters of ISO 3166-1, when known.
    pub country: Option<String>,
    /// Whether it is asked and shown.
    pub state: ServerState,
    /// How it knows who asks. Absent in a History written before it existed.
    #[serde(default)]
    pub login: ServerLogin,
    /// Whether it may be on the library's own network (item 22). Without this exception it
    /// is asked only at public addresses. Absent in a History written before it existed.
    #[serde(default)]
    pub own_network: bool,
}

/// Why a server cannot be written as it is.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerProblem {
    /// The name is empty or too long.
    #[error("name must have 1 to {MAX_NAME_CHARS} characters")]
    Name,
    /// The time limit is out of range.
    #[error("timeout_seconds must be 1 to {MAX_TIMEOUT_SECONDS}, not {0}")]
    Timeout(u8),
    /// The country is not two letters.
    #[error("country must be two letters, not {0}")]
    Country(String),
    /// The SRU address is not one.
    #[error("url must be http or https, without a query string: {0}")]
    Url(String),
    /// The record schema is empty or too long.
    #[error("record_schema must have 1 to {MAX_ADDRESS_CHARS} characters")]
    Schema,
    /// A search field that this kind of server is never asked.
    #[error("fields.{} does not apply to {} server", .field.name(), article(*.records))]
    Field {
        /// The field.
        field: DraftField,
        /// What the server answers with.
        records: ServerRecords,
    },
    /// The index of a search field is too long.
    #[error("fields.{} is longer than {MAX_ADDRESS_CHARS} characters", .0.name())]
    LongIndex(DraftField),
    /// Attributes that are not a list of them.
    #[error("{} must be up to {MAX_ATTRIBUTES} attributes such as 4=1, not {written}", attributes_key(*.field))]
    Attributes {
        /// The field they are of; `None` for those of every term.
        field: Option<DraftField>,
        /// What was written.
        written: String,
    },
    /// A field with attributes of its own, none of them of type 1.
    #[error("fields.{} must have an attribute of type 1, the index searched", .0.name())]
    NoUse(DraftField),
    /// A group that is too long, or on a server whose protocol has none.
    #[error("group must have up to {MAX_LOGIN_CHARS} characters, and only a z3950 server has one")]
    Group,
    /// A login that is too long, or that the protocol cannot send.
    #[error("login must have up to {MAX_LOGIN_CHARS} characters, without a colon in an sru server")]
    Login,
    /// The SRU address has a login, which has a place of its own; the address goes to pages,
    /// exports and the History.
    #[error("url must not have a login or a password: the key for the login is login")]
    LoginInUrl,
    /// The Z39.50 host is not a name or address.
    #[error("host must be a name or address, without scheme or port: {0}")]
    Host(String),
    /// The port is zero.
    #[error("port must be 1 to 65535, not 0")]
    Port,
    /// No database, or one with an empty or too long name.
    #[error("database must name one or more databases of 1 to {MAX_DATABASE_CHARS} characters")]
    Database,
    /// UNIMARC asked of an authority server.
    #[error("syntax unimarc does not apply to authority records")]
    AuthoritySyntax,
    /// A character set the record syntax does not use.
    #[error("encoding must be auto, utf-8 or {} with syntax {}, not {}", own_charset(*.syntax).as_str(), .syntax.as_str(), .charset.as_str())]
    Charset {
        /// The syntax.
        syntax: RecordSyntax,
        /// The character set that does not go with it.
        charset: RecordCharset,
    },
}

fn attributes_key(field: Option<DraftField>) -> String {
    field.map_or_else(
        || "attributes".to_owned(),
        |field| format!("fields.{}", field.name()),
    )
}

const fn article(records: ServerRecords) -> &'static str {
    match records {
        ServerRecords::Bibliographic => "a bibliographic",
        ServerRecords::Authority => "an authority",
    }
}

/// The character set only `syntax` uses.
const fn own_charset(syntax: RecordSyntax) -> RecordCharset {
    match syntax {
        RecordSyntax::Usmarc => RecordCharset::Marc8,
        RecordSyntax::Unimarc => RecordCharset::Iso5426,
    }
}

fn fits(text: &str, most: usize) -> bool {
    !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control)
}

impl ServerEntry {
    /// The entry as stored: texts trimmed, and every value one a server can have.
    ///
    /// # Errors
    ///
    /// The first [`ServerProblem`] found.
    pub fn checked(mut self) -> Result<Self, ServerProblem> {
        self.name = self.name.trim().to_owned();
        if !fits(&self.name, MAX_NAME_CHARS) {
            return Err(ServerProblem::Name);
        }
        if !(1..=MAX_TIMEOUT_SECONDS).contains(&self.timeout_seconds) {
            return Err(ServerProblem::Timeout(self.timeout_seconds));
        }
        if let Some(country) = self.country.take() {
            let code = country.trim().to_ascii_uppercase();
            if code.len() != 2 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err(ServerProblem::Country(country));
            }
            self.country = Some(code);
        }
        self.access = match self.access {
            ServerAccess::Sru(sru) => ServerAccess::Sru(sru.checked(self.records)?),
            ServerAccess::Z3950(z3950) => ServerAccess::Z3950(z3950.checked(self.records)?),
        };
        self.login = self.login.checked(&self.access)?;
        Ok(self)
    }
}

impl SruAccess {
    fn checked(self, records: ServerRecords) -> Result<Self, ServerProblem> {
        let url = self.url.trim();
        let host = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or_default();
        if host.is_empty()
            || !fits(url, MAX_ADDRESS_CHARS)
            || url.contains(['?', '#'])
            || url.chars().any(char::is_whitespace)
        {
            return Err(ServerProblem::Url(url.to_owned()));
        }
        if host_and_path(url).0.contains('@') {
            return Err(ServerProblem::LoginInUrl);
        }
        let record_schema = self.record_schema.trim();
        if !fits(record_schema, MAX_ADDRESS_CHARS) {
            return Err(ServerProblem::Schema);
        }
        let mut fields = BTreeMap::new();
        for (field, index) in self.fields {
            records.searched_by(field)?;
            let index = index.trim();
            if index.chars().count() > MAX_ADDRESS_CHARS {
                return Err(ServerProblem::LongIndex(field));
            }
            if !index.is_empty() {
                fields.insert(field, index.to_owned());
            }
        }
        Ok(Self {
            url: url.trim_end_matches('/').to_owned(),
            version: self.version,
            record_schema: record_schema.to_owned(),
            fields,
        })
    }
}

impl Z3950Access {
    fn checked(self, records: ServerRecords) -> Result<Self, ServerProblem> {
        let host = self.host.trim();
        // A colon belongs only to an IPv6 address; a port has its own value.
        if !fits(host, MAX_ADDRESS_CHARS)
            || host.contains(['/', '@', '[', ']'])
            || host.chars().any(char::is_whitespace)
            || (host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_err())
        {
            return Err(ServerProblem::Host(host.to_owned()));
        }
        if self.port == 0 {
            return Err(ServerProblem::Port);
        }
        let databases: Vec<String> = self
            .databases
            .iter()
            .map(|database| database.trim().to_owned())
            .collect();
        // A comma separates the databases where they are written as one text.
        if databases.is_empty()
            || databases
                .iter()
                .any(|name| !fits(name, MAX_DATABASE_CHARS) || name.contains(','))
        {
            return Err(ServerProblem::Database);
        }
        if self.syntax == RecordSyntax::Unimarc && records == ServerRecords::Authority {
            return Err(ServerProblem::AuthoritySyntax);
        }
        if !matches!(self.charset, RecordCharset::Auto | RecordCharset::Utf8)
            && self.charset != own_charset(self.syntax)
        {
            return Err(ServerProblem::Charset {
                syntax: self.syntax,
                charset: self.charset,
            });
        }
        Ok(Self {
            host: host.to_owned(),
            databases,
            query: self.query.checked(records)?,
            ..self
        })
    }
}

impl ServerEntry {
    /// Whether it is the same server as `other`, whatever the names (item 9c): the
    /// protocol, the kind of records, the address, the port and the databases.
    #[must_use]
    pub fn is_same_server(&self, other: &Self) -> bool {
        self.records == other.records
            && match (&self.access, &other.access) {
                (ServerAccess::Sru(one), ServerAccess::Sru(two)) => {
                    let (one, two) = (host_and_path(&one.url), host_and_path(&two.url));
                    one.0.eq_ignore_ascii_case(two.0) && one.1 == two.1
                }
                (ServerAccess::Z3950(one), ServerAccess::Z3950(two)) => {
                    one.host.eq_ignore_ascii_case(&two.host)
                        && one.port == two.port
                        && one.databases == two.databases
                }
                _ => false,
            }
    }

    /// Its name, or the first with a number, "Example (2)", that is not `taken` (item 9b).
    #[must_use]
    pub fn free_name(&self, taken: impl Fn(&str) -> bool) -> String {
        let mut name = self.name.clone();
        let mut nth = 1;
        while taken(&name) {
            nth += 1;
            let number = format!(" ({nth})");
            let kept: String = self
                .name
                .chars()
                .take(MAX_NAME_CHARS.saturating_sub(number.len()))
                .collect();
            name = format!("{}{number}", kept.trim_end());
        }
        name
    }
}

/// An SRU address as its scheme and host, whose case does not matter, and its path.
fn host_and_path(url: &str) -> (&str, &str) {
    let host = url
        .split_once("://")
        .map_or(0, |(scheme, _)| scheme.len() + 3);
    let path = url
        .bytes()
        .enumerate()
        .skip(host)
        .find(|(_, byte)| *byte == b'/')
        .map_or(url.len(), |(at, _)| at);
    url.split_at(path)
}

/// A server as the list keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceServer {
    /// Which one.
    pub id: ServerId,
    /// Goes up at each change of its entry; an edit names the one it started from.
    pub row_version: i64,
    /// What the library wrote about it.
    pub entry: ServerEntry,
}

/// Of `servers`, those a search of `records` asks for the operator who made `marks`, in
/// order (item 4a): the servers in use, less those unmarked, and the listed ones marked. A
/// hidden server, or one that lacks its password, is never among them. A search asks the first
/// [`MAX_ASKED`].
pub fn asked_by<'a>(
    servers: &'a [SourceServer],
    marks: &'a BTreeMap<ServerId, bool>,
    records: ServerRecords,
) -> impl Iterator<Item = &'a SourceServer> {
    servers.iter().filter(move |server| {
        let library = server.entry.state == ServerState::InUse;
        server.entry.records == records
            && server.entry.can_be_asked()
            && marks.get(&server.id).copied().unwrap_or(library)
    })
}

/// Where a server goes among those with the same kind of records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Before the one above it.
    Up,
    /// After the one below it.
    Down,
}

/// A change to the list (items 3 and 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerCommand {
    /// A new server, at the end of the list.
    Add(Box<ServerEntry>),
    /// Everything written about a server, again.
    Edit {
        /// The server.
        id: ServerId,
        /// The version the edit started from.
        row_version: i64,
        /// What it becomes.
        entry: Box<ServerEntry>,
    },
    /// Only whether a server is asked and shown.
    SetState {
        /// The server.
        id: ServerId,
        /// The version the change started from.
        row_version: i64,
        /// The new state.
        state: ServerState,
    },
    /// One step in the order servers are asked and shown. At the end it stays.
    Move {
        /// The server.
        id: ServerId,
        /// Which way.
        step: Step,
    },
    /// The server leaves the list. Records already brought keep their origin.
    Remove {
        /// The server.
        id: ServerId,
        /// The version the removal started from.
        row_version: i64,
    },
    /// Whether the searches of whoever sends it ask the server; `None` goes back to the
    /// library's own choice.
    Mark {
        /// The server.
        id: ServerId,
        /// Asked, not asked, or as the library says.
        asked: Option<bool>,
    },
    /// The servers of `elzevir.toml`, on the first start that finds any (item 3).
    EnterFromFile(Vec<ServerEntry>),
    /// The servers of the Koha the library comes from (item 9), after those listed.
    MigrateKoha(Vec<ServerEntry>),
    /// The servers chosen from a file (item 7), after those listed. None enters in use.
    Import(Vec<ServerEntry>),
    /// How the servers of one search are after it (item 21).
    Heard(Vec<Heard>),
    /// The discovery of other servers (items 41 to 41e).
    Discovery(DiscoveryCommand),
}

impl ServerCommand {
    /// Whether it only changes which servers the searches of its sender ask.
    #[must_use]
    pub const fn is_mark(&self) -> bool {
        matches!(self, Self::Mark { .. })
    }

    /// Stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "sources.add_server",
            Self::Edit { .. } => "sources.edit_server",
            Self::SetState { .. } => "sources.set_server_state",
            Self::Move { .. } => "sources.move_server",
            Self::Remove { .. } => "sources.remove_server",
            Self::Mark { .. } => "sources.mark_server",
            Self::EnterFromFile(_) => "sources.enter_servers_of_file",
            Self::MigrateKoha(_) => "sources.migrate_koha_servers",
            Self::Import(_) => "sources.import_servers",
            Self::Heard(_) => "sources.heard_servers",
            Self::Discovery(command) => command.kind(),
        }
    }
}

/// What a change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerOutput {
    /// The server was added or changed.
    Saved {
        /// The server.
        id: ServerId,
        /// Its version now.
        row_version: i64,
    },
    /// The server moved, or was already at the end.
    Moved,
    /// The server left the list.
    Removed,
    /// The mark was kept.
    Marked,
    /// How the servers are is kept.
    Heard,
    /// The discovery is where the command left it.
    Discovery,
    /// The servers of the file that entered. None when they had entered before.
    Entered(Vec<ServerId>),
    /// The servers of another list that entered, and what became of the rest.
    Brought(Brought),
}

/// What became of the servers of another list (items 9b and 9c).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brought {
    /// The servers that entered.
    pub entered: Vec<ServerId>,
    /// How many of them are in use.
    pub in_use: usize,
    /// The names of those that did not, because the list already has the same server.
    pub listed: Vec<String>,
    /// The names already taken, each with the one its server got.
    pub renamed: Vec<(String, String)>,
}

/// Why a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerRefusal {
    /// The entry cannot be written.
    #[error(transparent)]
    Invalid(#[from] ServerProblem),
    /// Another server of the same protocol has this name.
    #[error("another {kind} server has the name {name}")]
    Taken {
        /// The protocol.
        kind: &'static str,
        /// The name.
        name: String,
    },
    /// Someone changed the server since the edit started.
    #[error("the server changed since; it is at version {current}")]
    Stale {
        /// The version it is at.
        current: i64,
    },
    /// No server has this id.
    #[error("no such server")]
    Gone,
}

/// Why the list could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServerError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] ServerRefusal),
    /// The account may not make it.
    #[error("not permitted")]
    Denied,
    /// Storage failed.
    #[error("the list of servers is unavailable")]
    Unavailable,
}

/// Port: the list of servers.
pub trait SourceServers: Send + Sync {
    /// Every server, hidden ones too, in the order they are asked.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn servers(&self) -> Result<Vec<SourceServer>, ServerError>;

    /// The marks `staff` made, each with whether the server is asked.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn marks(&self, staff: StaffId) -> Result<BTreeMap<ServerId, bool>, ServerError>;

    /// How the servers that are not simply asked and well have been answering.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn health(&self) -> Result<BTreeMap<ServerId, Health>, ServerError> {
        Ok(BTreeMap::new())
    }

    /// What `server` said in the searches of each day kept, the latest first.
    ///
    /// # Errors
    ///
    /// [`ServerError::Unavailable`].
    fn days(&self, server: ServerId) -> Result<Vec<(Date, DaySums)>, ServerError> {
        let _ = server;
        Ok(Vec::new())
    }

    /// `server`, as it is kept, passed a test: a search asks it again
    /// (docs/specs/catalog/copy-cataloging.md, item 21b).
    fn passed(&self, server: ServerId) {
        let _ = server;
    }

    /// Applies `command` on behalf of `staff`, or of the installation itself.
    ///
    /// # Errors
    ///
    /// As [`ServerError`].
    fn change_server(
        &self,
        staff: Option<StaffId>,
        command: ServerCommand,
    ) -> Result<ServerOutput, ServerError>;

    /// Applies `command`, which writes one server, and keeps `password` for that server
    /// and its address alone. The command says only where the password is.
    ///
    /// # Errors
    ///
    /// As [`ServerError`]; [`ServerError::Unavailable`] where no password can be kept.
    fn save_server(
        &self,
        staff: Option<StaffId>,
        command: ServerCommand,
        password: &ServerPassword,
    ) -> Result<ServerOutput, ServerError> {
        let _ = (staff, command, password);
        Err(ServerError::Unavailable)
    }
}

impl fmt::Display for ServerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sru(records: ServerRecords, fields: &[(DraftField, &str)]) -> ServerEntry {
        ServerEntry {
            name: " Exemplo ".to_owned(),
            records,
            access: ServerAccess::Sru(SruAccess {
                url: " https://sru.example.org/catalogo/ ".to_owned(),
                version: SruVersion::default(),
                record_schema: "marcxml".to_owned(),
                fields: fields
                    .iter()
                    .map(|(field, index)| (*field, (*index).to_owned()))
                    .collect(),
            }),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            country: Some("br".to_owned()),
            state: ServerState::InUse,
            login: ServerLogin::default(),
            own_network: false,
        }
    }

    fn z3950(records: ServerRecords, change: impl FnOnce(&mut Z3950Access)) -> ServerEntry {
        let mut access = Z3950Access {
            host: "z.example.org".to_owned(),
            port: DEFAULT_Z3950_PORT,
            databases: vec![" livros ".to_owned()],
            syntax: RecordSyntax::Usmarc,
            charset: RecordCharset::Auto,
            query: QuerySettings::default(),
        };
        change(&mut access);
        ServerEntry {
            access: ServerAccess::Z3950(access),
            ..sru(records, &[])
        }
    }

    #[test]
    fn a_mark_changes_who_is_asked_and_never_a_hidden_server() {
        use ServerRecords::{Authority, Bibliographic};
        use ServerState::{Hidden, InUse, Listed};
        let servers: Vec<SourceServer> = [
            (1, Bibliographic, InUse),
            (2, Bibliographic, Listed),
            (3, Bibliographic, Hidden),
            (4, Authority, InUse),
            (5, Bibliographic, InUse),
        ]
        .into_iter()
        .map(|(id, records, state)| SourceServer {
            id: ServerId(id),
            row_version: 1,
            entry: ServerEntry {
                state,
                ..sru(records, &[])
            },
        })
        .collect();
        let asked = |marks: &[(i64, bool)], records| -> Vec<i64> {
            let marks = marks
                .iter()
                .map(|(id, asked)| (ServerId(*id), *asked))
                .collect();
            asked_by(&servers, &marks, records)
                .map(|server| server.id.0)
                .collect()
        };
        assert_eq!(asked(&[], Bibliographic), [1, 5]);
        let marks = [(1, false), (2, true), (3, true), (4, false)];
        assert_eq!(asked(&marks, Bibliographic), [2, 5]);
        assert_eq!(asked(&marks, Authority), [0; 0]);
    }

    #[test]
    fn an_entry_is_kept_trimmed_and_without_empty_indexes() {
        let entry = sru(
            ServerRecords::Bibliographic,
            &[(DraftField::Isbn, " bath.isbn "), (DraftField::Any, " ")],
        )
        .checked()
        .unwrap();
        assert_eq!(entry.name, "Exemplo");
        assert_eq!(entry.country.as_deref(), Some("BR"));
        let ServerAccess::Sru(access) = &entry.access else {
            panic!("{entry:?}");
        };
        assert_eq!(access.url, "https://sru.example.org/catalogo");
        assert_eq!(
            access.fields,
            BTreeMap::from([(DraftField::Isbn, "bath.isbn".to_owned())])
        );
        // What was checked is checked again as it is.
        assert_eq!(entry.clone().checked(), Ok(entry));
    }

    #[test]
    fn what_a_server_cannot_have_is_refused_by_name() {
        use ServerRecords::{Authority, Bibliographic};
        let with = |change: fn(&mut ServerEntry)| {
            let mut entry = sru(Bibliographic, &[]);
            change(&mut entry);
            entry.checked().unwrap_err()
        };
        assert_eq!(with(|e| e.name = " ".to_owned()), ServerProblem::Name);
        assert_eq!(with(|e| e.name = "a\nb".to_owned()), ServerProblem::Name);
        assert_eq!(with(|e| e.name = "é".repeat(81)), ServerProblem::Name);
        assert_eq!(with(|e| e.timeout_seconds = 0), ServerProblem::Timeout(0));
        assert_eq!(with(|e| e.timeout_seconds = 61), ServerProblem::Timeout(61));
        assert_eq!(
            with(|e| e.country = Some("BRA".to_owned())),
            ServerProblem::Country("BRA".to_owned())
        );
        let url = |url: &'static str| {
            let mut entry = sru(Bibliographic, &[]);
            if let ServerAccess::Sru(access) = &mut entry.access {
                url.clone_into(&mut access.url);
            }
            entry.checked()
        };
        for wrong in ["ftp://a", "https://", "https://a?x=1", "https://a b", ""] {
            assert_eq!(url(wrong), Err(ServerProblem::Url(wrong.to_owned())));
        }
        assert_eq!(
            url("https://library:hush@sru.example.org/a"),
            Err(ServerProblem::LoginInUrl)
        );
        assert!(url("https://sru.example.org/~a@b").is_ok());
        assert_eq!(
            sru(Authority, &[(DraftField::Isbn, "x")]).checked(),
            Err(ServerProblem::Field {
                field: DraftField::Isbn,
                records: Authority,
            })
        );
        let bad =
            |records, change: fn(&mut Z3950Access)| z3950(records, change).checked().unwrap_err();
        for host in ["z.example.org:210", "z3950://z", "a b", "", "[::1]"] {
            let mut entry = z3950(Bibliographic, |_| {});
            if let ServerAccess::Z3950(access) = &mut entry.access {
                host.clone_into(&mut access.host);
            }
            assert_eq!(entry.checked(), Err(ServerProblem::Host(host.to_owned())));
        }
        assert!(
            z3950(Bibliographic, |a| "::1".clone_into(&mut a.host))
                .checked()
                .is_ok()
        );
        assert_eq!(bad(Bibliographic, |a| a.port = 0), ServerProblem::Port);
        for databases in [vec![], vec![" ".to_owned()], vec!["a,b".to_owned()]] {
            let mut entry = z3950(Bibliographic, |_| {});
            if let ServerAccess::Z3950(access) = &mut entry.access {
                access.databases = databases;
            }
            assert_eq!(entry.checked(), Err(ServerProblem::Database));
        }
        assert_eq!(
            bad(Authority, |a| a.syntax = RecordSyntax::Unimarc),
            ServerProblem::AuthoritySyntax
        );
        let charset = bad(Bibliographic, |a| a.charset = RecordCharset::Iso5426);
        assert_eq!(
            charset.to_string(),
            "encoding must be auto, utf-8 or marc-8 with syntax usmarc, not iso-5426"
        );
    }

    #[test]
    fn the_same_server_is_told_by_its_address_and_not_by_its_name() {
        use ServerRecords::{Authority, Bibliographic};
        let one = z3950(Bibliographic, |_| {}).checked().unwrap();
        let same = |change: fn(&mut Z3950Access)| {
            let other = z3950(Bibliographic, change).checked().unwrap();
            one.is_same_server(&ServerEntry {
                name: "Outro nome".to_owned(),
                ..other
            })
        };
        assert!(same(|a| a.host = "Z.EXAMPLE.org".to_owned()));
        assert!(same(|a| a.charset = RecordCharset::Utf8));
        assert!(!same(|a| a.port = 2100));
        assert!(!same(|a| a.databases = vec!["Livros".to_owned()]));
        assert!(!one.is_same_server(&z3950(Authority, |_| {}).checked().unwrap()));
        let at = |url: &str| {
            let mut entry = sru(Bibliographic, &[]);
            if let ServerAccess::Sru(access) = &mut entry.access {
                url.clone_into(&mut access.url);
            }
            entry.checked().unwrap()
        };
        let catalog = at("https://sru.example.org/catalogo");
        assert!(catalog.is_same_server(&at("https://SRU.example.org/catalogo/")));
        assert!(!catalog.is_same_server(&at("https://sru.example.org/Catalogo")));
        assert!(!catalog.is_same_server(&at("https://sru.example.org")));
        assert!(!catalog.is_same_server(&one));
    }

    #[test]
    fn a_taken_name_gains_a_number_and_still_fits() {
        let mut entry = sru(ServerRecords::Bibliographic, &[]);
        entry.name = "Exemplo".to_owned();
        assert_eq!(entry.free_name(|_| false), "Exemplo");
        let taken = ["Exemplo", "Exemplo (2)"];
        assert_eq!(entry.free_name(|name| taken.contains(&name)), "Exemplo (3)");
        entry.name = "é".repeat(MAX_NAME_CHARS);
        let long = entry.free_name(|name| !name.ends_with("(12)"));
        assert_eq!(long.chars().count(), MAX_NAME_CHARS);
        assert!(long.ends_with("é (12)"));
    }

    #[test]
    fn stored_names_round_trip() {
        for state in [ServerState::InUse, ServerState::Listed, ServerState::Hidden] {
            assert_eq!(ServerState::from_name(state.as_str()), Some(state));
        }
        for charset in ["auto", "utf-8", "marc-8", "iso-5426"] {
            let read = RecordCharset::from_name(charset).unwrap();
            assert_eq!(read.as_str(), charset);
        }
        assert_eq!(ServerRecords::from_name("holdings"), None);
    }
}
