// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's Z39.50 and SRU servers (`z3950servers`) for the switch
//! (docs/specs/catalog/copy-cataloging.md, items 9 to 9i): each row becomes a server of
//! the library's list, and what has no place there is named, never a password.

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

use super::dump::{RECORD_SERVERS, Row, Table};
use super::{KohaPlan, number, text};
use crate::authority_duplicates::folded;
use crate::drafts::DraftField;
use crate::import::koha_sql::{self, DumpError, DumpProblem, MAX_DATABASE_DUMP_BYTES, Target};
use crate::source_servers::{
    DEFAULT_TIMEOUT_SECONDS, DEFAULT_Z3950_PORT, MAX_ADDRESS_CHARS, MAX_NAME_CHARS,
    MAX_TIMEOUT_SECONDS, PasswordState, QueryAttributes, QuerySettings, RecordCharset,
    RecordSyntax, ServerAccess, ServerEntry, ServerLogin, ServerProblem, ServerRecords,
    ServerState, SruAccess, SruVersion, Z3950Access,
};

/// Koha's database name when `db` is empty, which its ZOOM library fills in.
const DEFAULT_DATABASE: &str = "Default";
/// The record schema asked of an SRU server whose options name none.
const DEFAULT_SCHEMA: &str = "marcxml";

/// Why a server does not come (item 9h).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServerLeftOut {
    /// The host is empty or no address.
    Address,
    /// The database is no name a search can give.
    Database,
    /// A record format Elzevir does not read.
    Format,
}

/// What a server that comes loses or changes (items 9a to 9g).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServerNote {
    /// It needs a password, to be typed again.
    Password,
    /// `add_xslt`: its records were transformed in Koha.
    Transformation,
    /// `attributes` with something other than numeric Bib-1 attributes.
    Attributes,
    /// `z3950servers_branches`: only some libraries used it.
    Libraries,
    /// `sru_options` with one Elzevir does not have.
    Options,
    /// `sru_fields` with a field Elzevir does not search.
    SearchFields,
    /// `encoding` with a character set Elzevir does not read in this format.
    Charset,
    /// `timeout` above the longest one.
    TimeLimit,
    /// `servername` was too long, or empty.
    Name,
}

/// What reading `z3950servers` found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceServersRead {
    /// The servers that come, in the order of Koha's search page.
    pub servers: Vec<ServerEntry>,
    /// The servers left out, by name.
    pub left: Vec<(String, ServerLeftOut)>,
    /// The names of the servers each note is about.
    pub notes: BTreeMap<ServerNote, Vec<String>>,
}

/// One row of `z3950servers`, by the rules of the switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KohaServer {
    /// Its name.
    pub name: String,
    /// The server with what it loses, or why it does not come.
    pub read: Result<(ServerEntry, BTreeSet<ServerNote>), ServerLeftOut>,
}

/// Reads the servers into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let read = &mut plan.source_servers;
    let servers = in_order(
        rows(Table::RecordServers),
        rows(Table::RecordServerBranches),
    );
    for KohaServer { name, read: server } in servers {
        match server {
            Ok((entry, notes)) => {
                for note in notes {
                    read.notes.entry(note).or_default().push(name.clone());
                }
                read.servers.push(entry);
            }
            Err(why) => read.left.push((name, why)),
        }
    }
}

/// The servers in the order of Koha's search page, with the libraries each is limited to.
///
/// Koha: `cataloguing/z3950_search.pl` offers them by `rank`, then `servername`.
fn in_order(servers: &[Row], branches: &[Row]) -> Vec<KohaServer> {
    let limited: BTreeSet<String> = branches
        .iter()
        .filter_map(|row| text(row, "server_id"))
        .collect();
    let mut servers: Vec<&Row> = servers.iter().collect();
    // MySQL gives the rows without a rank first.
    servers.sort_by_cached_key(|row| {
        (
            text(row, "rank").and_then(|rank| rank.parse::<i64>().ok()),
            folded(&text(row, "servername").unwrap_or_default()),
            number(text(row, "id").as_deref()),
        )
    });
    servers
        .into_iter()
        .map(|row| {
            let mut server = of_row(row);
            if let Ok((_, notes)) = &mut server.read
                && text(row, "id").is_some_and(|id| limited.contains(&id))
            {
                notes.insert(ServerNote::Libraries);
            }
            server
        })
        .collect()
}

