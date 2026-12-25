// SPDX-License-Identifier: GPL-3.0-or-later
//! Only prepared Studio responses enter the audit. Never persist submitted text.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::studio::{
    Download, Operation, PreviewError, RecentRun, Run, RunRevision,
};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::StudioRun;

use super::{AppState, Input};

/// What the history of runs calls a sample on the screen or in a file.
pub(super) fn sample(format: &str) -> Option<(Operation, Option<Download>)> {
    let download = match format {
        "html" => None,
        "csv" => Some(Download::Csv),
        "tsv" => Some(Download::Tsv),
        "json" => Some(Download::Json),
        "ods" => Some(Download::Ods),
        "xlsx" => Some(Download::Xlsx),
        _ => return None,
    };
    Some((Operation::Preview, download))
}

/// Notes what ran, then lets the response go.
pub(super) async fn release(
    state: &AppState,
    operator: StaffId,
    input: &Input,
    (operation, download): (Operation, Option<Download>),
    response: Response,
) -> Response {
    if !response.status().is_success() {
        return response;
    }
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
                unsaved: false,
                // The form of the editor has no source with a patron.
                patron_fields: Vec::new(),
                sent_to: None,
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
            Operation::Kept => "studio-run-kept",
            Operation::Address => "studio-run-address",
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
