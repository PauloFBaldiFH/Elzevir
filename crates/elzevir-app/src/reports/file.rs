// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole of a report as a file, written a line at a time
//! (docs/specs/operations/reports.md, "Report files").

use std::io::{Seek, Write};

use super::spreadsheet::{Format, MAX_CELL, MAX_ROWS, Sheet, SheetCell};

/// Bytes of a file of text at most.
const MAX_TEXT: u64 = 512 * 1024 * 1024;

/// Bytes of a sheet at most before it is compressed, below what a plain ZIP file can say.
const MAX_SHEET: u64 = 3 * 1024 * 1024 * 1024;

/// What kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// A line of text for each line.
    Delimited {
        /// Between two cells.
        separator: char,
        /// Whether it starts with the mark by which Excel knows UTF-8.
        bom: bool,
    },
    /// One object with the headings and the lines.
    Json,
    /// An `OpenDocument` spreadsheet.
    Ods,
    /// An Office Open XML spreadsheet.
    Xlsx,
}

/// One cell of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileCell {
    /// No value.
    Empty,
    /// Text.
    Text(String),
    /// A number.
    Number {
        /// With a decimal point, for a program.
        plain: String,
        /// As the language writes it, for a file of text.
        shown: String,
    },
}

/// Why there is no file.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// More lines than a spreadsheet has.
    #[error("a spreadsheet has at most {MAX_ROWS} rows")]
    TooManyLines,
    /// A text longer than a cell of a spreadsheet holds.
    #[error("a cell of a spreadsheet has at most {MAX_CELL} characters")]
    TooLongCell,
    /// More than a file may have.
    #[error("the file is too large")]
    TooLarge,
    /// It could not be written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

enum Body<W: Write + Seek> {
    Delimited { out: W, separator: char },
    Json(W),
    Sheet(Box<Sheet<W>>),
}

/// A file being written.
pub struct ReportFile<W: Write + Seek> {
    body: Body<W>,
    lines: u64,
    bytes: u64,
    /// What JSON has after the lines.
    totals: Option<String>,
}

impl<W: Write + Seek> ReportFile<W> {
    /// Starts a file with its headings. `title` is the name of the report.
    ///
    /// # Errors
    /// On a failure to write, or a heading that does not fit.
    pub fn new(
        mut out: W,
        format: FileFormat,
        title: &str,
        headings: &[String],
    ) -> Result<Self, FileError> {
        let body = match format {
            FileFormat::Delimited { separator, bom } => {
                if bom {
                    out.write_all("\u{feff}".as_bytes())?;
                }
                Body::Delimited { out, separator }
            }
            FileFormat::Json => {
                let start = serde_json::json!({
                    "version": 2, "title": title, "columns": headings
                });
                let start = start.to_string();
                out.write_all(start.trim_end_matches('}').as_bytes())?;
                out.write_all(b",\"rows\":[")?;
                Body::Json(out)
            }
            FileFormat::Ods => {
                Body::Sheet(Box::new(Sheet::new(out, Format::Ods, &sheet_name(title))?))
            }
            FileFormat::Xlsx => {
                Body::Sheet(Box::new(Sheet::new(out, Format::Xlsx, &sheet_name(title))?))
            }
        };
        let mut file = Self {
            body,
            lines: 0,
            bytes: 0,
            totals: None,
        };
        if !matches!(file.body, Body::Json(_)) {
            let headings: Vec<_> = headings.iter().cloned().map(FileCell::Text).collect();
            file.write(&headings)?;
        }
        Ok(file)
    }

    /// Writes one line of the report.
    ///
    /// # Errors
    /// On a failure to write, or a file that would be over a limit.
    pub fn line(&mut self, cells: &[FileCell]) -> Result<(), FileError> {
        self.write(cells)?;
        self.lines += 1;
        Ok(())
    }

    /// Writes what the columns come to, after the last line. In a table it is one line more,
    /// with `label` in its first empty cell; in JSON it is apart, because it is not a line of
    /// the report.
    ///
    /// # Errors
    /// On a failure to write, or a file that would be over a limit.
    pub fn totals(&mut self, label: &str, mut cells: Vec<FileCell>) -> Result<(), FileError> {
        if matches!(self.body, Body::Json(_)) {
            self.totals = Some(json_line(&cells));
            return Ok(());
        }
        if let Some(empty) = (cells.iter_mut()).find(|cell| matches!(cell, FileCell::Empty)) {
            *empty = FileCell::Text(label.to_owned());
        }
        self.write(&cells)
    }