fn of_row(row: &Row) -> KohaServer {
    let (name, whole) = name(row);
    let mut read = server(row, name.clone());
    if let Ok((_, notes)) = &mut read
        && !whole
    {
        notes.insert(ServerNote::Name);
    }
    KohaServer { name, read }
}

/// The server of a row whose columns have the names of `z3950servers`, as in Koha's
/// sample file (item 7).
#[must_use]
pub fn koha_server(cells: &BTreeMap<String, String>) -> KohaServer {
    let row: Row = RECORD_SERVERS
        .iter()
        .map(|column| {
            let value = cells.get(*column).map(|value| value.clone().into_bytes());
            (*column, value)
        })
        .collect();
    of_row(&row)
}

/// The servers of a dump that has `z3950servers`, alone or among other tables, whose rows
/// are not read (item 7).
///
/// # Errors
///
/// Where the dump breaks the grammar or a limit, without its values.
pub fn koha_servers(input: impl BufRead) -> Result<Vec<KohaServer>, DumpError> {
    let read = koha_sql::read(input, ServerTables::default())?;
    Ok(in_order(&read.servers, &read.branches))
}

/// The two tables of the servers, out of any dump.
#[derive(Default)]
struct ServerTables {
    servers: Vec<Row>,
    branches: Vec<Row>,
}

impl Target for ServerTables {
    type Table = Table;
    type Column = &'static str;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, _declared: bool) -> Result<Option<Table>, DumpProblem> {
        Ok(match name {
            "z3950servers" => Some(Table::RecordServers),
            "z3950servers_branches" => Some(Table::RecordServerBranches),
            _ => None,
        })
    }

    fn column(&self, table: Table, name: &str) -> Option<&'static str> {
        table
            .columns()
            .iter()
            .find(|column| **column == name)
            .copied()
    }

    /// An older Koha may lack a column, which then reads as empty.
    fn has_keys(&self, _table: Table, _layout: &[Option<&'static str>]) -> bool {
        true
    }

    fn push(&mut self, table: Table, _offset: u64, cells: Row) -> Result<(), DumpError> {
        match table {
            Table::RecordServers => self.servers.push(cells),
            _ => self.branches.push(cells),
        }
        Ok(())
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        Ok(())
    }
}

/// The name on one line and cut to what a server's name takes, and whether that is all of
/// it. Without a name the host stands for it.
fn name(row: &Row) -> (String, bool) {
    let written = text(row, "servername");
    let whole = written.is_some();
    let line = written
        .or_else(|| text(row, "host"))
        .unwrap_or_else(|| format!("id {}", text(row, "id").unwrap_or_default()))
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = line.chars().take(MAX_NAME_CHARS).collect();
    let whole = whole && cut == line;
    (cut.trim_end().to_owned(), whole)
}

/// One row as a server of the list, with what it loses.
fn server(row: &Row, name: String) -> Result<(ServerEntry, BTreeSet<ServerNote>), ServerLeftOut> {
    let mut notes = BTreeSet::new();
    let records = if text(row, "recordtype").as_deref() == Some("authority") {
        ServerRecords::Authority
    } else {
        ServerRecords::Bibliographic
    };
    let syntax = match text(row, "syntax")
        .unwrap_or_default()
        .to_ascii_uppercase()
        .as_str()
    {
        "USMARC" | "MARC21" => RecordSyntax::Usmarc,
        "UNIMARC" if records == ServerRecords::Bibliographic => RecordSyntax::Unimarc,
        _ => return Err(ServerLeftOut::Format),
    };
    let (access, login) = if text(row, "servertype").as_deref() == Some("sru") {
        let (sru, login) = sru(row, records, &mut notes)?;
        (ServerAccess::Sru(sru), login)
    } else {
        let login = login(text(row, "userid"), text(row, "password").is_some());
        (ServerAccess::Z3950(z3950(row, syntax, &mut notes)?), login)
    };
    // A login no server can have here is typed again, with its password.
    let login = login.checked(&access).unwrap_or(ServerLogin {
        password: PasswordState::Needed,
        ..ServerLogin::default()
    });
    if login.password == PasswordState::Needed {
        notes.insert(ServerNote::Password);
    }
    if text(row, "add_xslt").is_some() {
        notes.insert(ServerNote::Transformation);
    }
    let marked = text(row, "checked").is_some_and(|checked| checked != "0");
    let entry = ServerEntry {
        name,
        records,
        access,
        timeout_seconds: time_limit(row, &mut notes),
        country: None,
        state: if marked && !notes.contains(&ServerNote::Password) {
            ServerState::InUse
        } else {
            ServerState::Listed
        },
        login,
        own_network: false,
    };
    let entry = entry.checked().map_err(|problem| match problem {
        ServerProblem::Database => ServerLeftOut::Database,
        _ => ServerLeftOut::Address,
    })?;
    Ok((entry, notes))
}

