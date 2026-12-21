// SPDX-License-Identifier: GPL-3.0-or-later
//! Only prepared Studio responses enter the audit. Never persist submitted text.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::studio::{
    Download, Operation, PreviewError, RecentRun, Run, RunRevision,
};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::StudioRun;

use super::{Action, AppState, Input};
use crate::inventory_snapshot::Format;

fn file(format: Format) -> Download {
    match format {
        Format::Csv(_) => Download::Csv,
        Format::Tsv => Download::Tsv,
        Format::Json => Download::Json,
    }
}

fn operation(full: Option<Action>, format: &str) -> Option<(Operation, Option<Download>)> {
    Some(match full {
        Some(Action::Summary(output)) => (Operation::Summary, output.map(file)),
        Some(Action::Count) => (Operation::Count, None),
        Some(Action::Download(output)) => (Operation::Full, Some(file(output))),
        None => match format {
            "browse" => (Operation::Browse, None),
            "html" => (Operation::Preview, None),
            "csv" => (Operation::Preview, Some(Download::Csv)),
            "tsv" => (Operation::Preview, Some(Download::Tsv)),
            "json" => (Operation::Preview, Some(Download::Json)),
            "ods" => (Operation::Preview, Some(Download::Ods)),
            "xlsx" => (Operation::Preview, Some(Download::Xlsx)),
            _ => return None,
        },
    })
}

pub(super) async fn release(
    state: &AppState,
    operator: StaffId,
    input: &Input,
    full: Option<Action>,
    response: Response,
) -> Response {
    if !response.status().is_success() {
        return response;
    }
    let Some((operation, download)) = operation(full, &input.format) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let sql = input.mode == "sql";
    let candidate = (input.id > 0 && input.revision > 0).then(|| input.draft());
    let recorded = tokio::task::spawn_blocking(move || {
        let mut saved = None;
        if let Some(draft) = candidate
            && let Some(current) = reader
                .draft(operator, draft.id, sql)
                .map_err(|_| PreviewError::Unavailable)?
            && current.revision == draft.revision
            && current.mode == draft.mode
            && current.body == draft.body
        {
            saved = Some(RunRevision {
                report_id: current.id,
                revision: current.revision,
            });
        }
        reader.record_run(
            operator,
            Run {
                sql,
                operation,
                download,
                saved,
            },
        )
    })
    .await;
    match recorded {
        Ok(Ok(())) => response,
        Ok(Err(PreviewError::Refused)) => StatusCode::FORBIDDEN.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(super) fn display(RecentRun { at, run, can_open }: RecentRun) -> StudioRun {
    StudioRun {
        at,
        can_open,
        saved: run.saved.map(|s| (s.report_id, s.revision)),
        editor: if run.sql {
            "studio-sql"
        } else {
            "studio-blocks"
        },
        operation: match run.operation {
            Operation::Preview => "studio-run-preview",
            Operation::Browse => "studio-run-page",
            Operation::Count => "studio-run-count",
            Operation::Summary => "studio-summary-title",
            Operation::Full => "studio-run-full",
        },
        download: run.download.map(|format| match format {
            Download::Csv => "CSV",
            Download::Tsv => "TSV",
            Download::Json => "JSON",
            Download::Ods => "ODS",
            Download::Xlsx => "XLSX",
        }),
    }
}
