// SPDX-License-Identifier: GPL-3.0-or-later
//! The text form of a `pg_dump` file (ADR 0047, decision 7; spec
//! `universal-import-v4.md`, "Text of a current `pg_dump`").
//!
//! Table declarations and `COPY ... FROM stdin` blocks are read. Every other
//! statement is stepped over whole and never run, so this module has to know
//! where a statement ends as `psql` does: a `;` inside a literal, a quoted
//! name, a dollar-quoted body, a comment, parentheses or the `BEGIN ATOMIC`
//! body of a function ends nothing. What could change the rows or how they
//! are read is refused by name instead of being stepped over.
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{BufRead, Read};

use super::{
    Inventory, InventoryError, MAX_HEADER, MAX_LINE, MAX_TABLES, Place, TableInventory, count_row,
    keyword, parse_copy, parse_declaration,
};

use crate::import::declared_keys::{self, Key};

type Reason = Cow<'static, str>;

/// Most words of a statement that are kept to tell what it is.
const MAX_WORDS: usize = 64;

/// Where the reading of a statement stands.
#[derive(Debug, Default, PartialEq, Eq)]
enum Inside {
    #[default]
    Code,
    /// `'...'`, where a backslash escapes only in the `E'...'` form.
    Literal { escapes: bool },
    /// `"..."`
    Name,
    /// `$tag$...$tag$`, with its whole delimiter.
    Dollar(String),
    /// `/* ... */`, which nests.
    Comment(usize),
}

/// One statement while its lines are read.
#[derive(Debug, Default)]
struct Statement {
    /// Its text without comments, up to [`MAX_HEADER`] bytes.
    text: Vec<u8>,
    /// Whether it has more text than that.
    long: bool,
    /// Its unquoted words outside parentheses, in lower case.
    words: Vec<String>,
    word: String,
    inside: Inside,
    /// Open parentheses.
    depth: usize,
    /// Open `BEGIN` and `CASE` in the body of a function.
    blocks: usize,
}

fn word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$') || !byte.is_ascii()
}

/// The delimiter of a dollar-quoted text that starts `rest`.
fn delimiter(rest: &[u8]) -> Option<&[u8]> {
    let tag = rest.strip_prefix(b"$")?;
    let end = tag.iter().position(|&byte| byte == b'$')?;
    let (name, _) = tag.split_at(end);
    let starts = name.first().is_none_or(|byte| !byte.is_ascii_digit());
    (starts && name.iter().all(|&byte| word_byte(byte)))
        .then(|| rest.get(..end + 2))
        .flatten()
}

impl Statement {
    fn is_empty(&self) -> bool {
        self.inside == Inside::Code && self.text.iter().all(u8::is_ascii_whitespace)
    }

    /// Whether its first words are `words`.
    fn starts(&self, words: &[&str]) -> bool {
        self.words.len() >= words.len() && self.words.iter().zip(words).all(|(a, b)| a == b)
    }

    fn declares_table(&self) -> bool {
        self.starts(&["create", "table"]) || self.starts(&["create", "unlogged", "table"])
    }

    /// Whether it makes a function, whose body may hold statements.
    fn makes_routine(&self) -> bool {
        let mut words = self.words.iter().map(String::as_str);
        if words.next() != Some("create") {
            return false;
        }
        let mut kind = words.next();
        if kind == Some("or") && words.next() == Some("replace") {
            kind = words.next();
        }
        matches!(kind, Some("function" | "procedure"))
    }

    fn keep(&mut self, bytes: &[u8]) {
        if self.text.len() + bytes.len() > MAX_HEADER {
            self.long = true;
        } else if !self.long {
            self.text.extend_from_slice(bytes);
        }
    }

    fn end_word(&mut self) {
        if self.word.is_empty() {
            return;
        }
        let word = std::mem::take(&mut self.word);
        if self.depth > 0 {
            return;
        }
        if self.makes_routine() {
            // As psql counts them: CASE matters only inside a body, since it
            // closes with END too.
            match word.as_str() {
                "begin" => self.blocks += 1,
                "case" if self.blocks > 0 => self.blocks += 1,
                "end" => self.blocks = self.blocks.saturating_sub(1),
                _ => {}
            }
        }
        if self.words.len() < MAX_WORDS {
            self.words.push(word);
        }
    }

