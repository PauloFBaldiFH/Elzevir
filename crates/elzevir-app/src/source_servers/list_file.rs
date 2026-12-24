// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers as a file (docs/specs/catalog/copy-cataloging.md, items 7 to 8c):
//! writing it in JSON or CSV, and reading it in those, in YAML or in the SQL of Koha.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value};

use super::{
    DEFAULT_TIMEOUT_SECONDS, DEFAULT_Z3950_PORT, PasswordState, QuerySettings, RecordCharset,
    RecordSyntax, ServerAccess, ServerEntry, ServerLogin, ServerProblem, ServerRecords,
    ServerState, SourceServer, SruAccess, SruVersion, Z3950Access,
};
use crate::drafts::DraftField;
use crate::import::table::{Delimiter, Encoding, TableError, TableReader};
use crate::koha_migration::{KohaServer, ServerLeftOut, ServerNote, koha_server, koha_servers};

/// Most bytes of a file.
pub const MAX_LIST_BYTES: usize = 1024 * 1024;
/// Most servers of a file.
pub const MAX_LIST_SERVERS: usize = 1_000;
/// Most characters shown of a key no server has.
const MAX_KEY_CHARS: usize = 40;

/// The keys of a server, which are those of `elzevir.toml` and those of its login, in the order of the CSV. Those
/// of its search fields follow them, each as `fields.<field>`: an index in SRU, attributes
/// in Z39.50.
const KEYS: [&str; 18] = [
    "name",
    "kind",
    "records",
    "state",
    "country",
    "timeout_seconds",
    "url",
    "version",
    "record_schema",
    "host",
    "port",
    "database",
    "syntax",
    "encoding",
    "attributes",
    "group",
    "login",
    NEEDS_PASSWORD,
];
/// The keys only an SRU server has.
const SRU_KEYS: [&str; 3] = ["url", "version", "record_schema"];
/// The keys only a Z39.50 server has.
const Z3950_KEYS: [&str; 7] = [
    "host",
    "port",
    "database",
    "syntax",
    "encoding",
    "attributes",
    "group",
];
/// The key that says a password has to be typed; no file has the password itself.
const NEEDS_PASSWORD: &str = "needs_password";
/// What starts the key of a search field.
const INDEX: &str = "fields.";
/// What starts a cell a spreadsheet would read as a formula.
const FORMULA_STARTS: [char; 4] = ['=', '+', '-', '@'];

/// The formats a list is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFormat {
    /// For another Elzevir, or another program.
    Json,
    /// For a spreadsheet.
    Csv,
}

/// The values of one server, by key.
pub type Cells = BTreeMap<String, String>;

/// Why a file cannot be read as a list.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListUnreadable {
    /// It has more than [`MAX_LIST_BYTES`].
    #[error("the file is too big")]
    TooBig,
    /// It has more than [`MAX_LIST_SERVERS`].
    #[error("the file has too many servers")]
    TooMany,
    /// It is not UTF-8 text.
    #[error("the file is not UTF-8 text")]
    NotText,
    /// Its text breaks the rules of its format, at this line.
    #[error("the file is broken at line {0}")]
    Broken(u64),
    /// It holds no list of servers.
    #[error("the file holds no list of servers")]
    NoServers,
}

/// Why one server of a file cannot enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineProblem {
    /// A key whose value is not one of those it takes, or is missing.
    Choice(&'static str),
    /// The time limit is no number of the range.
    Timeout,
    /// The port is no number of the range.
    Port,
    /// A key with a value that the protocol of the server does not have.
    OtherProtocol(&'static str),
    /// A rule of the list.
    Entry(ServerProblem),
    /// A server of Koha that does not come (item 9h).
    Koha(ServerLeftOut),
}

/// One server of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListLine {
    /// Its place among the servers of the file, from 1.
    pub number: usize,
    /// Its name as written.
    pub name: String,
    /// Its values as written, for the words of a refusal; empty for a server of Koha.
    pub cells: Cells,
    /// The server, listed and not in use, or why it cannot enter.
    pub entry: Result<ServerEntry, LineProblem>,
    /// What it loses, when it comes from Koha.
    pub notes: BTreeSet<ServerNote>,
}

/// A file as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListRead {
    /// Its servers, in its order.
    pub lines: Vec<ListLine>,
    /// The keys no server has, by name only: a password would be one.
    pub unknown: BTreeSet<String>,
}

