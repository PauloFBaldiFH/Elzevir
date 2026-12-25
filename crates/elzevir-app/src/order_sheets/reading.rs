// SPDX-License-Identifier: GPL-3.0-or-later
//! A sheet of order lines that comes back: its rows, and which column each cell belongs to
//! (docs/specs/acquisitions/order-sheets.md, items 10 and 11).

use std::collections::BTreeMap;
use std::io::Cursor;

use serde::{Deserialize, Serialize};

use super::SheetColumn;
use crate::import::containers::{self, Kind, Selected, Selection};
use crate::import::table::{Delimiter, Encoding, TableReader, TableRow};

/// Most bytes of the file (item 10).
pub const MAX_RETURNED_BYTES: usize = 2 * 1024 * 1024;

/// Most lines of the file, headings and the rows above them left out.
pub const MAX_RETURNED_ROWS: usize = 1_000;

/// Most columns of the file.
pub const MAX_RETURNED_COLUMNS: usize = 100;

/// How many rows are looked through for the headings.
const HEADING_ROWS: usize = 20;

/// The headings by which a file may name its columns, in lower case: the interface's in
/// every language, and those of one model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownHeadings {
    names: BTreeMap<String, SheetColumn>,
}

/// A heading as it is compared.
fn compared(heading: &str) -> String {
    heading
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl KnownHeadings {
    /// Names `column` by `heading`, over any column that had it.
    pub fn name(&mut self, heading: &str, column: SheetColumn) {
        self.names.insert(compared(heading), column);
    }

    /// The columns `row` names, and how many.
    fn read(&self, row: &[String]) -> (Vec<Option<SheetColumn>>, usize) {
        let columns: Vec<_> = row
            .iter()
            .map(|cell| self.names.get(&compared(cell)).copied())
            .collect();
        let known = columns.iter().flatten().count();
        (columns, known)
    }
}

/// Why a file is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SheetProblem {
    /// More bytes, rows or columns than taken.
    #[error("the file is over a limit")]
    TooLarge,
    /// Neither text in columns nor a spreadsheet, or a damaged one.
    #[error("the file is not a spreadsheet")]
    NotASheet,
    /// No row names a column that says which line or record a row is.
    #[error("no row has the headings")]
    NoHeadings,
    /// Two columns are named alike.
    #[error("a column is there twice")]
    RepeatedColumn(SheetColumn),
    /// Two models read the file in different ways.
    #[error("two models read the file differently")]
    TwoModels,
}

impl SheetProblem {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::TooLarge => "order-sheet-back-too-large",
            Self::NotASheet => "order-sheet-back-not-a-sheet",
            Self::NoHeadings => "order-sheet-back-no-headings",
            Self::RepeatedColumn(_) => "order-sheet-back-repeated-column",
            Self::TwoModels => "order-sheet-back-two-models",
        }
    }
}

/// A row of the file under its headings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnedRow {
    /// Its number in the file, from 1.
    pub number: u64,
    /// Its cells under the sheet's columns, one each.
    pub cells: Vec<String>,
}

/// A file read: what each column is, and the rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnedSheet {
    /// The columns recognized, in the file's order.
    pub columns: Vec<SheetColumn>,
    /// The headings nobody recognizes.
    pub unread: Vec<String>,
    /// The rows that are not blank.
    pub rows: Vec<ReturnedRow>,
}

impl ReturnedSheet {
    /// Whether the file has `column`.
    #[must_use]
    pub fn has(&self, column: SheetColumn) -> bool {
        self.columns.contains(&column)
    }

    /// The cells of `row` by column, trimmed, without the apostrophe that keeps a text from
    /// running as a formula (item 14).
    pub fn cells<'a>(
        &'a self,
        row: &'a ReturnedRow,
    ) -> impl Iterator<Item = (SheetColumn, &'a str)> {
        self.columns
            .iter()
            .zip(&row.cells)
            .map(|(column, cell)| (*column, unprotected(cell.trim())))
    }

    /// Whether it is within the limits, for one that comes back from the preview.
    #[must_use]
    pub fn fits(&self) -> bool {
        let text: usize = self
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .map(String::len)
            .sum();
        self.rows.len() <= MAX_RETURNED_ROWS
            && self.columns.len() <= SheetColumn::ALL.len()
            && text <= MAX_RETURNED_BYTES
    }
}

/// `text` without the apostrophe that [`crate::reports::file::delimited`] puts before one a
/// spreadsheet would run.
fn unprotected(text: &str) -> &str {
    match text.strip_prefix('\'') {
        Some(rest) if rest.trim_start().starts_with(['=', '+', '-', '@']) => rest,
        _ => text,
    }
}

/// A row that names columns.
struct Headings<'a> {
    /// How many columns it names.
    known: usize,
    table: &'a Vec<TableRow>,
    at: usize,
    columns: Vec<Option<SheetColumn>>,
}

