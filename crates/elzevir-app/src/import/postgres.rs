// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only structural inventory of the tables in the text of `pg_dump`
//! ([`text`]) and in its custom archive ([`archive`]).
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Cursor, Read};

use serde::Serialize;
use thiserror::Error;

use super::declared_keys::DeclaredKeys;
use super::preview::MAX_IMPORT_FILE_BYTES;

#[path = "postgres_archive.rs"]
mod archive;
#[path = "postgres_records.rs"]
mod records;
#[path = "postgres_text.rs"]
mod text;
pub use records::RecordColumn;
pub(super) use records::{decode, read_rows};

const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_VALUE: usize = 1024 * 1024;
const MAX_HEADER: usize = 64 * 1024;
const MAX_TABLES: usize = 1024;
const MAX_COLUMNS: usize = 256;

/// Counts for a source table, without any of its values.
#[derive(Debug, Default, Serialize)]
pub struct TableInventory {
    /// Column order in the COPY blocks. Empty for a declaration alone.
    pub columns: Vec<String>,
    /// Complete COPY rows.
    pub rows: u64,
    /// Whole fields encoded as `PostgreSQL`'s null marker.
    pub nulls: u64,
    /// Zero-length fields distinct from nulls.
    pub empty: u64,
    /// Primary and foreign keys the dump declares.
    #[serde(skip)]
    pub(super) keys: DeclaredKeys,
}

/// The tables of one dump and what it holds besides them.
#[derive(Debug, Default)]
pub struct Inventory {
    /// Counts by table name.
    pub tables: BTreeMap<String, TableInventory>,
    /// Large objects, which are not table rows and were skipped.
    pub large_objects: u64,
}

/// A located diagnostic that can safely be shown to the operator.
#[derive(Debug, Error)]
#[error("PostgreSQL inventory: {place}: {reason}")]
pub struct InventoryError {
    place: Place,
    reason: Cow<'static, str>,
}

/// Where a dump was refused.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// Physical line of a text dump, from 1.
    Line(u64),
    /// Bytes read of a custom archive.
    Byte(u64),
}

impl std::fmt::Display for Place {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Line(line) => write!(formatter, "line {line}"),
            Self::Byte(byte) => write!(formatter, "byte {byte}"),
        }
    }
}

/// Reads a single source to completion, retaining only identifiers and totals.
/// A truncated upload or failed read discards the whole report.
///
/// # Errors
/// Rejects incomplete blocks, unsupported SQL, inconsistent layouts and limits.
pub fn inventory(input: impl BufRead) -> Result<Inventory, InventoryError> {
    read_inventory(input, MAX_IMPORT_FILE_BYTES)
}

fn read_inventory(input: impl BufRead, byte_limit: usize) -> Result<Inventory, InventoryError> {
    scan(input, byte_limit, |_, _, _| Ok(()))
}

/// Whether a dump that starts with `prefix` is a custom archive.
pub(super) fn is_archive(prefix: &[u8]) -> bool {
    prefix.starts_with(archive::MAGIC)
}

/// Reads a text dump or a custom archive, told apart by the first bytes, and
/// gives each COPY row to `row` with its table and columns.
pub(super) fn scan(
    mut input: impl BufRead,
    byte_limit: usize,
    row: impl FnMut(&str, &[String], &[u8]) -> Result<(), &'static str>,
) -> Result<Inventory, InventoryError> {
    let refused = |reason: &'static str| InventoryError {
        place: Place::Byte(0),
        reason: reason.into(),
    };
    let mut head = Vec::new();
    (&mut input)
        .take(archive::MAGIC.len() as u64)
        .read_to_end(&mut head)
        .map_err(|_| refused("input interrupted"))?;
    if head == archive::MAGIC {
        return archive::scan(input, byte_limit, row);
    }
    if head == archive::TAR {
        return Err(refused(archive::tar()));
    }
    text::scan(Cursor::new(head).chain(input), byte_limit, row)
}