    /// Reads `line` up to the end of this statement and gives what follows
    /// it, or `None` when the statement goes on.
    fn read<'l>(&mut self, line: &'l [u8]) -> Result<Option<&'l [u8]>, Reason> {
        let mut rest = line;
        while let Some((&byte, after)) = rest.split_first() {
            let taken = match &mut self.inside {
                Inside::Code => {
                    if byte == b';' && self.word_ends_statement() {
                        return Ok(Some(after));
                    }
                    self.code(byte, rest)?
                }
                Inside::Literal { escapes } => match (byte, after.first()) {
                    (b'\'', Some(b'\'')) => 2,
                    (b'\\', Some(_)) if *escapes => 2,
                    (b'\'', _) => {
                        self.inside = Inside::Code;
                        1
                    }
                    _ => 1,
                },
                Inside::Name => {
                    if byte == b'"' {
                        self.inside = Inside::Code;
                    }
                    1
                }
                Inside::Dollar(delimiter) => {
                    let length = delimiter.len();
                    if rest.starts_with(delimiter.as_bytes()) {
                        self.inside = Inside::Code;
                        length
                    } else {
                        1
                    }
                }
                Inside::Comment(open) => {
                    let taken = match rest {
                        [b'*', b'/', ..] => {
                            *open -= 1;
                            2
                        }
                        [b'/', b'*', ..] => {
                            *open += 1;
                            2
                        }
                        _ => 1,
                    };
                    if *open == 0 {
                        self.inside = Inside::Code;
                    }
                    rest = rest.get(taken..).unwrap_or_default();
                    continue;
                }
            };
            if taken == 0 {
                break;
            }
            let (part, next) = rest.split_at(taken.min(rest.len()));
            // A comment separates words and is no text of the statement.
            let part = match self.inside {
                Inside::Comment(_) => b" ",
                _ => part,
            };
            self.keep(part);
            rest = next;
        }
        self.end_line()
    }

    /// Ends the word before a `;` and says whether the statement ends there.
    fn word_ends_statement(&mut self) -> bool {
        self.end_word();
        self.depth == 0 && self.blocks == 0
    }

    /// One byte outside quotes and comments; gives how many were taken, zero
    /// for a comment that goes to the end of the line.
    fn code(&mut self, byte: u8, rest: &[u8]) -> Result<usize, Reason> {
        if byte == b'$'
            && self.word.is_empty()
            && let Some(tag) = delimiter(rest)
        {
            self.inside = Inside::Dollar(String::from_utf8_lossy(tag).into_owned());
            return Ok(tag.len());
        }
        if word_byte(byte) {
            // Longer than any word this module looks for is all the same.
            if self.word.len() < MAX_WORDS {
                self.word.push(char::from(byte.to_ascii_lowercase()));
            }
            return Ok(1);
        }
        let escapes = self.word == "e";
        self.end_word();
        match (byte, rest) {
            (_, [b'-', b'-', ..]) => return Ok(0),
            (_, [b'/', b'*', ..]) => {
                self.inside = Inside::Comment(1);
                return Ok(2);
            }
            (b'\'', _) => self.inside = Inside::Literal { escapes },
            (b'"', _) => self.inside = Inside::Name,
            (b'(', _) => self.depth += 1,
            (b')', _) => self.depth = self.depth.saturating_sub(1),
            (b'\\', _) => return Err(directive(rest)),
            (0, _) => return Err("unsupported control byte".into()),
            _ => {}
        }
        Ok(1)
    }

    fn end_line<'l>(&mut self) -> Result<Option<&'l [u8]>, Reason> {
        if self.inside == Inside::Code {
            self.end_word();
        }
        if self.is_empty() {
            self.text.clear();
        } else {
            self.keep(b"\n");
        }
        if self.long && (self.starts(&["copy"]) || self.declares_table()) {
            return Err("statement limit exceeded".into());
        }
        Ok(None)
    }
}

/// The refusal of a `psql` command, by its name.
fn directive(rest: &[u8]) -> Reason {
    let name: String = rest
        .iter()
        .skip(1)
        .take_while(|byte| byte.is_ascii_alphabetic())
        .take(16)
        .map(|&byte| char::from(byte))
        .collect();
    format!("unsupported psql command \\{name}").into()
}

/// Whether `line` only opens or closes the restricted mode of `psql`, which
/// `pg_dump` writes around a dump since August 2025.
fn restricts(line: &str) -> bool {
    line.split_once(' ')
        .is_some_and(|(command, _)| matches!(command, "\\restrict" | "\\unrestrict"))
}