/// Reads `bytes` under the `headings` that recognize the most (item 11).
///
/// # Errors
/// The [`SheetProblem`] that keeps it from being read.
pub fn read(bytes: &[u8], headings: &[KnownHeadings]) -> Result<ReturnedSheet, SheetProblem> {
    if bytes.len() > MAX_RETURNED_BYTES {
        return Err(SheetProblem::TooLarge);
    }
    let tables = tables(bytes)?;
    let mut best: Option<Headings<'_>> = None;
    let mut tied = false;
    for table in &tables {
        for (at, row) in table.iter().enumerate().take(HEADING_ROWS) {
            for headings in headings {
                let (columns, known) = headings.read(&row.cells);
                let most = best.as_ref().map_or(0, |best| best.known);
                if known > most {
                    best = Some(Headings {
                        known,
                        table,
                        at,
                        columns,
                    });
                    tied = false;
                } else if known == most
                    && let Some(best) = &best
                    && std::ptr::eq(best.table, table)
                    && best.at == at
                    && best.columns != columns
                {
                    tied = true;
                }
            }
        }
    }
    let best = best.ok_or(SheetProblem::NoHeadings)?;
    if tied {
        return Err(SheetProblem::TwoModels);
    }
    sheet(best.table, best.at, &best.columns)
}

/// The rows of `table` under the headings of its row `at`.
fn sheet(
    table: &[TableRow],
    at: usize,
    columns: &[Option<SheetColumn>],
) -> Result<ReturnedSheet, SheetProblem> {
    if columns.len() > MAX_RETURNED_COLUMNS {
        return Err(SheetProblem::TooLarge);
    }
    let mut seen = Vec::new();
    let mut places = Vec::new();
    for (place, column) in columns.iter().enumerate() {
        let Some(column) = column else { continue };
        if seen.contains(column) {
            return Err(SheetProblem::RepeatedColumn(*column));
        }
        seen.push(*column);
        places.push(place);
    }
    if ![SheetColumn::Line, SheetColumn::Isbn, SheetColumn::Title]
        .iter()
        .any(|named| seen.contains(named))
    {
        return Err(SheetProblem::NoHeadings);
    }
    let mut rows = table.iter().skip(at);
    let headings = rows.next().ok_or(SheetProblem::NoHeadings)?;
    let unread = headings
        .cells
        .iter()
        .zip(columns)
        .filter(|(heading, column)| column.is_none() && !heading.trim().is_empty())
        .map(|(heading, _)| heading.trim().to_owned())
        .collect();
    let sheet = ReturnedSheet {
        unread,
        rows: rows
            .filter(|row| row.cells.iter().any(|cell| !cell.trim().is_empty()))
            .map(|row| ReturnedRow {
                number: row.number,
                // A program may leave out the empty cells at the end of a row.
                cells: places
                    .iter()
                    .map(|place| row.cells.get(*place).cloned().unwrap_or_default())
                    .collect(),
            })
            .collect(),
        columns: seen,
    };
    if sheet.fits() {
        Ok(sheet)
    } else {
        Err(SheetProblem::TooLarge)
    }
}

/// The rows of `bytes`: a workbook's first sheet, or a text under each separator that reads
/// it.
fn tables(bytes: &[u8]) -> Result<Vec<Vec<TableRow>>, SheetProblem> {
    if bytes.starts_with(b"PK") {
        return Ok(vec![workbook(bytes)?]);
    }
    if bytes.contains(&0) {
        return Err(SheetProblem::NotASheet);
    }
    let encoding = if std::str::from_utf8(bytes).is_ok() {
        Encoding::Utf8
    } else {
        Encoding::Latin1
    };
    // Headings, and what may stand above them, besides the lines.
    let most = MAX_RETURNED_ROWS + HEADING_ROWS + 1;
    let tables: Vec<Vec<TableRow>> = [Delimiter::Semicolon, Delimiter::Comma, Delimiter::Tab]
        .into_iter()
        .filter_map(|delimiter| {
            let reader = TableReader::new(Cursor::new(bytes), delimiter, encoding).ok()?;
            // One row past the limit is enough to refuse it.
            reader.take(most + 1).collect::<Result<_, _>>().ok()
        })
        .collect();
    if tables.is_empty() {
        Err(SheetProblem::NotASheet)
    } else {
        Ok(tables)
    }
}

fn workbook(bytes: &[u8]) -> Result<Vec<TableRow>, SheetProblem> {
    let problem = |error| match error {
        containers::Error::Limit(_) => SheetProblem::TooLarge,
        _ => SheetProblem::NotASheet,
    };
    let inventory = containers::inspect(bytes).map_err(problem)?;
    let entry = inventory
        .entries
        .into_iter()
        .find(|entry| matches!(entry.kind, Kind::Xlsx | Kind::Ods))
        .ok_or(SheetProblem::NotASheet)?;
    let selection = Selection {
        member: entry.member,
        sheet: entry.sheets.into_iter().next(),
        format: None,
    };
    match containers::select(bytes, &selection).map_err(problem)? {
        Selected::Workbook(rows) => Ok(rows),
        Selected::File(..) => Err(SheetProblem::NotASheet),
    }
}
