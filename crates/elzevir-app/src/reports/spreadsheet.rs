// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-sheet `OpenDocument` and Office Open XML exports of bounded analytical previews.

use std::fmt::Write as _;
use std::io::{Cursor, Write};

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

type Package = ZipWriter<Cursor<Vec<u8>>>;

fn part(zip: &mut Package, name: &str, text: &str) -> ZipResult<()> {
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
const BOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Inventory" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const SHEET_REL: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;
const MANIFEST: &str = r#"<manifest:manifest manifest:version="1.2" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet" manifest:version="1.2"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;
const ODS_START: &str = r#"<office:document-content office:version="1.2" xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet><table:table table:name="Inventory">"#;

/// Serializes a bounded preview, using explicit text cells for headings and text values.
///
/// # Errors
/// Refuses oversized tables, invalid XML characters or a ZIP encoding error.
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
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let (mut sheet, row_start, row_end, end, file) = match format {
        Format::Ods => {
            part(
                &mut zip,
                "mimetype",
                "application/vnd.oasis.opendocument.spreadsheet",
            )?;
            part(&mut zip, "META-INF/manifest.xml", MANIFEST)?;
            (
                String::from(ODS_START),
                "<table:table-row>",
                "</table:table-row>",
                "</table:table></office:spreadsheet></office:body></office:document-content>",
                "content.xml",
            )
        }
        Format::Xlsx => {
            part(&mut zip, "[Content_Types].xml", TYPES)?;
            part(&mut zip, "_rels/.rels", ROOT)?;
            part(&mut zip, "xl/workbook.xml", BOOK)?;
            part(&mut zip, "xl/_rels/workbook.xml.rels", SHEET_REL)?;
            (
                String::from(
                    r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
                ),
                "<row>",
                "</row>",
                "</sheetData></worksheet>",
                "xl/worksheets/sheet1.xml",
            )
        }
    };
    let headings = preview
        .columns
        .iter()
        .map(|s| Some(Cell::Text(s.clone())))
        .collect::<Vec<_>>();
    for row in std::iter::once(&headings).chain(&preview.rows) {
        sheet.push_str(row_start);
        for cell in row {
            write_cell(&mut sheet, cell.as_ref(), format)?;
        }
        sheet.push_str(row_end);
    }
    sheet.push_str(end);
    part(&mut zip, file, &sheet)?;
    Ok(zip.finish()?.into_inner())
}

fn write_cell(xml: &mut String, cell: Option<&Cell>, format: Format) -> std::io::Result<()> {
    let Some(cell) = cell else {
        xml.push_str(match format {
            Format::Ods => "<table:table-cell/>",
            Format::Xlsx => "<c/>",
        });
        return Ok(());
    };
    // Excel retains 15 significant decimal digits. Preserve longer integer IDs exactly.
    let text = matches!(cell, Cell::Text(_) | Cell::Amount(_))
        || matches!(cell, Cell::Integer(i) if i.unsigned_abs() >= 1_000_000_000_000_000);
    let value = cell.to_string();
    if value.chars().any(
        |c| matches!(c, '\0'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'|'\u{fffe}'|'\u{ffff}'),
    ) {
        return Err(std::io::Error::other("invalid XML character"));
    }
    let escaped = quick_xml::escape::escape(&value);
    match (format, text) {
        (Format::Xlsx, true) => write!(xml, r#"<c t="inlineStr"><is><t xml:space="preserve">{escaped}</t></is></c>"#),
        (Format::Xlsx, false) => write!(xml, "<c><v>{escaped}</v></c>"),
        (Format::Ods, true) => write!(xml, r#"<table:table-cell office:value-type="string" office:string-value="{escaped}"><text:p>{escaped}</text:p></table:table-cell>"#),
        (Format::Ods, false) => write!(xml, r#"<table:table-cell office:value-type="float" office:value="{escaped}"><text:p>{escaped}</text:p></table:table-cell>"#),
    }.map_err(std::io::Error::other)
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
