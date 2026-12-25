// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the page of a directory: the rows of its tables that give the host, the port and
//! the database of a server (docs/specs/catalog/copy-cataloging.md, item 36a).

use std::cell::RefCell;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

use super::{Published, country_of};
use crate::source_servers::{
    DEFAULT_TIMEOUT_SECONDS, MAX_NAME_CHARS, QuerySettings, RecordCharset, RecordSyntax,
    ServerAccess, ServerEntry, ServerLogin, ServerRecords, ServerState, Z3950Access,
};

/// Most servers read of a page.
pub const MAX_PAGE_SERVERS: usize = 5_000;

/// What a row says of a server that is not open to anyone. Such a server is not asked.
const CLOSED: [&str; 6] = [
    "restrict",
    "user id",
    "userid",
    "password",
    "login",
    "authenticat",
];

/// The servers in the tables of `html`, the page at `place`: each row of a table whose
/// first line names an address, a port and a database. A row that says the access is
/// restricted is left out, and so is one whose values are no address.
#[must_use]
pub fn read_directory(html: &str, place: &str) -> Vec<Published> {
    let mut columns: Option<Columns> = None;
    let mut found = Vec::new();
    for row in rows(html) {
        let Row::Cells(cells) = row else {
            // Each table names its own columns.
            columns = None;
            continue;
        };
        if let Some(named) = Columns::of(&cells) {
            columns = Some(named);
        } else if let Some(entry) = columns.as_ref().and_then(|columns| columns.server(&cells)) {
            found.push(Published {
                entry,
                place: place.to_owned(),
            });
            if found.len() == MAX_PAGE_SERVERS {
                break;
            }
        }
    }
    found
}

/// Where a table has what makes a server.
struct Columns {
    name: Option<usize>,
    host: usize,
    port: usize,
    database: usize,
}

impl Columns {
    /// The columns named in `cells`, when it is the first line of a table of servers.
    fn of(cells: &[String]) -> Option<Self> {
        let names: Vec<String> = cells.iter().map(|cell| cell.to_lowercase()).collect();
        let at = |known: &[&str]| {
            known
                .iter()
                .find_map(|known| names.iter().position(|name| name == known))
        };
        let host = at(&[
            "address",
            "host address",
            "hostname",
            "host name",
            "server",
            "host",
        ])?;
        Some(Self {
            // In a table with an address, "Host" is the library that has the server.
            name: at(&["name", "library", "institution", "host"]).filter(|name| *name != host),
            host,
            port: at(&["port"])?,
            database: at(&["database", "database name", "db"])?,
        })
    }

    fn server(&self, cells: &[String]) -> Option<ServerEntry> {
        let said = cells.join(" ").to_lowercase();
        if CLOSED.iter().any(|closed| said.contains(closed)) {
            return None;
        }
        let cell = |at: usize| cells.get(at).map(String::as_str);
        let host = cell(self.host)?;
        let name = self.name.and_then(cell).filter(|name| !name.is_empty());
        let port = cell(self.port)?.parse().ok()?;
        let mut entry = z3950(name.unwrap_or(host), host, port, cell(self.database)?)?;
        if said.contains("authorit") {
            entry.records = ServerRecords::Authority;
        }
        Some(entry)
    }
}

/// A Z39.50 server with the usual settings, when the values are those of one.
pub(super) fn z3950(name: &str, host: &str, port: u16, database: &str) -> Option<ServerEntry> {
    // A name alone, without a dot, is a machine of some network and not a published one.
    if !host.contains('.') || database.is_empty() {
        return None;
    }
    let entry = ServerEntry {
        name: name.chars().take(MAX_NAME_CHARS).collect(),
        records: ServerRecords::Bibliographic,
        access: ServerAccess::Z3950(Z3950Access {
            host: host.to_owned(),
            port,
            databases: vec![database.to_owned()],
            syntax: RecordSyntax::default(),
            charset: RecordCharset::default(),
            query: QuerySettings::default(),
        }),
        timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
        country: country_of(host),
        state: ServerState::Listed,
        login: ServerLogin::default(),
        own_network: false,
    };
    entry.checked().ok()
}

/// A line of a table, or the start of another table.
enum Row {
    Start,
    Cells(Vec<String>),
}

