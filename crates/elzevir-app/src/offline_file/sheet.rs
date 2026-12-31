// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheet: a workbook, or a text table a spreadsheet program saved.

use elzevir_domain::offline::OfflineLine;
use elzevir_domain::written_forms::DateForm;
use jiff::ToSpan as _;
use jiff::civil::{DateTime, date};

use super::{
    Column, FileRefusal, LineFault, MAX_OFFLINE_LINES, OfflineFile, SheetWords, TableRow, act,
    encoding, moment,
};
use crate::import::containers::{Error, Kind, Selected, Selection, inspect, select};
use crate::import::table::{Delimiter, TableReader};

/// Where each column is.
struct Columns([usize; Column::ALL.len()]);

impl Columns {
    fn of(heading: &TableRow, words: &SheetWords) -> Result<Self, FileRefusal> {
        let mut places = [0; Column::ALL.len()];
        for (place, column) in places.iter_mut().zip(Column::ALL) {
            let mut found = heading
                .cells
                .iter()
                .enumerate()
                .filter(|(_, cell)| words.column(cell) == Some(column))
                .map(|(index, _)| index);
            *place = found
                .next()
                .ok_or(FileRefusal::NoColumn { missing: column })?;
            if found.next().is_some() {
                return Err(FileRefusal::TwoColumns { column });
            }
        }
        Ok(Self(places))
    }

    fn values<'a>(&self, row: &'a TableRow) -> [&'a str; Column::ALL.len()] {
        self.0
            .map(|index| row.cells.get(index).map_or("", |cell| cell.trim()))
    }
}

pub(super) fn read(
    input: &[u8],
    words: &SheetWords,
    form: DateForm,
) -> Result<OfflineFile, FileRefusal> {
    let (rows, cut) = if input.starts_with(b"PK") {
        (workbook(input)?, None)
    } else {
        text(input, words)?
    };
    let mut rows = rows
        .into_iter()
        .filter(|row| row.cells.iter().any(|cell| !cell.trim().is_empty()));
    let heading = rows.next().ok_or(FileRefusal::Empty)?;
    let columns = Columns::of(&heading, words)?;
    let mut file = OfflineFile::default();
    for row in rows {
        let line = if cut == Some(row.number) {
            Err(LineFault::Cut)
        } else {
            operation(columns.values(&row), words, form)
        };
        file.add(row.number, line)?;
    }
    Ok(file)
}

fn operation(
    [time, word, card, last]: [&str; Column::ALL.len()],
    words: &SheetWords,
    form: DateForm,
) -> Result<OfflineLine, LineFault> {
    let at = moment(time, form)
        .or_else(|| serial(time))
        .ok_or(LineFault::Time)?;
    let word = words.act(word).ok_or(LineFault::Act)?;
    Ok(OfflineLine {
        at,
        act: act(word, card, last)?,
    })
}

/// A moment as a workbook keeps it: the days since 30 December 1899, the time of day as a
/// fraction. Rounded to the second, which the fraction does not hold exactly.
fn serial(text: &str) -> Option<DateTime> {
    const PARTS: i64 = 1_000_000_000;
    let (days, fraction) = text.split_once('.')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !(digits(days) && digits(fraction)) {
        return None;
    }
    // 1954 to 2119: no other number of a sheet is taken for a moment.
    let days: i64 = days.parse().ok()?;
    if !(20_000..80_000).contains(&days) {
        return None;
    }
    let billionths: i64 = format!("{fraction:0<9.9}").parse().ok()?;
    let seconds = (billionths * 86_400 + PARTS / 2) / PARTS;
    date(1899, 12, 30)
        .at(0, 0, 0, 0)
        .checked_add((days * 86_400 + seconds).seconds())
        .ok()
}

/// The rows of the first sheet that has any.
fn workbook(input: &[u8]) -> Result<Vec<TableRow>, FileRefusal> {
    let unreadable = |error| match error {
        Error::Limit(_) => FileRefusal::SheetTooLarge,
        _ => FileRefusal::Unreadable { line: None },
    };
    let inventory = inspect(input).map_err(unreadable)?;
    let book = inventory
        .entries
        .iter()
        .find(|entry| matches!(entry.kind, Kind::Xlsx | Kind::Ods))
        .ok_or(FileRefusal::Unreadable { line: None })?;
    for sheet in &book.sheets {
        let selection = Selection {
            member: book.member.clone(),
            sheet: Some(sheet.clone()),
            format: None,
        };
        match select(input, &selection).map_err(unreadable)? {
            Selected::Workbook(rows) if !rows.is_empty() => return Ok(rows),
            Selected::Workbook(_) | Selected::File(..) => {}
        }
    }
    Err(FileRefusal::Empty)
}

/// The rows of a text table, numbered by the lines of the file, and the last one when the
/// file ends before its line does.
fn text(input: &[u8], words: &SheetWords) -> Result<(Vec<TableRow>, Option<u64>), FileRefusal> {
    let delimiter = delimiter(input, words);
    let mut rows = Vec::new();
    let (mut line, mut counted) = (1, 0);
    let mut line_at = |offset: u64| {
        let offset = usize::try_from(offset).unwrap_or(input.len());
        let between = input.get(counted..offset).unwrap_or_default();
        line += between.split(|byte| *byte == b'\n').count() as u64 - 1;
        counted = offset;
        line
    };
    let table = TableReader::new(input, delimiter, encoding(input))
        .map_err(|_| FileRefusal::Unreadable { line: None })?;
    for row in table {
        match row {
            Ok(mut row) => {
                // The heading, the lines, and one more to know that there are too many.
                if rows.len() > MAX_OFFLINE_LINES + 1 {
                    return Err(FileRefusal::TooManyLines);
                }
                row.number = line_at(row.offset);
                rows.push(row);
            }
            Err(error) => {
                return Err(FileRefusal::Unreadable {
                    line: Some(line_at(error.offset)),
                });
            }
        }
    }
    let cut = match (rows.last(), input.last()) {
        (Some(row), Some(last)) if !matches!(last, b'\n' | b'\r') => Some(row.number),
        _ => None,
    };
    Ok((rows, cut))
}

/// The delimiter that finds the most columns in the heading.
fn delimiter(input: &[u8], words: &SheetWords) -> Delimiter {
    let known = |delimiter: Delimiter| {
        TableReader::new(input, delimiter, encoding(input))
            .ok()
            .and_then(|mut table| table.next()?.ok())
            .map_or(0, |heading| {
                heading
                    .cells
                    .iter()
                    .filter(|cell| words.column(cell).is_some())
                    .count()
            })
    };
    [Delimiter::Semicolon, Delimiter::Comma, Delimiter::Tab]
        .into_iter()
        .max_by_key(|delimiter| known(*delimiter))
        .unwrap_or(Delimiter::Comma)
}