/// Item 9f. Koha: 0 leaves the limit to its ZOOM library.
fn time_limit(row: &Row, notes: &mut BTreeSet<ServerNote>) -> u8 {
    let Some(seconds) = number(text(row, "timeout").as_deref()) else {
        return DEFAULT_TIMEOUT_SECONDS;
    };
    u8::try_from(seconds)
        .ok()
        .filter(|seconds| *seconds <= MAX_TIMEOUT_SECONDS)
        .unwrap_or_else(|| {
            notes.insert(ServerNote::TimeLimit);
            MAX_TIMEOUT_SECONDS
        })
}

/// The login `name`, and whether a password goes with it. Of the password only that is read.
fn login(name: Option<String>, password: bool) -> ServerLogin {
    ServerLogin {
        group: String::new(),
        name: name.unwrap_or_default(),
        password: if password {
            PasswordState::Needed
        } else {
            PasswordState::None
        },
    }
}

/// The port, when one is written; `Err` when it is no port.
fn port(row: &Row) -> Result<Option<u16>, ServerLeftOut> {
    match text(row, "port").as_deref() {
        None | Some("0") => Ok(None),
        Some(port) => port.parse().map(Some).map_err(|_| ServerLeftOut::Address),
    }
}

/// Item 9d. Koha: `C4::Breeding::_create_connection`, for `zed`.
fn z3950(
    row: &Row,
    syntax: RecordSyntax,
    notes: &mut BTreeSet<ServerNote>,
) -> Result<Z3950Access, ServerLeftOut> {
    // Koha writes the column before the query, so whatever its library reads may be there.
    let every = QueryAttributes::parse(&text(row, "attributes").unwrap_or_default());
    if every.is_none() {
        notes.insert(ServerNote::Attributes);
    }
    let database = text(row, "db").unwrap_or_else(|| DEFAULT_DATABASE.to_owned());
    Ok(Z3950Access {
        host: text(row, "host").ok_or(ServerLeftOut::Address)?,
        port: port(row)?.unwrap_or(DEFAULT_Z3950_PORT),
        databases: database
            .split('+')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect(),
        syntax,
        charset: charset(row, syntax, notes),
        query: QuerySettings {
            every: every.unwrap_or_default(),
            fields: BTreeMap::new(),
        },
    })
}

/// The character set, whatever the way Koha writes it (`utf8`, `MARC-8`, `ISO_5426`).
///
/// Koha: `C4::Charset::MarcToUTF8Record`.
fn charset(row: &Row, syntax: RecordSyntax, notes: &mut BTreeSet<ServerNote>) -> RecordCharset {
    let written: String = text(row, "encoding")
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match (written.as_str(), syntax) {
        ("", _) => RecordCharset::Auto,
        ("utf8", _) => RecordCharset::Utf8,
        ("marc8", RecordSyntax::Usmarc) => RecordCharset::Marc8,
        ("iso5426", RecordSyntax::Unimarc) => RecordCharset::Iso5426,
        _ => {
            notes.insert(ServerNote::Charset);
            RecordCharset::Auto
        }
    }
}

/// Item 9e. Koha: `C4::Breeding::_create_connection`, for `sru`, and `_translate_query`.
fn sru(
    row: &Row,
    records: ServerRecords,
    notes: &mut BTreeSet<ServerNote>,
) -> Result<(SruAccess, ServerLogin), ServerLeftOut> {
    let host = text(row, "host").ok_or(ServerLeftOut::Address)?;
    let (scheme, usual, host) = match host.strip_prefix("https://") {
        Some(host) => ("https", 443, host),
        None => ("http", 80, host.strip_prefix("http://").unwrap_or(&host)),
    };
    let host = host.trim_end_matches('/');
    // Koha writes the port after the host, so neither may be in it.
    if host.is_empty() || host.contains(['/', ':']) {
        return Err(ServerLeftOut::Address);
    }
    let port = port(row)?
        .filter(|port| *port != usual)
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let path = text(row, "db").unwrap_or_default();
    let mut access = SruAccess {
        url: format!("{scheme}://{host}{port}/{}", path.trim_start_matches('/')),
        version: SruVersion::default(),
        record_schema: DEFAULT_SCHEMA.to_owned(),
        fields: BTreeMap::new(),
    };
    let (mut name, mut password) = (None, false);
    for (option, value) in pairs(row, "sru_options") {
        match (option.as_str(), value.as_str()) {
            ("sru", how) if how.eq_ignore_ascii_case("get") => {}
            ("sru_version", version) => {
                access.version = SruVersion::from_name(version).unwrap_or_default();
            }
            ("schema", asked) if !asked.is_empty() => asked.clone_into(&mut access.record_schema),
            ("user", _) => name = Some(value),
            ("password", _) => password |= !value.is_empty(),
            _ => {
                notes.insert(ServerNote::Options);
            }
        }
    }
    for (key, index) in pairs(row, "sru_fields") {
        if index.is_empty() {
            continue;
        }
        match search_field(&key, records) {
            Some(field) if index.chars().count() <= MAX_ADDRESS_CHARS => {
                access.fields.insert(field, index);
            }
            _ => {
                notes.insert(ServerNote::SearchFields);
            }
        }
    }
    Ok((access, login(name, password)))
}

