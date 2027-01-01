// SPDX-License-Identifier: GPL-3.0-or-later
//! The CSV files of the lists and the fixed reports (docs/specs/catalog/inventory.md,
//! item 12), written as the report studio starts one: what opens in a spreadsheet of the
//! page's language with each value in its column and its accents.

use axum::body::Body;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::file::delimited;
use elzevir_web_templates::{CsvOptions, I18n};

/// How a CSV file is written until somebody says otherwise.
pub(crate) fn first_csv(t: &I18n) -> CsvOptions {
    CsvOptions {
        // Where the comma is the decimal mark, Excel takes the semicolon between cells.
        semicolon: t.decimal_separator() == ',',
        bom: true,
    }
}

/// The text of a file, or of a part of one.
pub(crate) struct CsvFile {
    separator: char,
    text: String,
}

impl CsvFile {
    /// A file that begins with the line `header_row`.
    pub(crate) fn new(t: &I18n, header_row: &[String]) -> Self {
        let options = first_csv(t);
        let mut file = Self {
            separator: if options.semicolon { ';' } else { ',' },
            text: String::new(),
        };
        if options.bom {
            file.text.push('\u{feff}');
        }
        file.line(header_row);
        file
    }

    /// Adds a line, every cell safe for a spreadsheet.
    pub(crate) fn line(&mut self, cells: &[String]) {
        let cells = cells.iter().map(|cell| (cell.as_str(), true));
        delimited(&mut self.text, cells, self.separator);
    }

    /// The lines written since the last time, for a file sent in parts.
    pub(crate) fn take(&mut self) -> String {
        std::mem::take(&mut self.text)
    }

    /// The whole file, called `name`.
    pub(crate) fn response(self, name: &str) -> Response {
        csv_response(name, self.text.into())
    }
}

/// A file with `header_row` and `rows`, called `name`.
pub(crate) fn csv_file(
    t: &I18n,
    name: &str,
    header_row: &[String],
    rows: &[Vec<String>],
) -> Response {
    let mut file = CsvFile::new(t, header_row);
    for row in rows {
        file.line(row);
    }
    file.response(name)
}

/// `body` as a file called `name`.
pub(crate) fn csv_response(name: &str, body: Body) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(t: &I18n, cells: &[&str]) -> String {
        let cells: Vec<String> = cells.iter().map(|cell| (*cell).to_owned()).collect();
        let mut file = CsvFile::new(t, &["Ação".to_owned()]);
        file.line(&cells);
        file.take()
    }

    #[test]
    fn the_columns_are_apart_where_the_page_s_language_opens_them() {
        let cells = ["1000,00", "a; b", "say \"hi\"", "two\nlines"];
        assert_eq!(
            written(&I18n::portuguese().unwrap(), &cells),
            "\u{feff}Ação\r\n1000,00;\"a; b\";\"say \"\"hi\"\"\";\"two\nlines\"\r\n"
        );
        assert_eq!(
            written(&I18n::english().unwrap(), &cells),
            "\u{feff}Ação\r\n\"1000,00\",a; b,\"say \"\"hi\"\"\",\"two\nlines\"\r\n"
        );
    }

    #[test]
    fn no_cell_is_a_formula_even_after_a_space_or_a_tab() {
        let cells = ["=1+1", "-5", " =1+1", "\t@x", "a=b"];
        assert_eq!(
            written(&I18n::english().unwrap(), &cells).lines().nth(1),
            Some("'=1+1,'-5,' =1+1,'\t@x,a=b")
        );
    }
}
