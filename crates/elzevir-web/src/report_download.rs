// SPDX-License-Identifier: GPL-3.0-or-later
//! Downloads of bounded report previews and full collection summaries.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::{
    file::delimited,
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
        let columns = preview.columns.iter().map(|name| (name.as_str(), true));
        delimited(body, columns, separator);
    }
    for row in &preview.rows {
        let cells: Vec<_> = row
            .iter()
            .map(|cell| {
                (
                    cell.as_ref().map(ToString::to_string).unwrap_or_default(),
                    matches!(cell, Some(Cell::Text(_))),
                )
            })
            .collect();
        let cells = cells.iter().map(|(cell, text)| (cell.as_str(), *text));
        delimited(body, cells, separator);
    }
}