/// The `name=value` pairs of a column, separated by commas.
fn pairs(row: &Row, column: &str) -> Vec<(String, String)> {
    text(row, column)
        .unwrap_or_default()
        .split(',')
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let name = name.trim();
            (!name.is_empty()).then(|| (name.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// The search field Koha's `key` names on a server of `records`.
///
/// Koha: `C4::Breeding::_bib_build_query` and `_auth_build_query`.
fn search_field(key: &str, records: ServerRecords) -> Option<DraftField> {
    match (records, key) {
        (_, "srchany") => Some(DraftField::Any),
        (ServerRecords::Bibliographic, "author") => Some(DraftField::Author),
        (ServerRecords::Bibliographic, "isbn") => Some(DraftField::Isbn),
        (ServerRecords::Bibliographic, "issn") => Some(DraftField::Issn),
        (ServerRecords::Bibliographic, "title") => Some(DraftField::Title),
        (ServerRecords::Authority, "authorpersonal") => Some(DraftField::PersonalName),
        (ServerRecords::Authority, "authorcorp") => Some(DraftField::CorporateName),
        (ServerRecords::Authority, "authormeetingcon") => Some(DraftField::MeetingName),
        (ServerRecords::Authority, "nameany") => Some(DraftField::Name),
        (ServerRecords::Authority, "subject") => Some(DraftField::Subject),
        (ServerRecords::Authority, "uniformtitle") => Some(DraftField::UniformTitle),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMNS: &str = "servername host port db servertype syntax encoding recordtype \
                           checked rank timeout id";

    /// A row with these columns over a usual Z39.50 server.
    fn row(change: &[(&'static str, &str)]) -> Row {
        let mut row: Row = COLUMNS
            .split_whitespace()
            .zip([
                "Exemplo",
                "z.example.org",
                "210",
                "livros",
                "zed",
                "USMARC",
                "utf8",
                "biblio",
                "1",
                "1",
                "0",
                "1",
            ])
            .map(|(column, value)| (column, Some(value.into())))
            .collect();
        for (column, value) in change {
            row.retain(|(name, _)| name != column);
            row.push((column, Some((*value).into())));
        }
        row
    }

    fn read_rows(rows: Vec<Row>, branches: &[&str]) -> SourceServersRead {
        let limits = branches
            .iter()
            .map(|id| vec![("server_id", Some((*id).into()))])
            .collect();
        let tables = BTreeMap::from([
            (Table::RecordServers, rows),
            (Table::RecordServerBranches, limits),
        ]);
        let mut plan = KohaPlan::default();
        read(&tables, &mut plan);
        plan.source_servers
    }

    fn one(change: &[(&'static str, &str)]) -> (ServerEntry, Vec<ServerNote>) {
        let read = read_rows(vec![row(change)], &[]);
        assert_eq!(read.left, []);
        let notes = read.notes.into_keys().collect();
        (read.servers.into_iter().next().unwrap(), notes)
    }

    fn left(change: &[(&'static str, &str)]) -> ServerLeftOut {
        let read = read_rows(vec![row(change)], &[]);
        assert!(read.servers.is_empty());
        read.left[0].1
    }

    fn of_z3950(entry: &ServerEntry) -> &Z3950Access {
        match &entry.access {
            ServerAccess::Z3950(access) => access,
            ServerAccess::Sru(access) => panic!("{access:?}"),
        }
    }

    fn of_sru(entry: &ServerEntry) -> &SruAccess {
        match &entry.access {
            ServerAccess::Sru(access) => access,
            ServerAccess::Z3950(access) => panic!("{access:?}"),
        }
    }

    #[test]
    fn a_z3950_server_comes_with_what_zoom_fills_in() {
        let (entry, notes) = one(&[]);
        assert_eq!((notes, entry.state), (vec![], ServerState::InUse));
        assert_eq!(entry.timeout_seconds, DEFAULT_TIMEOUT_SECONDS);
        assert_eq!(of_z3950(&entry).charset, RecordCharset::Utf8);
        let (entry, notes) = one(&[("port", ""), ("db", ""), ("checked", "0")]);
        assert_eq!((notes, entry.state), (vec![], ServerState::Listed));
        let access = of_z3950(&entry);
        assert_eq!(
            (access.port, access.databases[0].as_str()),
            (210, "Default")
        );
        let (entry, _) = one(&[("db", "livros+teses"), ("syntax", "unimarc")]);
        let access = of_z3950(&entry);
        assert_eq!(access.databases, ["livros", "teses"]);
        assert_eq!(access.syntax, RecordSyntax::Unimarc);
    }

    #[test]
    fn the_character_set_is_read_where_the_format_uses_it() {
        let charset = |syntax: &str, encoding: &str| {
            let (entry, notes) = one(&[("syntax", syntax), ("encoding", encoding)]);
            (of_z3950(&entry).charset, notes)
        };
        let noted = || vec![ServerNote::Charset];
        assert_eq!(charset("USMARC", "MARC-8"), (RecordCharset::Marc8, vec![]));
        assert_eq!(
            charset("UNIMARC", "ISO_5426"),
            (RecordCharset::Iso5426, vec![])
        );
        assert_eq!(charset("USMARC", ""), (RecordCharset::Auto, vec![]));
        assert_eq!(charset("UNIMARC", "MARC-8"), (RecordCharset::Auto, noted()));
        assert_eq!(charset("USMARC", "EUC-KR"), (RecordCharset::Auto, noted()));
    }

    #[test]
    fn an_sru_server_keeps_its_address_options_and_indexes() {
        let (entry, notes) = one(&[
            ("servertype", "sru"),
            ("db", "LCDB"),
            ("encoding", "EUC-KR"),
            ("userid", "ignored"),
            ("sru_options", "sru=get, sru_version = 1.1,schema=dc"),
            (
                "sru_fields",
                "title=dc.title,isbn=bath.isbn,srchany=cql.anywhere,author=,issn=bath.issn",
            ),
        ]);
        assert_eq!(notes, []);
        let access = of_sru(&entry);
        assert_eq!(access.url, "http://z.example.org:210/LCDB");
        assert_eq!(access.version, SruVersion::V1_2);
        assert_eq!(access.record_schema, "dc");
        assert_eq!(
            access.fields.keys().copied().collect::<Vec<_>>(),
            [
                DraftField::Any,
                DraftField::Isbn,
                DraftField::Issn,
                DraftField::Title
            ]
        );
        let (entry, notes) = one(&[
            ("servertype", "sru"),
            ("host", "https://sru.example.org/"),
            ("port", "443"),
            ("db", "/view/sru"),
            ("sru_options", "sru=post,password=segredo,sru_version=2.0"),
            ("sru_fields", "title=t,subject=s"),
        ]);
        assert_eq!(
            notes,
            [
                ServerNote::Password,
                ServerNote::Options,
                ServerNote::SearchFields
            ]
        );
        assert_eq!(entry.state, ServerState::Listed);
        let access = of_sru(&entry);
        assert_eq!(access.url, "https://sru.example.org/view/sru");
        assert_eq!(access.version, SruVersion::V2_0);
        assert_eq!(access.record_schema, DEFAULT_SCHEMA);
    }

    #[test]
    fn an_authority_server_has_its_own_search_fields() {
        let (entry, notes) = one(&[
            ("servertype", "sru"),
            ("recordtype", "authority"),
            (
                "sru_fields",
                "nameany=n,authorpersonal=p,authorcorp=c,authormeetingcon=m,subject=s,\
                 uniformtitle=u,srchany=a,title=t",
            ),
        ]);
        assert_eq!(notes, [ServerNote::SearchFields], "title is not searched");
        assert_eq!(of_sru(&entry).fields.len(), 7);
    }

    #[test]
    fn the_attributes_of_every_term_come() {
        let (entry, notes) = one(&[("attributes", "@attr 2=3 @attr 4=6")]);
        assert_eq!(of_z3950(&entry).query.every.to_string(), "2=3 4=6");
        assert!(notes.is_empty());
    }

    #[test]
    fn what_does_not_come_is_noted_and_the_secret_is_nowhere() {
        let read = read_rows(
            vec![row(&[
                ("userid", "biblioteca"),
                ("password", "segredo"),
                ("add_xslt", "Fix.xsl"),
                ("attributes", "@attr 1=title"),
                ("timeout", "90"),
            ])],
            &["1"],
        );
        assert_eq!(
            read.notes.keys().copied().collect::<Vec<_>>(),
            [
                ServerNote::Password,
                ServerNote::Transformation,
                ServerNote::Attributes,
                ServerNote::Libraries,
                ServerNote::TimeLimit,
            ]
        );
        assert_eq!(read.servers[0].state, ServerState::Listed);
        assert_eq!(read.servers[0].timeout_seconds, MAX_TIMEOUT_SECONDS);
        let kept = format!("{read:?}");
        assert!(!kept.contains("segredo"));
        assert_eq!(read.servers[0].login.name, "biblioteca");
    }

    #[test]
    fn a_login_without_a_password_comes_whole() {
        let (entry, notes) = one(&[("userid", "biblioteca"), ("checked", "1")]);
        assert_eq!((&*entry.login.name, notes), ("biblioteca", vec![]));
        assert_eq!(entry.state, ServerState::InUse);
        let long = "x".repeat(300);
        let (entry, notes) = one(&[("userid", &long), ("checked", "1")]);
        assert_eq!(notes, [ServerNote::Password]);
        assert!(entry.login.name.is_empty() && entry.needs_password());
        let (entry, _) = one(&[
            ("servertype", "sru"),
            ("sru_options", "user=biblioteca,password=segredo"),
        ]);
        assert_eq!(entry.login.name, "biblioteca");
        assert!(entry.needs_password());
    }

    #[test]
    fn the_order_is_the_one_of_koha_s_search_page() {
        let at = |name: &str, rank: &str, id: &str| {
            row(&[("servername", name), ("rank", rank), ("id", id)])
        };
        let read = read_rows(
            vec![
                at("Zeta", "1", "1"),
                at("beta", "10", "2"),
                at("Álamo", "2", "3"),
                at("Beco", "2", "4"),
                at("Sem posição", "", "5"),
            ],
            &[],
        );
        let names: Vec<&str> = read.servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Sem posição", "Zeta", "Álamo", "Beco", "beta"]);
    }

    #[test]
    fn names_are_one_line_and_never_empty() {
        let long = "é".repeat(MAX_NAME_CHARS + 1);
        let cut = "é".repeat(MAX_NAME_CHARS);
        for (written, kept, noted) in [
            ("Duas\nlinhas", "Duas linhas", false),
            ("", "z.example.org", true),
            (long.as_str(), cut.as_str(), true),
        ] {
            let (entry, notes) = one(&[("servername", written)]);
            assert_eq!(entry.name, kept);
            assert_eq!(notes.contains(&ServerNote::Name), noted, "{written}");
        }
    }

    #[test]
    fn what_cannot_be_asked_is_left_out_with_its_reason() {
        let sru = ("servertype", "sru");
        assert_eq!(left(&[("host", "")]), ServerLeftOut::Address);
        assert_eq!(
            left(&[("host", "z.example.org:210")]),
            ServerLeftOut::Address
        );
        assert_eq!(left(&[("port", "70000")]), ServerLeftOut::Address);
        assert_eq!(left(&[sru, ("host", "")]), ServerLeftOut::Address);
        assert_eq!(left(&[sru, ("host", "a.org/x")]), ServerLeftOut::Address);
        assert_eq!(left(&[sru, ("db", "x?a=1")]), ServerLeftOut::Address);
        assert_eq!(left(&[("db", "a,b")]), ServerLeftOut::Database);
        assert_eq!(left(&[("db", "+")]), ServerLeftOut::Database);
        assert_eq!(left(&[("syntax", "PICAMARC")]), ServerLeftOut::Format);
        assert_eq!(
            left(&[("syntax", "UNIMARC"), ("recordtype", "authority")]),
            ServerLeftOut::Format
        );
        let nameless = read_rows(vec![row(&[("host", ""), ("servername", "")])], &[]);
        assert_eq!(nameless.left, [("id 1".to_owned(), ServerLeftOut::Address)]);
    }
}
