// SPDX-License-Identifier: GPL-3.0-or-later
//! Downloads of bounded report previews and full collection summaries.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::{
    spreadsheet::{Format, workbook},
    studio::{Cell, Preview},
};

#[derive(Clone, Copy)]
pub(super) struct Delimited {
    separator: char,
    bom: bool,
}

impl Delimited {
    pub(super) const TSV: Self = Self {
        separator: '\t',
        bom: false,
    };

    pub(super) fn csv(semicolon: bool, bom: bool) -> Self {
        Self {
            separator: if semicolon { ';' } else { ',' },
            bom,
        }
    }

    pub(super) fn encode(self, preview: &Preview, include_header: bool) -> Vec<u8> {
        let mut body = String::new();
        if include_header && self.bom {
            body.push('\u{feff}');
        }
        append_delimited(&mut body, preview, self.separator, include_header);
        body.into_bytes()
    }
}

pub(super) fn download(source: &str, format: &str, preview: &Preview, csv: Delimited) -> Response {
    let (mime, body) = match format {
        "ods" | "xlsx" => {
            let (kind, mime) = if format == "ods" { (Format::Ods, "application/vnd.oasis.opendocument.spreadsheet") }
                else { (Format::Xlsx, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet") };
            let Ok(bytes) = workbook(preview, kind) else { return StatusCode::UNPROCESSABLE_ENTITY.into_response(); };
            (mime, bytes)
        }
        "json" => ("application/json", serde_json::json!({
            "version":1, "columns":preview.columns, "rows":preview.rows, "sampled":preview.sampled,
            "partial_source":preview.partial_source, "partial_result":preview.partial_result
        }).to_string().into_bytes()),
        "csv" => ("text/csv; charset=utf-8", csv.encode(preview, true)),
        "tsv" => ("text/tab-separated-values; charset=utf-8", Delimited::TSV.encode(preview, true)),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    attachment(mime, &format!("{source}-preview.{format}"), body)
}

pub(super) fn attachment(mime: &str, name: &str, body: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (header::CACHE_CONTROL, "no-store".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        body,
    )
        .into_response()
}

fn append_delimited(body: &mut String, preview: &Preview, separator: char, include_header: bool) {
    if include_header {
        write_line(
            body,
            preview.columns.iter().map(|s| (s.clone(), true)),
            separator,
        );
    }
    for row in &preview.rows {
        write_line(
            body,
            row.iter().map(|cell| {
                (
                    cell.as_ref().map(ToString::to_string).unwrap_or_default(),
                    matches!(cell, Some(Cell::Text(_))),
                )
            }),
            separator,
        );
    }
}

fn write_line(out: &mut String, cells: impl Iterator<Item = (String, bool)>, separator: char) {
    for (index, (value, text)) in cells.enumerate() {
        if index > 0 {
            out.push(separator);
        }
        let quoted = value.contains([separator, '"', '\r', '\n']);
        if quoted {
            out.push('"');
        }
        if text
            && (value.trim_start().starts_with(['=', '+', '-', '@'])
                || value.starts_with(['\t', '\r', '\n']))
        {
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
    use super::*;

    #[test]
    fn separated_values_quote_controls_and_protect_only_text() {
        for sep in [',', ';', '\t'] {
            let mut out = String::new();
            write_line(
                &mut out,
                [
                    ("  =1".into(), true),
                    ("-2".into(), false),
                    ("001".into(), true),
                    (format!("a{sep}\"b\nc"), true),
                ]
                .into_iter(),
                sep,
            );
            assert_eq!(
                out,
                format!("'  =1{sep}-2{sep}001{sep}\"a{sep}\"\"b\nc\"\r\n")
            );
        }
    }
}
