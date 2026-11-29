// SPDX-License-Identifier: GPL-3.0-or-later
//! Generate the complete inventory export privately before advertising a successful download.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::studio::{Definition, Preview, PreviewError};
use tokio::sync::OwnedSemaphorePermit;

use crate::AppState;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_mins(1);

#[derive(Clone, Copy)]
pub(super) enum Format {
    Csv,
    Tsv,
    Json,
}

impl Format {
    pub(super) fn from_action(action: &str) -> Option<Self> {
        match action {
            "full_csv" => Some(Self::Csv),
            "full_tsv" => Some(Self::Tsv),
            "full_json" => Some(Self::Json),
            _ => None,
        }
    }

    fn attachment(self) -> (&'static str, &'static str) {
        match self {
            Self::Csv => ("text/csv; charset=utf-8", "inventory-full.csv"),
            Self::Tsv => (
                "text/tab-separated-values; charset=utf-8",
                "inventory-full.tsv",
            ),
            Self::Json => ("application/json", "inventory-full.json"),
        }
    }
}

pub(super) struct Export {
    format: Format,
    wrote_rows: bool,
    file: File,
    bytes: u64,
    slot: OwnedSemaphorePermit,
}

impl Export {
    fn append(&mut self, page: &Preview, first: bool, last: bool) -> Result<(), StatusCode> {
        let chunk = match self.format {
            Format::Csv | Format::Tsv => {
                let separator = if matches!(self.format, Format::Csv) {
                    ','
                } else {
                    '\t'
                };
                let mut text = String::new();
                crate::report_download::append_delimited(&mut text, page, separator, first);
                text.into_bytes()
            }
            Format::Json => {
                let mut bytes = Vec::new();
                if first {
                    bytes.extend_from_slice(br#"{"version":1,"scope":"full_inventory","columns":"#);
                    serde_json::to_writer(&mut bytes, &page.columns)
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    bytes.extend_from_slice(br#","rows":["#);
                }
                for row in &page.rows {
                    if self.wrote_rows {
                        bytes.push(b',');
                    }
                    serde_json::to_writer(&mut bytes, row)
                        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                    self.wrote_rows = true;
                }
                if last {
                    bytes.extend_from_slice(b"]}");
                }
                bytes
            }
        };
        self.bytes += chunk.len() as u64;
        if self.bytes > MAX_BYTES {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        self.file
            .write_all(&chunk)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }

    pub(super) fn response(self) -> Response {
        let (mime, name) = self.format.attachment();
        let reader: Box<dyn Read + Send> = Box::new(self.file);
        (
            [
                (header::CONTENT_TYPE, mime.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{name}\""),
                ),
                (header::CACHE_CONTROL, "no-store".to_owned()),
                (header::CONTENT_LENGTH, self.bytes.to_string()),
            ],
            crate::repository::stream(reader.take(self.bytes), self.slot),
        )
            .into_response()
    }
}

pub(super) async fn prepare(
    state: &AppState,
    definition: Definition,
    value: i64,
    format: Format,
) -> Result<Export, StatusCode> {
    let reader = state.reports.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let slot = Arc::clone(&state.inner.report_slots)
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let file = tokio::task::spawn_blocking(tempfile::tempfile)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let mut export = Export {
        format,
        wrote_rows: false,
        file,
        bytes: 0,
        slot,
    };
    let mut after = None;
    let deadline = Instant::now() + MAX_TIME;
    loop {
        let reader = Arc::clone(reader);
        let definition = definition.clone();
        // Ownership crosses the blocking boundary one page at a time. If the request
        // disappears, only this page can finish before the file and permit drop.
        let (updated, next) = tokio::task::spawn_blocking(move || {
            if Instant::now() >= deadline {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            let (page, next) = reader
                .inventory_page(definition, value, after)
                .map_err(|err| match err {
                    PreviewError::Refused => StatusCode::UNPROCESSABLE_ENTITY,
                    PreviewError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                })?;
            export.append(&page, after.is_none(), next.is_none())?;
            if next.is_none() {
                export
                    .file
                    .rewind()
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            }
            if Instant::now() >= deadline {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            Ok((export, next))
        })
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??;
        if next.is_none() {
            return Ok(updated);
        }
        export = updated;
        after = next;
    }
}