/// Where a server of a file stands before the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// It can enter, by this name.
    New(String),
    /// The same server is in the list, by this name.
    Listed(String),
    /// The same server is earlier in the file, at this number.
    Repeated(usize),
    /// It cannot enter.
    Problem,
}

/// The list as a file, every server in its order.
#[must_use]
pub fn write_list(servers: &[SourceServer], format: ListFormat) -> String {
    let rows: Vec<Cells> = servers.iter().map(|server| cells(&server.entry)).collect();
    match format {
        ListFormat::Json => json(&rows),
        ListFormat::Csv => csv(&rows),
    }
}

/// `entries` in the JSON a list is written in, on one line.
#[must_use]
pub fn compact(entries: &[&ServerEntry]) -> String {
    let servers = entries.iter().map(|entry| object(&cells(entry))).collect();
    Value::Array(servers).to_string()
}

/// Reads what [`compact`] wrote. Its bytes have no limit of their own, because the servers
/// of a file within the limit may take more in this format.
///
/// # Errors
///
/// [`ListUnreadable`] when it is no list of servers.
pub fn read_compact(text: &str) -> Result<ListRead, ListUnreadable> {
    let list: Value =
        serde_json::from_str(text).map_err(|error| ListUnreadable::Broken(as_u64(error.line())))?;
    read_rows(servers_of(&list)?)
}

/// The values of a server, without the ones its protocol does not have.
fn cells(entry: &ServerEntry) -> Cells {
    let mut cells = Cells::new();
    let mut put = |key: &str, value: String| cells.insert(key.to_owned(), value);
    put("name", entry.name.clone());
    put("kind", entry.access.kind().to_owned());
    put("records", entry.records.as_str().to_owned());
    put("state", entry.state.as_str().to_owned());
    put("timeout_seconds", entry.timeout_seconds.to_string());
    if let Some(country) = &entry.country {
        put("country", country.clone());
    }
    for (key, text) in [("group", &entry.login.group), ("login", &entry.login.name)] {
        if !text.is_empty() {
            put(key, text.clone());
        }
    }
    if entry.login.password != PasswordState::None {
        put(NEEDS_PASSWORD, true.to_string());
    }
    match &entry.access {
        ServerAccess::Sru(sru) => {
            put("url", sru.url.clone());
            put("version", sru.version.as_str().to_owned());
            put("record_schema", sru.record_schema.clone());
            for (field, index) in &sru.fields {
                put(&format!("{INDEX}{}", field.name()), index.clone());
            }
        }
        ServerAccess::Z3950(z3950) => {
            put("host", z3950.host.clone());
            put("port", z3950.port.to_string());
            put("database", z3950.databases.join(","));
            put("syntax", z3950.syntax.as_str().to_owned());
            put("encoding", z3950.charset.as_str().to_owned());
            if !z3950.query.every.is_empty() {
                put("attributes", z3950.query.every.to_string());
            }
            for (field, attributes) in &z3950.query.fields {
                put(&format!("{INDEX}{}", field.name()), attributes.to_string());
            }
        }
    }
    cells
}

/// A server as a JSON object, with its search fields under `fields` and its numbers as numbers.
fn object(cells: &Cells) -> Value {
    let mut object = Map::new();
    for key in KEYS {
        if let Some(value) = cells.get(key) {
            let value = match key {
                "port" | "timeout_seconds" => value.parse::<u64>().ok().map(Value::from),
                NEEDS_PASSWORD => value.parse::<bool>().ok().map(Value::from),
                _ => None,
            }
            .unwrap_or_else(|| value.clone().into());
            object.insert(key.to_owned(), value);
        }
    }
    let fields: Map<String, Value> = cells
        .iter()
        .filter_map(|(key, index)| {
            let field = key.strip_prefix(INDEX)?.to_owned();
            Some((field, index.clone().into()))
        })
        .collect();
    if !fields.is_empty() {
        object.insert("fields".to_owned(), fields.into());
    }
    object.into()
}

fn json(rows: &[Cells]) -> String {
    let servers: Vec<Value> = rows.iter().map(object).collect();
    let file = serde_json::json!({ "servers": servers });
    format!("{file:#}\n")
}

