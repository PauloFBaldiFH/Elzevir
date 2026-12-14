// SPDX-License-Identifier: GPL-3.0-or-later
//! Parameterized circulation template, scoped independently of inventory drafts.

use std::sync::Arc;

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::catalog::{
    CIRCULATION_MEASURES, CirculationGroup, CirculationGrouping, CirculationRow,
};
use elzevir_app::reports::{Period, ReportError};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{I18n, ReportTable, StudioCirculation};
use jiff::civil::Date;
use serde::Deserialize;

use crate::patrons::today;
use crate::reports::{chart, csv};
use crate::security::tokens_match;
use crate::{AppState, render};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Html,
    Csv,
}

#[derive(Deserialize)]
pub(super) struct Filters {
    csrf: String,
    branch: i64,
    from: String,
    to: String,
    #[serde(default)]
    grouping: CirculationGrouping,
    format: Format,
}

impl Filters {
    fn period(&self) -> Result<Period, &'static str> {
        let day = |s: &str| Date::strptime("%Y-%m-%d", s).map_err(|_| "reports-bad-day");
        let period = Period::new(day(&self.from)?, day(&self.to)?).ok_or("reports-bad-period")?;
        period
            .fits_studio_circulation()
            .then_some(period)
            .ok_or("studio-circulation-range")
    }
}

pub(super) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    page(state, headers, None).await
}

pub(super) async fn run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(input): Form<Filters>,
) -> Response {
    page(state, headers, Some(input)).await
}

async fn page(state: AppState, headers: HeaderMap, input: Option<Filters>) -> Response {
    let (session, account) = match super::access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let export = input
        .as_ref()
        .is_some_and(|f| matches!(f.format, Format::Csv));
    let allowed = |a: &elzevir_app::staff::StaffAccount| {
        a.permissions.contains(&Permission::Circulation)
            && (!export || a.permissions.contains(&Permission::ReportExport))
    };
    if !allowed(&account)
        || input
            .as_ref()
            .is_some_and(|f| !tokens_match(&session.csrf, &f.csrf))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let operator = account.id;
    let branch = BranchId(input.as_ref().map_or(0, |f| f.branch));
    let grouping = input.as_ref().map(|f| f.grouping).unwrap_or_default();
    let period = input.as_ref().map(Filters::period).transpose();
    let Ok(Ok((lines, branches))) = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let lines = match period {
            Ok(Some(range)) => reader.circulation_totals(operator, branch, range, grouping)?,
            _ => None,
        };
        // Read assignments again outside the aggregate snapshot before delivery.
        Ok::<_, ReportError>((lines, reader.circulation_branches(operator)?))
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok((_, current)) = super::access(&state, &headers).await else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if current.id != operator || !allowed(&current) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let table = if let Some(filters) = &input {
        let Some((_, name)) = branches.iter().find(|(id, _)| *id == branch) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        if period.is_ok() && lines.is_none() {
            return StatusCode::FORBIDDEN.into_response();
        }
        let table = lines.map(|rows| grouped_table(t, name, grouping, &rows));
        if matches!(filters.format, Format::Csv)
            && let Some(table) = &table
        {
            let filename = match grouping {
                CirculationGrouping::Day => "circulacao-diaria",
                CirculationGrouping::Category => "circulacao-categorias",
            };
            return csv(filename, table);
        }
        table
    } else {
        None
    };
    let dates = input.map_or_else(
        || {
            let day = today(&state);
            (day.first_of_month().to_string(), day.to_string())
        },
        |f| (f.from, f.to),
    );
    let page = StudioCirculation {
        t,
        csrf: &session.csrf,
        branch: branch.0,
        by_category: grouping == CirculationGrouping::Category,
        dates,
        table,
        branches: branches
            .into_iter()
            .map(|(id, name)| (id.0, name))
            .collect(),
        can_export: current.permissions.contains(&Permission::ReportExport),
        refused: period.err(),
    };
    let status = if page.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

fn grouped_table(
    t: &I18n,
    branch: &str,
    grouping: CirculationGrouping,
    groups: &[CirculationRow],
) -> ReportTable {
    let mut table = ReportTable {
        headers: vec![t.get(grouping.label()), t.get("reports-branch")],
        rows: groups
            .iter()
            .map(|row| {
                let label = match &row.group {
                    CirculationGroup::Day(day) => day.to_string(),
                    CirculationGroup::Category(category) => category
                        .clone()
                        .unwrap_or_else(|| t.get("reports-no-category")),
                };
                vec![label, branch.to_owned()]
            })
            .collect(),
        charts: Vec::new(),
    };
    let mut total = vec![t.get("reports-total"), branch.to_owned()];
    for measure in CIRCULATION_MEASURES {
        table.headers.push(t.get(measure.label));
        let counts = groups.iter().map(measure.value);
        table
            .charts
            .push(chart(t, measure.label, &table.rows, counts.clone()));
        total.push(counts.clone().sum::<u64>().to_string());
        for (row, count) in table.rows.iter_mut().zip(counts) {
            row.push(count.to_string());
        }
    }
    table.rows.push(total);
    table
}
