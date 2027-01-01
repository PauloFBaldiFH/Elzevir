// SPDX-License-Identifier: GPL-3.0-or-later
//! The tables of a database dump as CSV members of a source set (ADR 0047;
//! spec `universal-import-v4.md`, "Tables of a dump as members (6a)").
//!
//! The dump is read twice: once for its tables and columns, once to write
//! the chosen ones. It is never executed. Errors name a table, a column and
//! a row, never a value.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

use super::batches::MAX_SOURCE_MEMBERS;
use super::biblioteca_facil;
use super::declared_keys::{DeclaredKeys, MemberReference};
use super::inspection::{SelectedTable, mariadb_tables, write_mariadb_tables};
use super::isis::{self, IsisFiles};
use super::isis_text::IsisText;
use super::postgres;
use super::preview::MAX_IMPORT_FILE_BYTES;
use super::table::{MAX_TABLE_CELL_BYTES, MAX_TABLE_ROW_BYTES, MAX_TABLE_ROWS};

/// Version of the CSV this module writes: another one may give other bytes.
pub const VERSION: u8 = 1;
/// How much of a text dump tells its reader.
pub const PREFIX_BYTES: usize = 64 * 1024;

/// Which reader takes a dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DumpReader {
    /// A `PostgreSQL` archive or its text with COPY blocks.
    PostgresCopy,
    /// SQL text with `INSERT ... VALUES`, as `mysqldump` writes.
    SqlValues,
    /// The backup of Biblioteca Fácil, a `.bkp` file.
    BibliotecaFacil,
    /// The `.mst` of a base of ISIS, read with its `.xrf`.
    Isis,
}

impl DumpReader {
    /// The reader for a member called `name` that starts with `prefix`. A
    /// `.mst` that is no known base is refused as one, not read as SQL.
    #[must_use]
    pub fn of_member(name: &str, prefix: &[u8]) -> Self {
        if isis::base_name(name).is_some() {
            return Self::Isis;
        }
        Self::of(prefix)
    }

    /// The reader for a dump that starts with `prefix`.
    #[must_use]
    pub fn of(prefix: &[u8]) -> Self {
        if biblioteca_facil::is_backup(prefix) {
            return Self::BibliotecaFacil;
        }
        if isis::is_base(prefix) {
            return Self::Isis;
        }
        let postgres = postgres::is_archive(prefix)
            || prefix.split(|byte| *byte == b'\n').any(|line| {
                line.starts_with(b"COPY ") || line.starts_with(b"-- PostgreSQL database dump")
            });
        if postgres {
            Self::PostgresCopy
        } else {
            Self::SqlValues
        }
    }
}

/// One table of a dump.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpTable {
    /// Name as the dump writes it, with its schema when it has one.
    pub name: String,
    /// Column names, in dump order.
    pub columns: Vec<String>,
    /// Rows of data.
    pub rows: u64,
    /// Rows the source system had deleted and whose space it still keeps.
    /// They are not data and are never written.
    #[serde(skip_serializing_if = "is_zero")]
    pub deleted: u64,
    /// Columns some `INSERT` does not list, whose value there is a default
    /// of the source system.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub partial: BTreeSet<String>,
    /// Whether some `INSERT` has no column names to go by.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unnamed: bool,
    /// Columns with a cell that holds several values.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub lists: BTreeSet<String>,
    /// Primary and foreign keys the dump declares for it.
    #[serde(flatten)]
    pub keys: DeclaredKeys,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde gives the field by reference"
)]
const fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// What a dump holds, without any value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DumpTables {
    /// The reader that took it.
    pub reader: DumpReader,
    /// Its tables, by name.
    pub tables: Vec<DumpTable>,
    /// Large objects of an archive, which are not table rows.
    pub large_objects: u64,
    /// How the text of a base of ISIS is read, as proposed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<IsisText>,
}