    fn write(&mut self, cells: &[FileCell]) -> Result<(), FileError> {
        let (written, most) = match &mut self.body {
            Body::Delimited { out, separator } => {
                let mut line = String::new();
                delimited(
                    &mut line,
                    cells.iter().map(|cell| match cell {
                        FileCell::Empty => ("", false),
                        FileCell::Text(text) => (text.as_str(), true),
                        FileCell::Number { shown, .. } => (shown.as_str(), false),
                    }),
                    *separator,
                );
                out.write_all(line.as_bytes())?;
                (line.len(), MAX_TEXT)
            }
            Body::Json(out) => {
                let line = if self.lines == 0 { "" } else { ",\n" }.to_owned() + &json_line(cells);
                out.write_all(line.as_bytes())?;
                (line.len(), MAX_TEXT)
            }
            Body::Sheet(sheet) => {
                // The headings are a row as well.
                if self.lines + 1 >= MAX_ROWS {
                    return Err(FileError::TooManyLines);
                }
                let long = |cell: &FileCell| matches!(cell, FileCell::Text(text) if text.encode_utf16().nth(MAX_CELL).is_some());
                if cells.iter().any(long) {
                    return Err(FileError::TooLongCell);
                }
                let written = sheet.row(cells.iter().map(|cell| match cell {
                    FileCell::Empty => SheetCell::Empty,
                    FileCell::Text(text) => SheetCell::Text(text),
                    FileCell::Number { plain, .. } => SheetCell::Number(plain),
                }))?;
                (written, MAX_SHEET)
            }
        };
        self.bytes += written as u64;
        if self.bytes > most {
            return Err(FileError::TooLarge);
        }
        Ok(())
    }

    /// Ends the file and says how many lines it has besides the headings.
    ///
    /// # Errors
    /// On a failure to write.
    pub fn finish(self) -> Result<(W, u64), FileError> {
        let out = match self.body {
            Body::Delimited { out, .. } => out,
            Body::Json(mut out) => {
                write!(out, "],\"total\":{}", self.lines)?;
                if let Some(totals) = self.totals {
                    write!(out, ",\"totals\":{totals}")?;
                }
                out.write_all(b"}")?;
                out
            }
            Body::Sheet(sheet) => sheet.finish()?,
        };
        Ok((out, self.lines))
    }
}

fn json_line(cells: &[FileCell]) -> String {
    let cells: Vec<_> = (cells.iter())
        .map(|cell| match cell {
            FileCell::Empty => "null".to_owned(),
            FileCell::Text(text) => serde_json::Value::from(text.as_str()).to_string(),
            FileCell::Number { plain, .. } => plain.clone(),
        })
        .collect();
    format!("[{}]", cells.join(","))
}

/// The title within what Excel takes for a sheet: 31 characters, without some signs.
fn sheet_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| match c {
            '\\' | '/' | '?' | '*' | '[' | ']' | ':' | '\'' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut units = 0;
    let name: String = name
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 31
        })
        .collect();
    let name = name.trim_end();
    if name.is_empty() { "-" } else { name }.to_owned()
}

/// Whether a spreadsheet would take `text` for a formula: some skip the spaces and tabs
/// before its sign.
pub(crate) fn reads_as_formula(text: &str) -> bool {
    text.trim_start().starts_with(['=', '+', '-', '@']) || text.starts_with(['\t', '\r', '\n'])
}