/// What a statement is for this reader.
enum Meaning {
    Declaration(String),
    Rows(String, Vec<String>),
    LargeObject,
    Key(String, Key),
    Nothing,
}

/// Checks a `SET` for what changes how the dump is read.
pub(super) fn setting(sql: &str) -> Result<(), &'static str> {
    let lower = sql.to_ascii_lowercase();
    let mut rest = keyword(&lower, "set").ok_or("unsupported SQL statement")?;
    for scope in ["session", "local"] {
        rest = keyword(rest, scope).unwrap_or(rest);
    }
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(rest.len());
    let (name, value) = rest.split_at(end);
    let value = value.trim_start();
    let value = value
        .strip_prefix('=')
        .or_else(|| keyword(value, "to"))
        .unwrap_or(value)
        .trim()
        .trim_matches('\'');
    match (name, value) {
        ("client_encoding" | "names", "utf8" | "utf-8" | "unicode")
        | ("standard_conforming_strings", "on" | "true")
        | ("search_path", "") => Ok(()),
        ("client_encoding" | "names", _) => Err("only UTF-8 dumps are supported"),
        ("standard_conforming_strings", _) => {
            Err("standard_conforming_strings must be on; literals would read differently")
        }
        ("search_path", _) => {
            Err("unsupported search_path; tables must be named with their schema")
        }
        _ => Ok(()),
    }
}

/// What follows the name in `ALTER TABLE name ...` or `ALTER SCHEMA name ...`.
fn alteration(sql: &str) -> Option<String> {
    let lower = sql.to_ascii_lowercase();
    let rest = keyword(&lower, "alter")?;
    let mut rest = keyword(rest, "table").or_else(|| keyword(rest, "schema"))?;
    if let Some(name) = keyword(rest, "if").and_then(|rest| keyword(rest, "exists")) {
        rest = name;
    }
    rest = keyword(rest, "only").unwrap_or(rest);
    let mut quoted = false;
    let end = rest.find(|c: char| {
        quoted ^= c == '"';
        !quoted && c.is_whitespace()
    })?;
    rest.get(end..).map(|action| action.trim_start().to_owned())
}

fn meaning(statement: &Statement, tables: bool) -> Result<Meaning, Reason> {
    let sql = String::from_utf8_lossy(&statement.text);
    let sql = sql.trim();
    let words: Vec<_> = statement.words.iter().map(String::as_str).collect();
    let nothing = Ok(Meaning::Nothing);
    match words.as_slice() {
        ["copy", ..] => {
            let (name, columns) = parse_copy(sql)?;
            Ok(Meaning::Rows(name, columns))
        }
        ["create", ..] if statement.declares_table() => {
            // A query would give the table rows that the dump does not hold.
            if words.contains(&"as") {
                return Err("unsupported table declaration".into());
            }
            Ok(Meaning::Declaration(parse_declaration(sql)?))
        }
        ["insert", ..] => {
            Err("rows written as INSERT are not supported; use pg_dump without --inserts".into())
        }
        ["update", "pg_catalog", ..] | ["delete", "from", "pg_catalog", ..] => nothing,
        [
            command @ ("update" | "delete" | "merge" | "truncate" | "with" | "do" | "call"
            | "execute" | "rollback" | "abort"),
            ..,
        ] => Err(format!(
            "unsupported SQL statement {}, which could change rows",
            command.to_ascii_uppercase()
        )
        .into()),
        ["select", "pg_catalog", "lo_create", ..] => Ok(Meaning::LargeObject),
        ["select", "pg_catalog", "set_config", ..] => {
            if sql.eq_ignore_ascii_case("select pg_catalog.set_config('search_path', '', false)") {
                nothing
            } else {
                Err("unsupported set_config".into())
            }
        }
        ["select", "pg_catalog", ..] | ["select", "from", "pg_catalog", ..] => nothing,
        ["select" | "values" | "table", ..] => Err("unsupported query".into()),
        ["set", ..] if statement.long => Err("statement limit exceeded".into()),
        ["set", ..] => setting(sql)
            .map(|()| Meaning::Nothing)
            .map_err(Reason::from),
        ["reset", what, ..] if !matches!(*what, "session" | "role") => {
            Err("unsupported RESET".into())
        }
        ["alter", "table" | "schema", ..] => match alteration(sql) {
            Some(action) if action.starts_with("rename") || action.starts_with("set schema") => {
                Err("unsupported change of a table's name".into())
            }
            _ if statement.long => nothing,
            _ => Ok(declared_keys::altered(sql)
                .map_or(Meaning::Nothing, |(table, key)| Meaning::Key(table, key))),
        },
        ["drop", "table" | "schema" | "owned" | "database", ..] if tables => {
            Err("unsupported DROP after a table".into())
        }
        _ => nothing,
    }
}

