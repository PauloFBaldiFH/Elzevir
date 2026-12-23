// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the blocks of the editor over the catalog, whole and exact
//! (docs/specs/operations/reports.md, "Report in the editor").

use std::sync::Arc;

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::catalog::{Aggregation, ColumnAggregate, InventorySource};
use elzevir_app::reports::compiler::Given;
use elzevir_app::reports::definition;
use elzevir_app::reports::studio::{Cell, Definition, Operation};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_web_templates::{CsvOptions, ReportStudio, SourceCounts};

use super::lines::{View, shown};
use super::questions::files::{Format, first_csv};
use super::questions::{Refused, Running};
use super::{Input, runs};
use crate::{AppState, render};

/// What the form of the result sends back to ask for another page of the same report.
const KEPT: [&str; 8] = [
    "definition",
    "sql",
    "value",
    "mode",
    "name",
    "id",
    "revision",
    "source_revision",
];

impl Input {
    /// How a CSV file is to be written: as the form of the result says, or as it starts.
    pub(super) fn csv(&self, state: &AppState) -> CsvOptions {
        if self.size.is_empty() {
            return first_csv(&state.inner.i18n);
        }
        CsvOptions {
            semicolon: self.csv_semicolon,
            bom: self.csv_bom,
        }
    }

    fn kept(&self) -> Vec<(String, String)> {
        let value = |name| match name {
            "definition" => Some(self.definition.clone()),
            "sql" => Some(self.sql.clone()),
            "value" => Some(self.value.to_string()),
            "mode" => Some(self.mode.clone()),
            "name" => Some(self.name.clone()),
            "id" => Some(self.id.to_string()),
            "revision" => Some(self.revision.to_string()),
            _ => self.source_revision.map(|revision| revision.to_string()),
        };
        KEPT.into_iter()
            .filter_map(|name| Some((name.to_owned(), value(name)?)))
            .collect()
    }

    /// The report with this definition, as this account runs it, and the answers it needs.
    fn running(
        &self,
        state: &AppState,
        account: &StaffAccount,
        blocks: &Definition,
    ) -> Option<(Running, Vec<Vec<Given>>)> {
        let report = definition::open(&serde_json::to_string(blocks).ok()?).ok()?;
        // Version 1 asks for at most one number.
        let answers = report
            .questions()
            .map(|_| vec![Given::Number(self.value)])
            .collect();
        let name = match self.name.trim() {
            "" => state.inner.i18n.get("studio-title"),
            name => name.to_owned(),
        };
        let running = Running {
            operator: account.id,
            can_export: account.permissions.contains(&Permission::ReportExport),
            reader: state.reports.clone()?,
            report: Arc::new(report),
            name,
        };
        Some((running, answers))
    }
}

/// Answers the buttons of the editor and of its result, for blocks over the catalog.
pub(super) async fn run(
    state: &AppState,
    account: &StaffAccount,
    input: &Input,
    mut page: ReportStudio<'_>,
) -> Response {
    let blocks = serde_json::from_str::<Definition>(&input.definition).ok();
    let running = blocks
        .as_ref()
        .and_then(|blocks| Some((blocks, input.running(state, account, blocks)?)));
    let Some((blocks, (running, answers))) = running else {
        page.message = Some("studio-invalid-blocks");
        return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
    };
    let refuse = |mut page: ReportStudio<'_>, (status, why): Refused| {
        page.refusal = Some(why);
        (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
    };
    let view = View::read(|name| match name {
        "page" => Some(&input.page),
        "size" => Some(&input.size),
        "sort" => Some(&input.sort),
        "sorted" => Some(&input.sorted),
        _ => None,
    });
    let (ran, response) = match input.format.as_str() {
        "count" => {
            if blocks.count.is_some() {
                page.message = Some("studio-count-scope");
                return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
            }
            match count(state, account, input, blocks).await {
                Ok(counts) => page.matching_items = Some(counts),
                Err(refused) => return refuse(page, refused),
            }
            ((Operation::Count, None), draw(&page))
        }
        "html" => {
            let report = Arc::clone(&running.report);
            match running.run(state, answers, view).await {
                Ok((view, lines)) => {
                    let file = page.can_export.then(|| input.csv(state));
                    let lines = shown(page.t, &report, view, lines, input.kept(), file);
                    page.lines = Some(lines);
                }
                Err(refused) => return refuse(page, refused),
            }
            ((Operation::Browse, None), draw(&page))
        }
        format => {
            let Some(format) = Format::named(format, &input.csv(state)) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            match running.download(state, answers, view, format).await {
                Ok((file, _)) => ((Operation::Full, Some(format.noted)), file),
                Err(refused) => return refuse(page, refused),
            }
        }
    };
    runs::release(state, account.id, input, ran, response).await
}

fn draw(page: &ReportStudio<'_>) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], render(page)).into_response()
}

/// How many rows the report has with and without what its source is told apart by.
async fn count(
    state: &AppState,
    account: &StaffAccount,
    input: &Input,
    blocks: &Definition,
) -> Result<SourceCounts, Refused> {
    let failed = || {
        let t = &state.inner.i18n;
        (StatusCode::SERVICE_UNAVAILABLE, t.get("studio-run-failed"))
    };
    let source = InventorySource::for_version(blocks.version).ok_or_else(failed)?;
    let two = Definition {
        version: blocks.version,
        count: Some(Aggregation::Uniform(ColumnAggregate::Present)),
        group_by: vec![source.count_dimension()],
        columns: source.row_key().iter().take(1).copied().collect(),
        filter: blocks.filter.clone(),
    };
    let (running, answers) = input.running(state, account, &two).ok_or_else(failed)?;
    let (_, page) = running.run(state, answers, View::read(|_| None)).await?;
    let mut counts = SourceCounts::default();
    for line in &page.lines {
        match line.as_slice() {
            [Some(Cell::Integer(which)), Some(Cell::Integer(rows))] => {
                let rows = u64::try_from(*rows).map_err(|_| failed())?;
                if *which == 0 {
                    counts.zero = rows;
                } else {
                    counts.one = rows;
                }
            }
            _ => return Err(failed()),
        }
    }
    Ok(counts)
}
