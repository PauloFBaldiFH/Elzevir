// SPDX-License-Identifier: GPL-3.0-or-later
//! Generate the complete CSV privately before advertising a successful download.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::studio::{Definition, PreviewError};
use tokio::sync::OwnedSemaphorePermit;

use crate::AppState;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_mins(1);

pub(super) struct Export {
    file: File,
    bytes: u64,
    slot: OwnedSemaphorePermit,
}

impl Export {
    pub(super) fn response(self) -> Response {
        let reader: Box<dyn Read + Send> = Box::new(self.file);
        (
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"inventory-full.csv\"".to_owned(),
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
            let mut chunk = String::new();
            crate::report_download::append_delimited(&mut chunk, &page, ',', after.is_none());
            export.bytes += chunk.len() as u64;
            if export.bytes > MAX_BYTES {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            export
                .file
                .write_all(chunk.as_bytes())
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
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
