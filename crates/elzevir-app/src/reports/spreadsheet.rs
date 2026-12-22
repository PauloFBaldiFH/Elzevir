// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-sheet `OpenDocument` and Office Open XML workbooks, written a row at a time.

use std::fmt::Write as _;
use std::io::{Cursor, Seek, Write};

use zip::{CompressionMethod, ZipWriter, result::ZipResult, write::SimpleFileOptions};

use super::studio::{Cell, Preview};

/// Supported workbook container.
#[derive(Clone, Copy)]
pub enum Format {
    /// `OpenDocument` 1.2 spreadsheet.
    Ods,
    /// Office Open XML spreadsheet.
    Xlsx,
}

/// Rows of a sheet at most, headings included: what both programs that open these files read.
pub const MAX_ROWS: u64 = 1_048_576;

/// Characters of a text cell at most, by the same measure.
pub const MAX_CELL: usize = 32_767;

fn part<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str, text: &str) -> ZipResult<()> {
    // In particular the OpenDocument mimetype must be first and uncompressed.
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )?;
    zip.write_all(text.as_bytes())?;
    Ok(())
}

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
const ROOT: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{name}" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const SHEET_REL: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
const MANIFEST: &str = r#"<manifest:manifest manifest:version="1.2" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet" manifest:version="1.2"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;
const XLSX_START: &str =
    r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#;
const ODS_START: &str = r#"<office:document-content office:version="1.2" xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet><table:table table:name="{name}">"#;

/// One cell of a sheet.
#[derive(Clone, Copy)]
pub enum SheetCell<'a> {
    /// No value.
    Empty,
    /// Text, never read as a formula.
    Text(&'a str),
    /// A number with a decimal point.
    Number(&'a str),
}

/// A workbook of one sheet, written a row at a time.
pub struct Sheet<W: Write + Seek> {
    zip: ZipWriter<W>,
    format: Format,
    /// The row being written, kept to use its memory again.
    xml: String,
}

impl<W: Write + Seek> Sheet<W> {
    /// Opens a workbook whose sheet has this name.
    ///
    /// # Errors
    /// On a failure to write.
    pub fn new(out: W, format: Format, name: &str) -> std::io::Result<Self> {
        let mut zip = ZipWriter::new(out);
        let name = quick_xml::escape::escape(name);
        let (file, start) = match format {
            Format::Ods => {
                part(
                    &mut zip,
                    "mimetype",
                    "application/vnd.oasis.opendocument.spreadsheet",
                )?;
                part(&mut zip, "META-INF/manifest.xml", MANIFEST)?;
                ("content.xml", ODS_START.replace("{name}", &name))
            }
            Format::Xlsx => {
                part(&mut zip, "[Content_Types].xml", TYPES)?;
                part(&mut zip, "_rels/.rels", ROOT)?;
                part(&mut zip, "xl/workbook.xml", &BOOK.replace("{name}", &name))?;
                part(&mut zip, "xl/_rels/workbook.xml.rels", SHEET_REL)?;
                ("xl/worksheets/sheet1.xml", XLSX_START.to_owned())
            }
        };
        // Much of a sheet is the same few tags, so the fastest level already does.
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(1));
        zip.start_file(file, options)?;
        zip.write_all(start.as_bytes())?;
        Ok(Self {
            zip,
            format,
            xml: String::new(),
        })
    }

    /// Writes one row, and says how many bytes it took before they were compressed.
    ///
    /// # Errors
    /// On a failure to write.
    pub fn row<'a>(
        &mut self,
        cells: impl IntoIterator<Item = SheetCell<'a>>,
    ) -> std::io::Result<usize> {
        let (start, end) = match self.format {
            Format::Ods => ("<table:table-row>", "</table:table-row>"),
            Format::Xlsx => ("<row>", "</row>"),
        };
        self.xml.clear();
        self.xml.push_str(start);
        for cell in cells {
            write_cell(&mut self.xml, cell, self.format).map_err(std::io::Error::other)?;
        }
        self.xml.push_str(end);
        self.zip.write_all(self.xml.as_bytes())?;
        Ok(self.xml.len())
    }

    /// Closes the workbook.
    ///
    /// # Errors
    /// On a failure to write.
    pub fn finish(mut self) -> std::io::Result<W> {
        self.zip.write_all(
            match self.format {
                Format::Ods => {
                    "</table:table></office:spreadsheet></office:body></office:document-content>"
                }
                Format::Xlsx => "</sheetData></worksheet>",
            }
            .as_bytes(),
        )?;
        Ok(self.zip.finish()?)
    }
}