/// UTF-8 with a byte order mark, so that spreadsheets read the accents, and lines ending
/// in CR LF (RFC 4180).
fn csv(rows: &[Cells]) -> String {
    let indexes = DraftField::ALL.map(|field| format!("{INDEX}{}", field.name()));
    let header: Vec<&str> = KEYS
        .into_iter()
        .chain(indexes.iter().map(String::as_str))
        .collect();
    let mut out = format!("\u{feff}{}\r\n", header.join(","));
    for row in rows {
        let line: Vec<String> = header
            .iter()
            .map(|key| csv_cell(row.get(*key).map_or("", String::as_str)))
            .collect();
        // Writing to a String cannot fail.
        write!(out, "{}\r\n", line.join(",")).unwrap_or_default();
    }
    out
}

/// Whether a spreadsheet would read `text` as a formula, quotes before it aside.
fn is_formula(text: &str) -> bool {
    text.trim_start_matches('\'').starts_with(FORMULA_STARTS)
}

fn csv_cell(text: &str) -> String {
    let text = if is_formula(text) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', '"', '\n', '\r', ';']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// Reads a list in any of its formats, told apart by what the file holds.
///
/// # Errors
///
/// [`ListUnreadable`] when no server can be told; a server with a problem is a line.
pub fn read_list(bytes: &[u8]) -> Result<ListRead, ListUnreadable> {
    if bytes.len() > MAX_LIST_BYTES {
        return Err(ListUnreadable::TooBig);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ListUnreadable::NotText)?;
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.contains('\0') {
        return Err(ListUnreadable::NotText);
    }
    if is_sql(text) {
        return read_sql(text);
    }
    if text.starts_with(['{', '[']) {
        let file: Value = serde_json::from_str(text)
            .map_err(|error| ListUnreadable::Broken(as_u64(error.line())))?;
        return read_rows(servers_of(&file)?);
    }
    if let Some(rows) = table(text)? {
        return read_rows(rows);
    }
    let file: Value = serde_norway::from_str(text).map_err(|error| {
        let line = error.location().map_or(1, |at| at.line());
        ListUnreadable::Broken(as_u64(line))
    })?;
    read_rows(servers_of(&file)?)
}

fn as_u64(line: usize) -> u64 {
    u64::try_from(line).unwrap_or(u64::MAX)
}

/// Whether the text is SQL that fills Koha's table.
fn is_sql(text: &str) -> bool {
    text.contains("z3950servers")
        && text.lines().any(|line| {
            line.trim_start()
                .to_ascii_uppercase()
                .starts_with("INSERT INTO")
        })
}

fn read_sql(text: &str) -> Result<ListRead, ListUnreadable> {
    let servers = koha_servers(text.as_bytes()).map_err(|error| {
        let before = usize::try_from(error.offset).unwrap_or(usize::MAX);
        let ends = text.bytes().take(before).filter(|byte| *byte == b'\n');
        ListUnreadable::Broken(as_u64(ends.count() + 1))
    })?;
    if servers.is_empty() {
        return Err(ListUnreadable::NoServers);
    }
    if servers.len() > MAX_LIST_SERVERS {
        return Err(ListUnreadable::TooMany);
    }
    let lines = servers
        .into_iter()
        .enumerate()
        .map(|(at, server)| koha_line(at + 1, server))
        .collect();
    Ok(ListRead {
        lines,
        unknown: BTreeSet::new(),
    })
}

/// A server of Koha, which enters as any other of a file: not in use.
fn koha_line(number: usize, server: KohaServer) -> ListLine {
    let (entry, notes) = match server.read {
        Ok((entry, notes)) => {
            let state = ServerState::Listed;
            (Ok(ServerEntry { state, ..entry }), notes)
        }
        Err(why) => (Err(LineProblem::Koha(why)), BTreeSet::new()),
    };
    ListLine {
        number,
        name: server.name,
        cells: Cells::new(),
        entry,
        notes,
    }
}

/// The rows of a CSV file whose first line names the columns; `None` when it is no such
/// file.
fn table(text: &str) -> Result<Option<Vec<Cells>>, ListUnreadable> {
    let first = text.lines().next().unwrap_or_default();
    let names_a_server = |delimiter: &Delimiter| {
        let delimiter = char::from(delimiter.byte());
        first.contains(delimiter)
            && first.split(delimiter).any(|name| {
                let name = name.trim().trim_matches('"').to_ascii_lowercase();
                matches!(name.as_str(), "name" | "servername")
            })
    };
    let Some(delimiter) = [Delimiter::Comma, Delimiter::Semicolon, Delimiter::Tab]
        .into_iter()
        .find(names_a_server)
    else {
        return Ok(None);
    };
    let broken = |error: TableError| ListUnreadable::Broken(error.row);
    let mut reader =
        TableReader::new(text.as_bytes(), delimiter, Encoding::Utf8).map_err(broken)?;
    let Some(header) = reader.next() else {
        return Ok(None);
    };
    let header: Vec<String> = header
        .map_err(broken)?
        .cells
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let mut rows = Vec::new();
    for row in reader {
        let cells = row.map_err(broken)?.cells;
        if cells.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        if rows.len() == MAX_LIST_SERVERS {
            return Err(ListUnreadable::TooMany);
        }
        let cells = cells.iter().map(|cell| unguarded(cell).to_owned());
        rows.push(header.iter().cloned().zip(cells).collect());
    }
    Ok(Some(rows))
}

/// A cell without the quote that keeps a spreadsheet from reading a formula.
fn unguarded(cell: &str) -> &str {
    match cell.strip_prefix('\'') {
        Some(text) if is_formula(text) => text,
        _ => cell,
    }
}

/// The servers of a JSON or YAML file: a list of them, one under `servers`, or the sample
/// file of Koha, whose `tables` name `z3950servers` more than once.
fn servers_of(file: &Value) -> Result<Vec<Cells>, ListUnreadable> {
    let under = |key: &str| file.get(key).and_then(Value::as_array);
    let rows: Vec<&Value> = if let Some(rows) = file.as_array().or_else(|| under("servers")) {
        rows.iter().collect()
    } else if let Some(tables) = under("tables") {
        tables
            .iter()
            .filter_map(|table| table.get("z3950servers")?.get("rows")?.as_array())
            .flatten()
            .collect()
    } else {
        return Err(ListUnreadable::NoServers);
    };
    rows.into_iter()
        .map(|row| row.as_object().map(flat).ok_or(ListUnreadable::NoServers))
        .collect()
}

/// The values of an object as texts, its `fields` by their whole key.
fn flat(object: &Map<String, Value>) -> Cells {
    let mut cells = Cells::new();
    for (key, value) in object {
        let key = key.trim().to_ascii_lowercase();
        if let (Value::Object(fields), "fields") = (value, key.as_str()) {
            cells.extend(fields.iter().map(|(field, index)| {
                let field = field.trim().to_ascii_lowercase();
                (format!("{INDEX}{field}"), text(index))
            }));
        } else {
            cells.insert(key, text(value));
        }
    }
    cells
}

/// A value as text. The names of several databases may come as a list.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(values) => values.iter().map(text).collect::<Vec<_>>().join(","),
        Value::Bool(value) => u8::from(*value).to_string(),
        other => other.to_string(),
    }
}