#[derive(Default)]
struct Reading {
    rows: Vec<Row>,
    row: Option<Vec<String>>,
    cell: Option<String>,
}

impl Reading {
    fn end_cell(&mut self) {
        if let (Some(cell), Some(row)) = (self.cell.take(), self.row.as_mut()) {
            row.push(cell.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }

    fn end_row(&mut self) {
        self.end_cell();
        if let Some(row) = self.row.take() {
            self.rows.push(Row::Cells(row));
        }
    }

    fn tag(&mut self, kind: TagKind, name: &str) {
        match (kind, name) {
            (TagKind::StartTag, "table") => {
                self.end_row();
                self.rows.push(Row::Start);
            }
            (TagKind::EndTag, "table" | "tr") => self.end_row(),
            (TagKind::StartTag, "tr") => {
                self.end_row();
                self.row = Some(Vec::new());
            }
            (TagKind::StartTag, "td" | "th") => {
                self.end_cell();
                self.cell = Some(String::new());
            }
            (TagKind::EndTag, "td" | "th") => self.end_cell(),
            // A line break parts two words.
            (TagKind::StartTag, "br" | "p" | "div" | "li") => self.text(" "),
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(cell) = self.cell.as_mut() {
            cell.push_str(text);
        }
    }
}

struct Sink(RefCell<Reading>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut reading = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) => reading.tag(tag.kind, &tag.name),
            Token::CharacterTokens(text) => reading.text(&text),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn rows(html: &str) -> Vec<Row> {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(Sink(RefCell::default()), TokenizerOpts::default());
    // The sink never answers `Script`, so one feed reads the whole input.
    let _done = tokenizer.feed(&input);
    tokenizer.end();
    let mut reading = tokenizer.sink.0.into_inner();
    reading.end_row();
    reading.rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<h1>K</h1><p>elsewhere.example.org 210 none</p>
      <table><thead><tr><th><font>Host</font></th><th>Target</th><th>Address </th>
        <th>Port</th><th>Database </th><th>Notes</th></tr></thead><tbody>
      <tr><td><font>K&aring;ge bibliotek<br>(Swed.)</font></td><td>Library Catalog</td>
        <td> z3950.example.se</td><td>210</td><td>libr</td><td></td></tr>
      <tr><td>Kansas College</td><td>Library Catalog</td><td>lib.example.edu</td><td>7090</td>
        <td>voyager</td><td>Access restricted by IP address.</td></tr>
      <tr><td>Keys</td><td>Authority File</td><td>keys.example.org<td>9945<td>auth
      <tr><td>Kilo</td><td>Library Catalog</td><td>kilo</td><td>210</td><td>x</td></tr>
      <tr><td>Lima</td><td>Library Catalog</td><td>lima.example.org</td><td>n/a</td><td>x</td></tr>
      </tbody></table>
      <table><tr><td>Mike</td><td></td><td>mike.example.org</td><td>210</td><td>x</td></tr></table>
      <table><tr><th>Hostname</th><th>Port</th><th>Database name</th></tr>
        <tr><td>nov.example.org</td><td>210</td><td>biblios</td></tr></table>";

    #[test]
    fn only_a_row_with_an_address_a_port_and_a_database_is_a_server() {
        let found = read_directory(PAGE, "https://directory.example/k");
        let texts: Vec<String> = found
            .iter()
            .map(|one| {
                assert_eq!(one.place, "https://directory.example/k");
                let ServerAccess::Z3950(z3950) = &one.entry.access else {
                    panic!("only Z39.50 here");
                };
                format!(
                    "{} {} {}:{}/{} {:?}",
                    one.entry.records.as_str(),
                    one.entry.name,
                    z3950.host,
                    z3950.port,
                    z3950.databases.join("+"),
                    one.entry.country
                )
            })
            .collect();
        assert_eq!(
            texts,
            [
                "bibliographic Kåge bibliotek (Swed.) z3950.example.se:210/libr Some(\"SE\")",
                "authority Keys keys.example.org:9945/auth None",
                "bibliographic nov.example.org nov.example.org:210/biblios None",
            ]
        );
        assert!(
            found
                .iter()
                .all(|one| one.entry.state == ServerState::Listed)
        );
    }
}