/// Serializes a bounded preview, using explicit text cells for headings and text values.
///
/// # Errors
/// Refuses oversized tables or a ZIP encoding error.
pub fn workbook(preview: &Preview, format: Format) -> Result<Vec<u8>, std::io::Error> {
    if preview.columns.len() > 16
        || preview.rows.len() > 100
        || preview
            .rows
            .iter()
            .any(|r| r.len() != preview.columns.len())
    {
        return Err(std::io::Error::other("preview dimensions"));
    }
    let mut sheet = Sheet::new(Cursor::new(Vec::new()), format, "Inventory")?;
    sheet.row(preview.columns.iter().map(|text| SheetCell::Text(text)))?;
    for row in &preview.rows {
        let cells: Vec<_> = row
            .iter()
            .map(|cell| cell.as_ref().map(|cell| (cell, cell.to_string())))
            .collect();
        sheet.row(cells.iter().map(|cell| match cell {
            None => SheetCell::Empty,
            Some((Cell::Text(_) | Cell::Amount(_), text)) => SheetCell::Text(text),
            Some((Cell::Integer(_) | Cell::Real(_), number)) => SheetCell::Number(number),
        }))?;
    }
    Ok(sheet.finish()?.into_inner())
}

/// Excel keeps 15 significant digits, so a longer number, such as an identifier, is text.
fn is_exact(number: &str) -> bool {
    number.bytes().filter(u8::is_ascii_digit).count() <= 15
}

fn write_cell(xml: &mut String, cell: SheetCell<'_>, format: Format) -> std::fmt::Result {
    let (value, text) = match cell {
        SheetCell::Empty => {
            xml.push_str(match format {
                Format::Ods => "<table:table-cell/>",
                Format::Xlsx => "<c/>",
            });
            return Ok(());
        }
        SheetCell::Text(text) => (text, true),
        SheetCell::Number(number) => (number, !is_exact(number)),
    };
    // XML has no way to write these; the sign in their place says that something was there.
    let value = value.replace(
        |c| matches!(c, '\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}'),
        "\u{fffd}",
    );
    let escaped = quick_xml::escape::escape(&value);
    match (format, text) {
        (Format::Xlsx, true) => write!(
            xml,
            r#"<c t="inlineStr"><is><t xml:space="preserve">{escaped}</t></is></c>"#
        ),
        (Format::Xlsx, false) => write!(xml, "<c><v>{escaped}</v></c>"),
        (Format::Ods, true) => write!(
            xml,
            r#"<table:table-cell office:value-type="string" office:string-value="{escaped}"><text:p>{escaped}</text:p></table:table-cell>"#
        ),
        (Format::Ods, false) => write!(
            xml,
            r#"<table:table-cell office:value-type="float" office:value="{escaped}"><text:p>{escaped}</text:p></table:table-cell>"#
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, Reader, open_workbook_auto_from_rs};

    #[test]
    fn independent_reader_preserves_numbers_nulls_and_literal_text() {
        let preview = Preview {
            columns: vec!["ID".into(), "N".into(), "blank".into(), "label".into()],
            rows: vec![vec![
                Some(Cell::Text("00012".into())),
                Some(Cell::Integer(27)),
                None,
                Some(Cell::Text("=Été & <x>".into())),
            ]],
            sampled: 1,
            partial_source: false,
            partial_result: false,
        };
        for format in [Format::Xlsx, Format::Ods] {
            let mut reader =
                open_workbook_auto_from_rs(Cursor::new(workbook(&preview, format).unwrap()))
                    .unwrap();
            let range = reader.worksheet_range("Inventory").unwrap();
            assert_eq!(range.get((1, 0)), Some(&Data::String("00012".into())));
            assert_eq!(range.get((1, 1)), Some(&Data::Float(27.0)));
            assert_eq!(range.get((1, 2)), Some(&Data::Empty));
            assert_eq!(range.get((1, 3)), Some(&Data::String("=Été & <x>".into())));
        }
    }
}