fn read_rows(rows: Vec<Cells>) -> Result<ListRead, ListUnreadable> {
    if rows.is_empty() {
        return Err(ListUnreadable::NoServers);
    }
    if rows.len() > MAX_LIST_SERVERS {
        return Err(ListUnreadable::TooMany);
    }
    let mut read = ListRead::default();
    for (at, mut cells) in rows.into_iter().enumerate() {
        let number = at + 1;
        cells.retain(|_, value| !value.trim().is_empty());
        if cells.contains_key("servername") {
            read.lines.push(koha_line(number, koha_server(&cells)));
            continue;
        }
        cells.retain(|key, _| {
            let known = KEYS.contains(&key.as_str()) || index_of(key).is_some();
            if !known {
                read.unknown
                    .insert(key.chars().take(MAX_KEY_CHARS).collect());
            }
            known
        });
        read.lines.push(ListLine {
            number,
            name: cells.get("name").cloned().unwrap_or_default(),
            entry: entry(&cells),
            cells,
            notes: BTreeSet::new(),
        });
    }
    Ok(read)
}

/// The search field a key is about.
fn index_of(key: &str) -> Option<DraftField> {
    DraftField::from_name(key.strip_prefix(INDEX)?)
}

/// The value of `key` among those it takes, or its default when absent.
fn choice<T: Default>(
    cells: &Cells,
    key: &'static str,
    parse: fn(&str) -> Option<T>,
) -> Result<T, LineProblem> {
    cells.get(key).map_or_else(
        || Ok(T::default()),
        |value| parse(&value.trim().to_ascii_lowercase()).ok_or(LineProblem::Choice(key)),
    )
}