/// One table the operator picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableChoice {
    /// Its name in the listing.
    pub table: String,
    /// Columns that are not written.
    pub leave_out: Vec<String>,
}

/// How one table was written, kept in the new set's manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extraction {
    /// The reader that took the dump.
    pub reader: DumpReader,
    /// [`VERSION`] when it was written.
    pub version: u8,
    /// Columns left out, in dump order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    /// Rows of data.
    pub rows: u64,
    /// NULL cells, written blank.
    pub nulls: u64,
    /// Empty texts, written blank too.
    pub empty: u64,
    /// Declared primary key, by position in the member, when every column of
    /// it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_key: Option<Vec<usize>>,
    /// Declared foreign keys, when every table and column they name was
    /// written to the same set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub foreign_keys: Vec<MemberReference>,
    /// How the text of a base of ISIS was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<IsisText>,
    /// Columns with a cell that holds several values, by position in the
    /// member; the separator is in `text`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lists: Vec<usize>,
    /// SHA-256 of the other files that were read with the dump.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<String>,
}

/// What is wrong with a base of ISIS whose other files were not given.
const ALONE: &str = "a base of ISIS is read with its .xrf file";

/// Lists the tables of a dump. A base of ISIS needs its other `files`.
/// # Errors
/// What the dump's reader refuses, located and without values.
pub fn list(
    input: impl BufRead,
    reader: DumpReader,
    files: Option<&IsisFiles<'_>>,
) -> Result<DumpTables, String> {
    let mut text = None;
    let (tables, large_objects) = match reader {
        DumpReader::PostgresCopy => {
            let inventory = postgres::inventory(input).map_err(|error| error.to_string())?;
            let tables = inventory
                .tables
                .into_iter()
                .map(|(name, table)| DumpTable {
                    name,
                    columns: table.columns,
                    rows: table.rows,
                    deleted: 0,
                    partial: BTreeSet::new(),
                    unnamed: false,
                    lists: BTreeSet::new(),
                    keys: table.keys,
                })
                .collect();
            (tables, inventory.large_objects)
        }
        DumpReader::SqlValues => (mariadb_tables(input)?, 0),
        DumpReader::BibliotecaFacil => (
            biblioteca_facil::scan(input, MAX_IMPORT_FILE_BYTES as u64, |_, _| Ok(()))?,
            0,
        ),
        DumpReader::Isis => {
            let (tables, read_as) = isis::list(input, files.ok_or(ALONE)?)?;
            text = Some(read_as);
            (tables, 0)
        }
    };
    Ok(DumpTables {
        reader,
        tables,
        large_objects,
        text,
    })
}

/// Checks `choices` against what the dump holds.
/// # Errors
/// Names the table or column that cannot be written.
pub fn check(listed: &DumpTables, choices: &[TableChoice]) -> Result<(), String> {
    if choices.is_empty() || choices.len() > MAX_SOURCE_MEMBERS {
        return Err(format!("choose 1 to {MAX_SOURCE_MEMBERS} tables"));
    }
    let mut seen = BTreeSet::new();
    for choice in choices {
        let name = &choice.table;
        let table = find(listed, name)?;
        if !seen.insert(name) {
            return Err(format!("table {name} is chosen twice"));
        }
        if let Some(column) = choice
            .leave_out
            .iter()
            .find(|column| !table.columns.contains(column))
        {
            return Err(format!("table {name} has no column {column}"));
        }
        if table.unnamed {
            return Err(format!(
                "table {name} has rows without column names: the dump neither declares the \
                 table nor lists its columns"
            ));
        }
        let kept = kept(table, choice);
        if !kept.contains(&true) {
            return Err(format!("table {name} has no column left to write"));
        }
        if let Some((column, _)) = table
            .columns
            .iter()
            .zip(&kept)
            .find(|(column, kept)| **kept && table.partial.contains(*column))
        {
            return Err(format!(
                "table {name}, column {column}: some rows do not state it and would take a \
                 default of the source system; leave the column out"
            ));
        }
        if table.rows >= MAX_TABLE_ROWS {
            return Err(format!(
                "table {name} has {} rows; at most {} fit",
                table.rows,
                MAX_TABLE_ROWS - 1
            ));
        }
    }
    Ok(())
}

