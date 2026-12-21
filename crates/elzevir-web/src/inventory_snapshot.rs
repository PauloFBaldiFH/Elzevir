// SPDX-License-Identifier: GPL-3.0-or-later
//! Count or export matching analytical rows in a single bounded read transaction.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::catalog::InventorySource;
use elzevir_app::reports::studio::{Cell, Definition, Preview, PreviewError};
use elzevir_web_templates::SourceCounts;
use tokio::sync::OwnedSemaphorePermit;

use crate::AppState;
use crate::report_download::Delimited;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_mins(1);

#[derive(Clone, Copy)]
pub(super) enum Format {
    Csv(Delimited),
    Tsv,
    Json,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Summary(Option<Format>),
    Count,
    Download(Format),
}

pub(super) enum Prepared {
    Summary(Preview, Option<Format>, InventorySource),
    Count(SourceCounts),
    Download(Export),
}

impl Action {
    pub(super) fn from_action(action: &str, csv: Delimited) -> Option<Self> {
        match action {
            "summary" => Some(Self::Summary(None)),
            "summary_csv" => Some(Self::Summary(Some(Format::Csv(csv)))),
            "summary_tsv" => Some(Self::Summary(Some(Format::Tsv))),
            "summary_json" => Some(Self::Summary(Some(Format::Json))),
            "count" => Some(Self::Count),
            "full_csv" => Some(Self::Download(Format::Csv(csv))),
            "full_tsv" => Some(Self::Download(Format::Tsv)),
            "full_json" => Some(Self::Download(Format::Json)),
            _ => None,
        }
    }
}

impl Format {
    pub(super) fn summary(self, source: InventorySource, result: &Preview) -> Response {
        let source = source.name();
        let (mime, extension) = self.attachment();
        let body = match self {
            Self::Csv(csv) => csv.encode(result, true),
            Self::Tsv => Delimited::TSV.encode(result, true),
            Self::Json => serde_json::json!({
                "version": 1, "scope": "full_summary", "source": source,
                "matched": result.sampled, "columns": result.columns, "rows": result.rows,
            })
            .to_string()
            .into_bytes(),
        };
        crate::report_download::attachment(
            mime,
            &format!("{source}-full-summary.{extension}"),
            body,
        )
    }

    fn attachment(self) -> (&'static str, &'static str) {
        match self {
            Self::Csv(_) => ("text/csv; charset=utf-8", "csv"),
            Self::Tsv => ("text/tab-separated-values; charset=utf-8", "tsv"),
            Self::Json => ("application/json", "json"),
        }
    }
}

pub(super) struct Export {
    format: Format,
    source: InventorySource,
    wrote_rows: bool,
    file: File,
    bytes: u64,
    slot: OwnedSemaphorePermit,
}

impl Export {
    fn append(&mut self, page: &Preview, last: bool) -> Result<(), PreviewError> {
        let first = self.bytes == 0;
        let chunk = match self.format {
            Format::Csv(csv) => csv.encode(page, first),
            Format::Tsv => Delimited::TSV.encode(page, first),
            Format::Json => {
                let mut bytes = Vec::new();
                if first {
                    let scope = match self.source {
                        InventorySource::Inventory | InventorySource::Bibliographic => {
                            "full_inventory"
                        }
                        InventorySource::WorkHoldings => "full_work_holdings",
                        InventorySource::HubHoldings => "full_hub_holdings",
                        InventorySource::InstanceHoldings => "full_instance_holdings",
                        InventorySource::Works => "full_works",
                        InventorySource::Hubs => "full_hubs",
                        InventorySource::WorkSubjects => "full_work_subjects",
                        InventorySource::InstanceIdentifiers => "full_instance_identifiers",
                        InventorySource::WorkRelations => "full_work_relations",
                        InventorySource::WorkLanguages => "full_work_languages",
                        InventorySource::Subjects => "full_subjects",
                        InventorySource::Agents => "full_agents",
                        InventorySource::Instances => "full_instances",
                        InventorySource::Contributions => "full_contributions",
                    };
                    write!(bytes, r#"{{"version":1,"scope":"{scope}","columns":"#)
                        .map_err(|_| PreviewError::Unavailable)?;
                    serde_json::to_writer(&mut bytes, &page.columns)
                        .map_err(|_| PreviewError::Unavailable)?;
                    bytes.extend_from_slice(br#","rows":["#);
                }
                for row in &page.rows {
                    if self.wrote_rows {
                        bytes.push(b',');
                    }
                    serde_json::to_writer(&mut bytes, row)
                        .map_err(|_| PreviewError::Unavailable)?;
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
            return Err(PreviewError::Refused);
        }
        self.file
            .write_all(&chunk)
            .map_err(|_| PreviewError::Unavailable)
    }

    pub(super) fn response(self) -> Response {
        let (mime, extension) = self.format.attachment();
        let reader: Box<dyn Read + Send> = Box::new(self.file);
        (
            [
                (header::CONTENT_TYPE, mime.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"inventory-full.{extension}\""),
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
    mut definition: Definition,
    value: i64,
    action: Action,
) -> Result<Prepared, StatusCode> {
    let reader = state.reports.clone().ok_or(StatusCode::NOT_FOUND)?;
    let slot = Arc::clone(&state.inner.report_slots)
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let deadline = Instant::now() + MAX_TIME;
    // Dropping the HTTP future closes the receiver, so the blocking worker
    // releases its snapshot at the next page boundary even after a disconnect.
    let (cancel, _request) = tokio::sync::oneshot::channel::<()>();
    tokio::task::spawn_blocking(move || {
        let check_request = || {
            if cancel.is_closed() || Instant::now() >= deadline {
                return Err(PreviewError::Refused);
            }
            Ok(())
        };
        check_request()?;
        let source =
            InventorySource::for_version(definition.version).ok_or(PreviewError::Refused)?;
        let mut result = match action {
            Action::Summary(format) => {
                return definition
                    .full_summary(reader.as_ref(), value, check_request)
                    .map(|result| Prepared::Summary(result, format, source));
            }
            Action::Count => {
                // Validate the submitted columns before substituting the chart dimension.
                if definition.sql().is_none() {
                    return Err(PreviewError::Refused);
                }
                definition.columns = vec![source.count_dimension()];
                Prepared::Count(SourceCounts::default())
            }
            Action::Download(format) => Prepared::Download(Export {
                format,
                source,
                wrote_rows: false,
                file: tempfile::tempfile().map_err(|_| PreviewError::Unavailable)?,
                bytes: 0,
                slot,
            }),
        };
        reader.visit_inventory_snapshot(&definition, value, &mut |page, last| {
            check_request()?;
            match &mut result {
                Prepared::Summary(..) => Err(PreviewError::Refused),
                Prepared::Count(count) => {
                    for row in &page.rows {
                        match row.as_slice() {
                            [Some(Cell::Integer(0))] => count.zero += 1,
                            [Some(Cell::Integer(1))] => count.one += 1,
                            _ => return Err(PreviewError::Unavailable),
                        }
                    }
                    Ok(())
                }
                Prepared::Download(export) => export.append(page, last),
            }
        })?;
        if let Prepared::Download(export) = &mut result {
            export
                .file
                .rewind()
                .map_err(|_| PreviewError::Unavailable)?;
        }
        check_request()?;
        Ok(result)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|err| match err {
        PreviewError::Refused => StatusCode::UNPROCESSABLE_ENTITY,
        PreviewError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    })
}
