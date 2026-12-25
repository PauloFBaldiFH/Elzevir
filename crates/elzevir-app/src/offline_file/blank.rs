// SPDX-License-Identifier: GPL-3.0-or-later
//! The spreadsheet to fill in: the four headings, every cell of the columns as text, so that a
//! barcode keeps its zeros, and the acts offered in a list
//! (docs/specs/circulation/offline.md, item 33).

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use quick_xml::escape::escape;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::MAX_OFFLINE_LINES;

/// What the spreadsheet says, in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlankSheet {
    /// The name of the sheet.
    pub name: String,
    /// The headings, in the order of [`super::Column::ALL`].
    pub headings: [String; 4],
    /// The three acts, as the list of the second column offers them.
    pub acts: [String; 3],
}

const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
const ROOT: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const PARTS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
/// Style 1 is text (the format 49, `@`), and style 2 is text in bold.
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="49" fontId="1" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyFont="1"/></cellXfs></styleSheet>"#;

impl BlankSheet {
    /// The `.xlsx` with nothing under the headings.
    ///
    /// # Errors
    /// On a failure to write.
    pub fn xlsx(&self) -> std::io::Result<Vec<u8>> {
        let book = format!(
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            escape(self.name.as_str())
        );
        let sheet = self.sheet().map_err(std::io::Error::other)?;
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in [
            ("[Content_Types].xml", TYPES),
            ("_rels/.rels", ROOT),
            ("xl/workbook.xml", &book),
            ("xl/_rels/workbook.xml.rels", PARTS),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", &sheet),
        ] {
            zip.start_file(name, SimpleFileOptions::default())?;
            zip.write_all(text.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }

    fn sheet(&self) -> Result<String, std::fmt::Error> {
        let mut xml = String::from(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="4" width="24" style="1" customWidth="1"/></cols><sheetData><row r="1">"#,
        );
        for (column, heading) in ["A", "B", "C", "D"].iter().zip(&self.headings) {
            write!(
                xml,
                r#"<c r="{column}1" s="2" t="inlineStr"><is><t>{}</t></is></c>"#,
                escape(heading.as_str())
            )?;
        }
        // The heading takes the first row; the list only helps, and any other word is told
        // when the file is sent.
        write!(
            xml,
            r#"</row></sheetData><dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="B2:B{}"><formula1>"{}"</formula1></dataValidation></dataValidations></worksheet>"#,
            MAX_OFFLINE_LINES + 1,
            escape(self.acts.join(",").as_str())
        )?;
        Ok(xml)
    }
}