fn find<'t>(listed: &'t DumpTables, name: &str) -> Result<&'t DumpTable, String> {
    listed
        .tables
        .iter()
        .find(|table| table.name == name)
        .ok_or_else(|| format!("the dump has no table {name}"))
}

fn kept(table: &DumpTable, choice: &TableChoice) -> Vec<bool> {
    table
        .columns
        .iter()
        .map(|column| !choice.leave_out.contains(column))
        .collect()
}

/// Writes each chosen table to its output, `listed` being the listing of the
/// same dump, whose `text` says how a base of ISIS is read, and at most `limit` bytes in all.
/// # Errors
/// As [`check`], and a value that cannot be written, with its table, column
/// and row.
pub fn extract<W: Write>(
    input: impl BufRead,
    (listed, files): (&DumpTables, Option<&IsisFiles<'_>>),
    choices: &[TableChoice],
    outputs: Vec<W>,
    limit: u64,
) -> Result<Vec<Extraction>, String> {
    check(listed, choices)?;
    if outputs.len() != choices.len() {
        return Err("one output per chosen table is needed".into());
    }
    let mut left = limit;
    let mut writers = Vec::with_capacity(choices.len());
    for (choice, output) in choices.iter().zip(outputs) {
        let table = find(listed, &choice.table)?;
        let mut writer = TableWriter::new(table, choice, listed.reader, output);
        writer.header(&mut left)?;
        writers.push(writer);
    }
    match listed.reader {
        DumpReader::PostgresCopy => copy_rows(input, &mut writers, &mut left)?,
        DumpReader::SqlValues => value_rows(input, &mut writers, &mut left)?,
        DumpReader::BibliotecaFacil => {
            let places = places(&writers);
            biblioteca_facil::scan(input, MAX_IMPORT_FILE_BYTES as u64, |name, cells| {
                listed_row(&places, &mut writers, &mut left, name, cells)
            })?;
        }
        DumpReader::Isis => {
            let places = places(&writers);
            let (files, text) = files.zip(listed.text).ok_or(ALONE)?;
            isis::rows(input, files, &listed.tables, text, |name, cells| {
                listed_row(&places, &mut writers, &mut left, name, cells)
            })?;
        }
    }
    let mut written = writers
        .into_iter()
        .map(TableWriter::finish)
        .collect::<Result<Vec<_>, _>>()?;
    for (extraction, choice) in written.iter_mut().zip(choices) {
        let table = find(listed, &choice.table)?;
        let lists: Vec<_> = table.lists.iter().cloned().collect();
        extraction.text = listed.text;
        extraction.lists = lists
            .chunks(1)
            .filter_map(|column| positions(listed, choice, column))
            .flatten()
            .collect();
        extraction.lists.sort_unstable();
        let keys = &table.keys;
        extraction.primary_key = keys
            .primary
            .as_ref()
            .and_then(|columns| positions(listed, choice, columns));
        extraction.foreign_keys = keys
            .foreign
            .iter()
            .filter_map(|reference| {
                let parent = choices.iter().position(|c| c.table == reference.table)?;
                Some(MemberReference {
                    columns: positions(listed, choice, &reference.columns)?,
                    member: parent + 1,
                    key: positions(listed, choices.get(parent)?, &reference.key)?,
                })
            })
            .collect();
    }
    Ok(written)
}

/// Where `columns` are in the member of `choice`, when all were written.
fn positions(listed: &DumpTables, choice: &TableChoice, columns: &[String]) -> Option<Vec<usize>> {
    let table = find(listed, &choice.table).ok()?;
    let written: Vec<_> = table
        .columns
        .iter()
        .filter(|column| !choice.leave_out.contains(column))
        .collect();
    columns
        .iter()
        .map(|column| {
            written
                .iter()
                .position(|name| *name == column)
                .map(|p| p + 1)
        })
        .collect()
}

/// The place of each writer, by the name of its table.
fn places<W>(writers: &[TableWriter<'_, W>]) -> BTreeMap<String, usize> {
    let names = writers.iter().map(|writer| writer.table.name.clone());
    names.zip(0..).collect()
}

/// Writes one row whose cells are in the order of the listing, when its
/// table was chosen.
fn listed_row<W: Write>(
    places: &BTreeMap<String, usize>,
    writers: &mut [TableWriter<'_, W>],
    left: &mut u64,
    name: &str,
    cells: Vec<biblioteca_facil::Cell>,
) -> Result<(), String> {
    let Some(writer) = places.get(name).and_then(|place| writers.get_mut(*place)) else {
        return Ok(());
    };
    if cells.len() != writer.kept.len() {
        return Err("the dump changed since its tables were listed".into());
    }
    let cells = cells
        .into_iter()
        .zip(&writer.kept)
        .filter(|(_, kept)| **kept)
        .enumerate()
        .map(|(place, (cell, _))| cell.map_err(|reason| writer.refusal(place, reason)))
        .collect::<Result<Vec<_>, _>>()?;
    writer.row(cells, left)
}

fn copy_rows<W: Write>(
    input: impl BufRead,
    writers: &mut [TableWriter<'_, W>],
    left: &mut u64,
) -> Result<(), String> {
    let places = places(writers);
    let mut refusal = None;
    postgres::scan(input, MAX_IMPORT_FILE_BYTES, |name, columns, raw| {
        let Some(writer) = places.get(name).and_then(|place| writers.get_mut(*place)) else {
            return Ok(());
        };
        if writer.table.columns != columns {
            return Err("the dump changed since its tables were listed");
        }
        let fields = raw.split(|byte| *byte == b'\t').zip(&writer.kept);
        let cells = fields
            .filter(|(_, kept)| **kept)
            .enumerate()
            .map(|(place, (field, _))| match field {
                br"\N" => Ok(None),
                field => postgres::decode(field)
                    .map(Some)
                    .map_err(|reason| writer.refusal(place, reason)),
            })
            .collect::<Result<Vec<_>, _>>();
        cells
            .and_then(|cells| writer.row(cells, left))
            .map_err(|error| {
                refusal = Some(error);
                "a value of a chosen table cannot be written"
            })
    })
    .map_err(|error| refusal.unwrap_or_else(|| error.to_string()))?;
    Ok(())
}

fn value_rows<W: Write>(
    input: impl BufRead,
    writers: &mut [TableWriter<'_, W>],
    left: &mut u64,
) -> Result<(), String> {
    let tables: Vec<_> = writers
        .iter()
        .map(|writer| SelectedTable {
            name: writer.table.name.clone(),
            columns: writer.columns().map(str::to_owned).collect(),
        })
        .collect();
    let written = write_mariadb_tables(input, &tables, |place, cells| {
        let writer = writers.get_mut(place).ok_or("unknown table")?;
        writer.row(cells.iter_mut().map(Option::take).collect(), left)
    });
    written.map_err(|refused| {
        let named = refused
            .cell
            .and_then(|(table, column)| Some((writers.get(table)?, column)));
        named.map_or_else(
            || refused.reason.clone(),
            |(writer, column)| writer.refusal(column, &refused.reason),
        )
    })
}

/// One table on its way to CSV.
struct TableWriter<'t, W> {
    table: &'t DumpTable,
    kept: Vec<bool>,
    output: W,
    line: Vec<u8>,
    written: Extraction,
}

impl<'t, W: Write> TableWriter<'t, W> {
    fn new(table: &'t DumpTable, choice: &TableChoice, reader: DumpReader, output: W) -> Self {
        let kept = kept(table, choice);
        let left_out = table.columns.iter().zip(&kept);
        let left_out = left_out
            .filter(|(_, kept)| !**kept)
            .map(|(column, _)| column.clone())
            .collect();
        Self {
            table,
            kept,
            output,
            line: Vec::new(),
            written: Extraction {
                reader,
                version: VERSION,
                left_out,
                rows: 0,
                nulls: 0,
                empty: 0,
                primary_key: None,
                foreign_keys: Vec::new(),
                text: None,
                lists: Vec::new(),
                companions: Vec::new(),
            },
        }
    }

    fn columns(&self) -> impl Iterator<Item = &'t str> {
        let kept = self.table.columns.iter().zip(&self.kept);
        kept.filter(|(_, kept)| **kept)
            .map(|(column, _)| column.as_str())
    }

    fn header(&mut self, left: &mut u64) -> Result<(), String> {
        let columns: Vec<_> = self.columns().collect();
        for (place, column) in columns.into_iter().enumerate() {
            cell(&mut self.line, place, column.as_bytes());
        }
        self.end(left)
    }

    /// Why the row being written stops at its kept column `place`.
    fn refusal(&self, place: usize, reason: &str) -> String {
        format!(
            "table {}, column {}, row {}: {reason}; the column can be left out",
            self.table.name,
            self.columns().nth(place).unwrap_or_default(),
            self.written.rows + 1
        )
    }

    fn row(&mut self, cells: Vec<Option<Vec<u8>>>, left: &mut u64) -> Result<(), String> {
        let mut bytes = 0;
        for (place, value) in cells.into_iter().enumerate() {
            let value = match value {
                None => {
                    self.written.nulls += 1;
                    Vec::new()
                }
                Some(value) => {
                    self.written.empty += u64::from(value.is_empty());
                    value
                }
            };
            bytes += value.len();
            let reason = if value.contains(&0) || std::str::from_utf8(&value).is_err() {
                "the value is not UTF-8 text"
            } else if value.len() > MAX_TABLE_CELL_BYTES {
                "the value is over 64 KiB"
            } else if bytes > MAX_TABLE_ROW_BYTES {
                "the row goes over 1 MiB"
            } else {
                cell(&mut self.line, place, &value);
                continue;
            };
            return Err(self.refusal(place, reason));
        }
        self.written.rows += 1;
        self.end(left)
    }

    fn end(&mut self, left: &mut u64) -> Result<(), String> {
        // The table reader takes an empty line for no row at all.
        if self.line.is_empty() {
            self.line.extend_from_slice(b"\"\"");
        }
        self.line.push(b'\n');
        *left = left
            .checked_sub(self.line.len() as u64)
            .ok_or("the chosen tables exceed the space available for a source set")?;
        self.output
            .write_all(&self.line)
            .map_err(|_| "cannot write a chosen table")?;
        self.line.clear();
        Ok(())
    }

    fn finish(mut self) -> Result<Extraction, String> {
        if self.written.rows != self.table.rows {
            return Err("the dump changed since its tables were listed".into());
        }
        self.output
            .flush()
            .map_err(|_| "cannot write a chosen table")?;
        Ok(self.written)
    }
}

/// Adds one cell to a line, quoted only when it has to be.
fn cell(line: &mut Vec<u8>, place: usize, value: &[u8]) {
    if place > 0 {
        line.push(b',');
    }
    if value
        .iter()
        .any(|byte| matches!(byte, b',' | b'"' | b'\n' | b'\r'))
    {
        line.push(b'"');
        for &byte in value {
            if byte == b'"' {
                line.push(b'"');
            }
            line.push(byte);
        }
        line.push(b'"');
    } else {
        line.extend_from_slice(value);
    }
}

#[cfg(test)]
#[path = "dump_tables_tests.rs"]
mod tests;