pub(super) fn scan(
    mut input: impl BufRead,
    byte_limit: usize,
    mut row: impl FnMut(&str, &[String], &[u8]) -> Result<(), &'static str>,
) -> Result<Inventory, InventoryError> {
    let mut dump = Dump::default();
    let mut line = Vec::new();
    let mut bytes = 0;
    let mut number = 0;
    loop {
        number += 1;
        let error = |reason: Reason| InventoryError {
            place: Place::Line(number),
            reason,
        };
        line.clear();
        let limit = MAX_LINE.min(byte_limit - bytes) + 1;
        let read = (&mut input)
            .take(limit as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| error("input interrupted".into()))?;
        if read == 0 {
            return dump.end().map_err(error);
        }
        bytes += read;
        if read >= limit {
            return Err(error("source or line limit exceeded".into()));
        }
        let content = line.strip_suffix(b"\n").unwrap_or(&line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        if let Some((name, table)) = &mut dump.active {
            if content == br"\." {
                dump.close();
            } else {
                count_row(table, content).map_err(|reason| error(reason.into()))?;
                row(name, &table.columns, content).map_err(|reason| error(reason.into()))?;
            }
        } else {
            dump.sql(content).map_err(error)?;
        }
    }
}

/// What was read of a dump so far.
#[derive(Default)]
struct Dump {
    tables: BTreeMap<String, TableInventory>,
    large_objects: u64,
    /// The table whose rows are being read.
    active: Option<(String, TableInventory)>,
    statement: Statement,
}

impl Dump {
    fn close(&mut self) {
        if let Some((name, table)) = self.active.take() {
            self.tables.insert(name, table);
        }
    }

    fn end(self) -> Result<Inventory, Reason> {
        if self.active.is_some() || !self.statement.is_empty() {
            return Err("unexpected end of input".into());
        }
        if self.tables.is_empty() {
            return Err("no supported table declaration or COPY block".into());
        }
        Ok(Inventory {
            tables: self.tables,
            large_objects: self.large_objects,
        })
    }

    /// Reads a line outside a COPY block.
    fn sql(&mut self, content: &[u8]) -> Result<(), Reason> {
        let text = std::str::from_utf8(content).map_err(|_| "invalid SQL header encoding")?;
        if self.statement.is_empty() && restricts(text) {
            return Ok(());
        }
        let mut rest = content;
        while let Some(after) = self.statement.read(rest)? {
            let statement = std::mem::take(&mut self.statement);
            self.take(&statement)?;
            rest = after;
            // The rows start on the next line.
            if self.active.is_some() {
                return if rest.iter().all(u8::is_ascii_whitespace) {
                    Ok(())
                } else {
                    Err("text after COPY FROM stdin".into())
                };
            }
        }
        Ok(())
    }

    fn take(&mut self, statement: &Statement) -> Result<(), Reason> {
        let name = match meaning(statement, !self.tables.is_empty())? {
            Meaning::Nothing => return Ok(()),
            Meaning::LargeObject => {
                self.large_objects += 1;
                return Ok(());
            }
            Meaning::Key(table, key) => {
                if let Some(table) = self.tables.get_mut(&table) {
                    table.keys.add(key);
                }
                return Ok(());
            }
            Meaning::Declaration(name) => {
                if self.tables.contains_key(&name) {
                    return Err("repeated table declaration".into());
                }
                self.tables.insert(name, TableInventory::default());
                None
            }
            Meaning::Rows(name, columns) => Some((name, columns)),
        };
        if let Some((name, columns)) = name {
            let mut table = self.tables.remove(&name).unwrap_or_default();
            if !table.columns.is_empty() && table.columns != columns {
                return Err("COPY column order changed".into());
            }
            table.columns = columns;
            self.active = Some((name, table));
        }
        if self.tables.len() + usize::from(self.active.is_some()) > MAX_TABLES {
            return Err("table limit exceeded".into());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "postgres_text_tests.rs"]
mod tests;