/// Adds a line of cells to `out`, each with whether it is text. A text a spreadsheet would
/// take for a formula gets an apostrophe before it.
pub fn delimited<'a>(
    out: &mut String,
    cells: impl Iterator<Item = (&'a str, bool)>,
    separator: char,
) {
    for (index, (value, text)) in cells.enumerate() {
        if index > 0 {
            out.push(separator);
        }
        let quoted = value.contains([separator, '"', '\r', '\n']);
        if quoted {
            out.push('"');
        }
        if text && reads_as_formula(value) {
            out.push('\'');
        }
        out.push_str(&value.replace('"', "\"\""));
        if quoted {
            out.push('"');
        }
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use calamine::{Data, Reader, open_workbook_auto_from_rs};

    use super::*;

    fn text(text: &str) -> FileCell {
        FileCell::Text(text.to_owned())
    }

    fn lines() -> Vec<Vec<FileCell>> {
        let amount = FileCell::Number {
            plain: "1050.50".into(),
            shown: "1050,50".into(),
        };
        vec![
            vec![text("=Été; & <x>\u{1}"), amount],
            vec![FileCell::Empty, text("-7")],
        ]
    }

    fn write(format: FileFormat, title: &str) -> Vec<u8> {
        let headings = ["Título".to_owned(), "Preço".to_owned()];
        let mut file = ReportFile::new(Cursor::new(Vec::new()), format, title, &headings).unwrap();
        for line in lines() {
            file.line(&line).unwrap();
        }
        let (out, lines) = file.finish().unwrap();
        assert_eq!(lines, 2);
        out.into_inner()
    }

    #[test]
    fn text_formats_hold_every_line_and_no_formula() {
        let csv = FileFormat::Delimited {
            separator: ';',
            bom: true,
        };
        assert_eq!(
            String::from_utf8(write(csv, "x")).unwrap(),
            "\u{feff}Título;Preço\r\n\"'=Été; & <x>\u{1}\";1050,50\r\n;'-7\r\n"
        );
        let json: serde_json::Value =
            serde_json::from_slice(&write(FileFormat::Json, "Preços {2026}")).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 2, "title": "Preços {2026}", "columns": ["Título", "Preço"],
                "rows": [["=Été; & <x>\u{1}", 1050.50], [null, "-7"]], "total": 2
            })
        );
    }

    #[test]
    fn totals_end_a_table_and_stay_apart_in_json() {
        let write = |format| {
            let headings = ["A", "B", "C"].map(str::to_owned);
            let mut file =
                ReportFile::new(Cursor::new(Vec::new()), format, "x", &headings).unwrap();
            let number = |plain: &str| FileCell::Number {
                plain: plain.to_owned(),
                shown: plain.replace('.', ","),
            };
            file.line(&[text("a"), number("1"), number("2.5")]).unwrap();
            let totals = vec![FileCell::Empty, number("1"), FileCell::Empty];
            file.totals("Total", totals).unwrap();
            let (out, lines) = file.finish().unwrap();
            assert_eq!(lines, 1);
            out.into_inner()
        };
        let csv = FileFormat::Delimited {
            separator: ';',
            bom: false,
        };
        assert_eq!(
            String::from_utf8(write(csv)).unwrap(),
            "A;B;C\r\na;1;2,5\r\nTotal;1;\r\n"
        );
        let json: serde_json::Value = serde_json::from_slice(&write(FileFormat::Json)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 2, "title": "x", "columns": ["A", "B", "C"],
                "rows": [["a", 1, 2.5]], "total": 1, "totals": [null, 1, null]
            })
        );
    }

    #[test]
    fn an_independent_reader_opens_the_spreadsheets() {
        for format in [FileFormat::Ods, FileFormat::Xlsx] {
            let bytes = write(format, "Acervo: preços [2026] de todas as unidades");
            let mut reader = open_workbook_auto_from_rs(Cursor::new(bytes)).unwrap();
            let range = reader
                .worksheet_range("Acervo  preços  2026  de todas")
                .unwrap();
            assert_eq!(range.height(), 3);
            assert_eq!(
                range.get((1, 0)),
                Some(&Data::String("=Été; & <x>\u{fffd}".into()))
            );
            assert_eq!(range.get((1, 1)), Some(&Data::Float(1050.5)));
            assert_eq!(range.get((2, 1)), Some(&Data::String("-7".into())));
        }
    }

    #[test]
    fn a_spreadsheet_refuses_what_it_would_cut() {
        let start = |format| ReportFile::new(Cursor::new(Vec::new()), format, "", &[]).unwrap();
        let long = [text(&"é".repeat(MAX_CELL + 1))];
        assert!(matches!(
            start(FileFormat::Xlsx).line(&long),
            Err(FileError::TooLongCell)
        ));
        assert!(
            start(FileFormat::Xlsx)
                .line(&[text(&"é".repeat(MAX_CELL))])
                .is_ok()
        );
        assert!(start(FileFormat::Json).line(&long).is_ok());

        let mut full = start(FileFormat::Ods);
        full.lines = MAX_ROWS - 2;
        assert!(full.line(&[]).is_ok());
        assert!(matches!(full.line(&[]), Err(FileError::TooManyLines)));
    }

    #[test]
    fn separated_values_quote_controls_and_protect_only_text() {
        for sep in [',', ';', '\t'] {
            let mut out = String::new();
            let odd = format!("a{sep}\"b\nc");
            let cells = [
                ("  =1", true),
                ("-2", false),
                ("001", true),
                (odd.as_str(), true),
            ];
            delimited(&mut out, cells.into_iter(), sep);
            assert_eq!(
                out,
                format!("'  =1{sep}-2{sep}001{sep}\"a{sep}\"\"b\nc\"\r\n")
            );
        }
    }
}