fn count_row(table: &mut TableInventory, data: &[u8]) -> Result<(), &'static str> {
    let mut fields = 0;
    for value in data.split(|byte| *byte == b'\t') {
        fields += 1;
        if fields > table.columns.len() || value.len() > MAX_VALUE {
            return Err("extra field or value limit exceeded");
        }
        if value == br"\N" {
            table.nulls += 1;
        } else if value.is_empty() {
            table.empty += 1;
        } else {
            // Backslashes quote the next character in text COPY. A literal
            // backslash at the end must itself be escaped.
            let mut escaped = false;
            for &byte in value {
                if matches!(byte, 0 | b'\r') {
                    return Err("unsupported control byte");
                }
                escaped = !escaped && byte == b'\\';
            }
            if escaped {
                return Err("incomplete escape or unsupported physical continuation");
            }
        }
    }
    if fields != table.columns.len() {
        return Err("missing COPY field");
    }
    table.rows += 1;
    Ok(())
}

fn identifier(text: &str) -> Result<String, &'static str> {
    let text = text.trim();
    let quoted = text.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    let name = quoted.unwrap_or(text);
    let mut chars = name.bytes();
    if name.len() > 63
        || !chars
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        || !chars.all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("unsupported SQL identifier");
    }
    Ok(if quoted.is_some() {
        name.to_owned()
    } else {
        name.to_ascii_lowercase()
    })
}

fn table_name(text: &str) -> Result<String, &'static str> {
    if let Some((schema, table)) = text.split_once('.') {
        Ok(format!("{}.{}", identifier(schema)?, identifier(table)?))
    } else {
        identifier(text)
    }
}

fn keyword<'a>(text: &'a str, expected: &str) -> Option<&'a str> {
    let (word, rest) = text.trim_start().split_once(char::is_whitespace)?;
    word.eq_ignore_ascii_case(expected)
        .then(|| rest.trim_start())
}

/// The table and columns of a `COPY ... FROM stdin` statement.
fn parse_copy(sql: &str) -> Result<(String, Vec<String>), &'static str> {
    let header = keyword(sql, "copy").ok_or("expected a COPY statement")?;
    let (name, rest) = header.split_once('(').ok_or("expected COPY column list")?;
    let (fields, source) = rest.split_once(')').ok_or("incomplete COPY header")?;
    if !keyword(source, "from").is_some_and(|s| s.trim().eq_ignore_ascii_case("stdin")) {
        return Err("only text COPY FROM stdin is supported");
    }
    let mut columns = Vec::new();
    let mut distinct = BTreeSet::new();
    for field in fields.split(',') {
        let id = identifier(field)?;
        if columns.len() == MAX_COLUMNS || !distinct.insert(id.clone()) {
            return Err("duplicate column or column limit exceeded");
        }
        columns.push(id);
    }
    Ok((table_name(name)?, columns))
}

/// The name in a `CREATE TABLE` statement. Its columns come from its rows.
fn parse_declaration(sql: &str) -> Result<String, &'static str> {
    let rest = keyword(sql, "create").ok_or("expected table declaration")?;
    let rest = keyword(rest, "unlogged").unwrap_or(rest);
    let rest = keyword(rest, "table").ok_or("expected table declaration")?;
    let end = rest
        .find(|c: char| c == '(' || c.is_whitespace())
        .ok_or("expected table declaration")?;
    let (name, _) = rest.split_at(end);
    table_name(name)
}

#[cfg(test)]
mod tests {
    use super::read_inventory;

    #[test]
    fn byte_budget_includes_metadata_and_all_copy_blocks() {
        let source = b"-- header\nCOPY t (a) FROM stdin;\n1\n\\.\nCOPY q (b) FROM stdin;\n2\n\\.\n";
        assert!(read_inventory(&source[..], source.len()).is_ok());
        assert!(read_inventory(&source[..], source.len() - 1).is_err());
    }
}