/// Refuses the first of `keys` that has a value.
fn none_of(cells: &Cells, keys: &[&'static str]) -> Result<(), LineProblem> {
    keys.iter()
        .find(|key| cells.contains_key(**key))
        .map_or(Ok(()), |key| Err(LineProblem::OtherProtocol(key)))
}

/// The server of `cells`, listed and not in use.
fn entry(cells: &Cells) -> Result<ServerEntry, LineProblem> {
    let value = |key: &str| cells.get(key).cloned().unwrap_or_default();
    let records = match cells.get("records") {
        None => ServerRecords::Bibliographic,
        Some(name) => ServerRecords::from_name(&name.trim().to_ascii_lowercase())
            .ok_or(LineProblem::Choice("records"))?,
    };
    let timeout_seconds = match cells.get("timeout_seconds") {
        None => DEFAULT_TIMEOUT_SECONDS,
        Some(seconds) => seconds.trim().parse().map_err(|_| LineProblem::Timeout)?,
    };
    let access = match value("kind").trim().to_ascii_lowercase().as_str() {
        "sru" => ServerAccess::Sru(sru(cells)?),
        "z3950" => ServerAccess::Z3950(z3950(cells)?),
        _ => return Err(LineProblem::Choice("kind")),
    };
    ServerEntry {
        name: value("name"),
        records,
        access,
        timeout_seconds,
        country: cells.get("country").cloned(),
        state: ServerState::Listed,
        login: ServerLogin {
            group: value("group"),
            name: value("login"),
            password: password(cells)?,
        },
        // An exception is given on the screen, never by a file (item 22).
        own_network: false,
    }
    .checked()
    .map_err(LineProblem::Entry)
}

/// Whether the server needs a password; a file never has it.
fn password(cells: &Cells) -> Result<PasswordState, LineProblem> {
    let needed = cells.get(NEEDS_PASSWORD).map(|value| value.trim());
    match needed.map(str::to_ascii_lowercase).as_deref() {
        None | Some("0" | "false" | "no") => Ok(PasswordState::None),
        Some("1" | "true" | "yes") => Ok(PasswordState::Needed),
        Some(_) => Err(LineProblem::Choice(NEEDS_PASSWORD)),
    }
}

fn sru(cells: &Cells) -> Result<SruAccess, LineProblem> {
    none_of(cells, &Z3950_KEYS)?;
    Ok(SruAccess {
        url: cells.get("url").cloned().unwrap_or_default(),
        version: choice(cells, "version", SruVersion::from_name)?,
        record_schema: cells
            .get("record_schema")
            .cloned()
            .unwrap_or_else(|| "marcxml".to_owned()),
        fields: cells
            .iter()
            .filter_map(|(key, index)| Some((index_of(key)?, index.clone())))
            .collect(),
    })
}

fn z3950(cells: &Cells) -> Result<Z3950Access, LineProblem> {
    none_of(cells, &SRU_KEYS)?;
    let databases = cells.get("database").map_or("", String::as_str);
    Ok(Z3950Access {
        host: cells.get("host").cloned().unwrap_or_default(),
        port: match cells.get("port") {
            None => DEFAULT_Z3950_PORT,
            Some(port) => port.trim().parse().map_err(|_| LineProblem::Port)?,
        },
        databases: databases.split(',').map(str::to_owned).collect(),
        syntax: choice(cells, "syntax", RecordSyntax::from_name)?,
        charset: choice(cells, "encoding", RecordCharset::from_name)?,
        query: QuerySettings::read(
            cells.get("attributes").map_or("", String::as_str),
            cells
                .iter()
                .filter_map(|(key, own)| Some((index_of(key)?, own.as_str()))),
        )
        .map_err(LineProblem::Entry)?,
    })
}

/// Where each server of a file stands before the servers already listed, in the order of
/// the file, with the name each new one gets when its own is taken (items 7a and 9b).
#[must_use]
pub fn standings(lines: &[ListLine], servers: &[SourceServer]) -> Vec<Standing> {
    let mut names: BTreeSet<(&'static str, String)> = servers
        .iter()
        .map(|server| (server.entry.access.kind(), server.entry.name.clone()))
        .collect();
    let mut before: Vec<(usize, &ServerEntry)> = Vec::new();
    lines
        .iter()
        .map(|line| {
            let Ok(entry) = &line.entry else {
                return Standing::Problem;
            };
            if let Some(listed) = servers.iter().find(|s| s.entry.is_same_server(entry)) {
                return Standing::Listed(listed.entry.name.clone());
            }
            if let Some((number, _)) = before.iter().find(|(_, one)| one.is_same_server(entry)) {
                return Standing::Repeated(*number);
            }
            before.push((line.number, entry));
            let kind = entry.access.kind();
            let name = entry.free_name(|name| names.contains(&(kind, name.to_owned())));
            names.insert((kind, name.clone()));
            Standing::New(name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_servers::ServerId;

    fn z3950(name: &str) -> ServerEntry {
        ServerEntry {
            name: name.to_owned(),
            records: ServerRecords::Bibliographic,
            access: ServerAccess::Z3950(Z3950Access {
                host: "z.example.org".to_owned(),
                port: 7090,
                databases: vec!["livros".to_owned(), "teses".to_owned()],
                syntax: RecordSyntax::Unimarc,
                charset: RecordCharset::Iso5426,
                query: QuerySettings::read("4=1", [(DraftField::Isbn, "1=7")]).unwrap(),
            }),
            timeout_seconds: 25,
            country: Some("BR".to_owned()),
            state: ServerState::Listed,
            login: ServerLogin {
                group: "g".to_owned(),
                name: "library".to_owned(),
                password: PasswordState::Needed,
            },
            own_network: false,
        }
    }

    fn sru(name: &str) -> ServerEntry {
        ServerEntry {
            name: name.to_owned(),
            records: ServerRecords::Authority,
            access: ServerAccess::Sru(SruAccess {
                url: "https://sru.example.org/aut".to_owned(),
                version: SruVersion::V2_0,
                record_schema: "marcxml".to_owned(),
                fields: [
                    (DraftField::Any, "cql.any".to_owned()),
                    (DraftField::PersonalName, "local.pn".to_owned()),
                ]
                .into(),
            }),
            timeout_seconds: 10,
            country: None,
            state: ServerState::Listed,
            login: ServerLogin::default(),
            own_network: false,
        }
    }

    fn listed(entries: Vec<ServerEntry>) -> Vec<SourceServer> {
        (1..)
            .zip(entries)
            .map(|(id, entry)| SourceServer {
                id: ServerId(id),
                row_version: 1,
                entry,
            })
            .collect()
    }

    fn read(text: &str) -> ListRead {
        read_list(text.as_bytes()).unwrap()
    }

    fn entries(read: &ListRead) -> Vec<ServerEntry> {
        let entry = |line: &ListLine| line.entry.clone().unwrap();
        read.lines.iter().map(entry).collect()
    }

    fn problem(text: &str) -> LineProblem {
        let read = read(text);
        read.lines[0].entry.clone().unwrap_err()
    }

    #[test]
    fn a_list_comes_back_equal_in_both_formats_and_never_in_use() {
        let mut first = z3950("São Paulo; \"central\", térreo");
        let second = sru("=Autoridades");
        let third = sru("'-aspas");
        let expected = [first.clone(), second.clone(), third.clone()];
        first.state = ServerState::InUse;
        first.login.password = PasswordState::Kept("0123abcd".to_owned());
        let servers = listed(vec![first, second, third]);
        for format in [ListFormat::Json, ListFormat::Csv] {
            let read = read(&write_list(&servers, format));
            assert_eq!(entries(&read), expected, "{format:?}");
            assert!(read.unknown.is_empty());
            assert!(!write_list(&servers, format).contains("0123abcd"));
        }
        let one_line = compact(&expected.iter().collect::<Vec<_>>());
        assert!(!one_line.contains('\n'));
        assert_eq!(entries(&read_compact(&one_line).unwrap()), expected);
    }

    #[test]
    fn a_spreadsheet_never_reads_a_name_as_a_formula() {
        let file = write_list(&listed(vec![sru("=1+1"), sru("@x")]), ListFormat::Csv);
        assert!(file.contains("\r\n'=1+1,sru,"), "{file}");
        assert!(file.contains("\r\n'@x,sru,"), "{file}");
    }

    #[test]
    fn a_csv_may_use_semicolons_and_leave_out_what_has_a_default() {
        let read = read("\u{feff}Name;Kind;Host;Database\r\nA;Z3950;z.example.org;x\r\n;;;\r\n");
        let [server] = &entries(&read)[..] else {
            panic!("one server");
        };
        assert_eq!(server.timeout_seconds, DEFAULT_TIMEOUT_SECONDS);
        assert_eq!(server.records, ServerRecords::Bibliographic);
        let ServerAccess::Z3950(access) = &server.access else {
            panic!("a Z39.50 server");
        };
        assert_eq!(access.port, DEFAULT_Z3950_PORT);
        assert_eq!(access.syntax, RecordSyntax::Usmarc);
    }

    #[test]
    fn yaml_is_read_with_its_numbers_and_lists() {
        let read = read(concat!(
            "servers:\n",
            "  - name: Example\n",
            "    kind: sru\n",
            "    records: authority\n",
            "    url: https://sru.example.org/aut\n",
            "    version: 2.0\n",
            "    country: NO\n",
            "    fields: {any: cql.any}\n",
            "  - {name: Other, kind: z3950, host: z.example.org, database: [a, b], port: 210}\n",
        ));
        let [first, second] = &entries(&read)[..] else {
            panic!("two servers");
        };
        assert_eq!(first.country.as_deref(), Some("NO"));
        let (ServerAccess::Sru(first), ServerAccess::Z3950(second)) =
            (&first.access, &second.access)
        else {
            panic!("one of each protocol");
        };
        assert_eq!(first.version, SruVersion::V2_0);
        assert_eq!(first.fields[&DraftField::Any], "cql.any");
        assert_eq!(second.databases, ["a", "b"]);
    }

    /// The shape of `installer/data/mysql/*/sample_z3950_servers.yml`.
    #[test]
    fn the_sample_file_of_koha_is_read_by_the_rules_of_the_switch() {
        let read = read(concat!(
            "description:\n  - \"Samples\"\n",
            "tables:\n",
            "  - z3950servers:\n",
            "      translatable: []\n",
            "      rows:\n",
            "        - host: \"z.example.org\"\n",
            "          port: 210\n",
            "          db: \"a+b\"\n",
            "          userid: \"guest\"\n",
            "          password: \"hush\"\n",
            "          servername: \"EXAMPLE\"\n",
            "          checked: 1\n",
            "          syntax: \"USMARC\"\n",
            "          encoding: \"utf8\"\n",
            "          recordtype: \"biblio\"\n",
        ));
        let line = &read.lines[0];
        assert_eq!(line.notes, [ServerNote::Password].into());
        assert!(line.cells.is_empty());
        let entry = line.entry.clone().unwrap();
        assert_eq!(
            (&*entry.name, entry.state),
            ("EXAMPLE", ServerState::Listed)
        );
        assert!(!format!("{read:?}").contains("hush"));
    }

    #[test]
    fn the_sql_of_koha_is_read_alone_or_among_other_tables() {
        let read = read(concat!(
            "-- MariaDB dump\n",
            "CREATE TABLE `borrowers` (`surname` text);\n",
            "INSERT INTO `borrowers` VALUES ('Nobody');\n",
            "CREATE TABLE `z3950servers` (`id` int, `host` text, `port` int, `db` text, ",
            "`servername` text, `checked` int, `rank` int, `syntax` text, `servertype` text, ",
            "`recordtype` text);\n",
            "INSERT INTO `z3950servers` VALUES ",
            "(1,'z.example.org',210,'a','Second',1,2,'USMARC','zed','biblio'),",
            "(2,'z.example.org',210,'b','First',1,1,'USMARC','zed','biblio'),",
            "(3,'z.example.org',210,'c','Third',1,3,'SUTRS','zed','biblio');\n",
        ));
        let names: Vec<&str> = read.lines.iter().map(|line| &*line.name).collect();
        assert_eq!(names, ["First", "Second", "Third"]);
        assert_eq!(
            read.lines[0].entry.as_ref().unwrap().state,
            ServerState::Listed
        );
        assert_eq!(
            read.lines[2].entry,
            Err(LineProblem::Koha(ServerLeftOut::Format))
        );
    }

    #[test]
    fn a_key_no_server_has_is_named_without_its_value() {
        let read = read("name,kind,host,database,password\nA,z3950,z.example.org,x,hush\n");
        assert!(read.lines[0].entry.is_ok());
        assert_eq!(read.unknown, ["password".to_owned()].into());
        assert!(!format!("{read:?}").contains("hush"));
    }

    #[test]
    fn each_problem_of_a_line_is_told_apart() {
        let z3950 = |more: &str| {
            problem(&format!(
                "- {{name: A, kind: z3950, host: z.example.org, database: x{more}}}"
            ))
        };
        assert_eq!(problem("- {name: A}"), LineProblem::Choice("kind"));
        assert_eq!(problem("- {kind: ftp}"), LineProblem::Choice("kind"));
        assert_eq!(z3950(", records: both"), LineProblem::Choice("records"));
        assert_eq!(z3950(", syntax: sutrs"), LineProblem::Choice("syntax"));
        assert_eq!(z3950(", encoding: latin1"), LineProblem::Choice("encoding"));
        assert_eq!(z3950(", port: 70000"), LineProblem::Port);
        assert_eq!(
            z3950(", needs_password: hush"),
            LineProblem::Choice("needs_password")
        );
        assert_eq!(
            problem("- {name: A, kind: sru, url: 'http://a', group: g}"),
            LineProblem::OtherProtocol("group")
        );
        assert_eq!(z3950(", timeout_seconds: soon"), LineProblem::Timeout);
        assert_eq!(
            z3950(", url: 'http://a'"),
            LineProblem::OtherProtocol("url")
        );
        assert_eq!(
            z3950(", fields: {any: x}"),
            LineProblem::Entry(ServerProblem::Attributes {
                field: Some(DraftField::Any),
                written: "x".to_owned()
            })
        );
        assert_eq!(
            problem("- {name: A, kind: sru, url: 'http://a.example.org/', port: 1}"),
            LineProblem::OtherProtocol("port")
        );
        assert_eq!(
            problem("- {kind: z3950, host: z.example.org, database: x}"),
            LineProblem::Entry(ServerProblem::Name)
        );
    }

    #[test]
    fn a_file_that_is_no_list_is_refused_whole() {
        let refused = |bytes: &[u8]| read_list(bytes).unwrap_err();
        assert_eq!(
            refused(&vec![b' '; MAX_LIST_BYTES + 1]),
            ListUnreadable::TooBig
        );
        assert_eq!(
            refused(b"name,kind\n\xff\xfe,sru\n"),
            ListUnreadable::NotText
        );
        assert_eq!(refused(b""), ListUnreadable::NoServers);
        assert_eq!(refused(b"Dear library,"), ListUnreadable::NoServers);
        assert_eq!(refused(b"name,kind\n"), ListUnreadable::NoServers);
        assert_eq!(refused(b"{\"other\": []}"), ListUnreadable::NoServers);
        assert_eq!(refused(b"[1]"), ListUnreadable::NoServers);
        assert_eq!(refused(b"[\n{\"name\":}]"), ListUnreadable::Broken(2));
        assert_eq!(
            refused(b"name,kind\nA,sru\n\"B,sru\n"),
            ListUnreadable::Broken(3)
        );
        let long = format!("[{}]", vec!["{}"; MAX_LIST_SERVERS + 1].join(","));
        assert_eq!(refused(long.as_bytes()), ListUnreadable::TooMany);
        let sql = b"INSERT INTO `z3950servers`\nVALUES (1,'a');";
        assert!(matches!(refused(sql), ListUnreadable::Broken(_)));
    }

    /// A few lines whose aliases would unfold into billions of names.
    #[test]
    fn a_yaml_that_unfolds_without_end_is_refused() {
        let mut text = "- &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..12 {
            let before = vec![format!("*a{}", level - 1); 10].join(", ");
            text = format!("{text}- &a{level} [{before}]\n");
        }
        let refused = read_list(text.as_bytes()).unwrap_err();
        assert!(matches!(refused, ListUnreadable::Broken(_)), "{refused:?}");
    }

    #[test]
    fn a_line_is_new_listed_repeated_or_a_problem() {
        let mut renamed = z3950("Another name");
        renamed.timeout_seconds = 60;
        let mut other = z3950("Example");
        if let ServerAccess::Z3950(access) = &mut other.access {
            access.port = 211;
        }
        let mut again = other.clone();
        again.name = "Again".to_owned();
        let kept = [renamed, other.clone(), again];
        let text = compact(&kept.iter().collect::<Vec<_>>());
        let mut lines = read(&text).lines;
        lines.extend(read("[{\"name\":\"B\"}]").lines);
        assert_eq!(
            standings(&lines, &listed(vec![z3950("Example")])),
            [
                Standing::Listed("Example".to_owned()),
                Standing::New("Example (2)".to_owned()),
                Standing::Repeated(2),
                Standing::Problem,
            ]
        );
    }
}
