// SPDX-License-Identifier: GPL-3.0-or-later
//! Circulation and patron templates, scoped independently of inventory drafts.

use std::sync::Arc;

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::catalog::{
    BRANCH_CIRCULATION_MEASURES, CIRCULATION_MEASURES, CirculationGroup, CirculationGrouping,
    CirculationRow,
};
use elzevir_app::reports::{
    BranchScope, CirculationLine, PatronGroup, PatronsLine, Period, ReportError,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{I18n, ReportTable, StudioCirculation};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::Deserialize;

use crate::patrons::today;
use crate::reports::{csv, grouped_counts, patrons_table};
use crate::security::tokens_match;
use crate::{AppState, render};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Html,
    Csv,
}

#[derive(Clone, Copy)]
pub(super) enum Template {
    Circulation,
    Comparison,
    Patrons,
}

#[derive(Deserialize)]
struct Filters {
    csrf: String,
    #[serde(deserialize_with = "selection")]
    branch: BranchScope,
    from: String,
    to: Option<String>,
    grouping: Option<CirculationGrouping>,
    format: Format,
}

fn selection<'de, D: serde::Deserializer<'de>>(input: D) -> Result<BranchScope, D::Error> {
    let value = String::deserialize(input)?;
    if value == "assigned" {
        Ok(BranchScope::Assigned)
    } else {
        value
            .parse()
            .map(|id| BranchScope::One(BranchId(id)))
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy)]
enum Query {
    Comparison(Period),
    Circulation(BranchId, Period, CirculationGrouping),
    Patrons(Date),
}

enum Lines {
    Comparison(Vec<CirculationLine>),
    Circulation(Vec<CirculationRow>, CirculationGrouping),
    Patrons(Vec<PatronsLine>),
}

impl Lines {
    fn table(
        &self,
        t: &I18n,
        scope: BranchScope,
        current: &[(BranchId, String)],
    ) -> Option<(&'static str, ReportTable)> {
        match scope {
            BranchScope::Assigned => {
                if !same_assignments(self, current) {
                    return None;
                }
                match self {
                    Self::Patrons(rows) => Some(("leitores-unidades", patrons_table(t, rows))),
                    Self::Comparison(rows) => Some((
                        "circulacao-unidades",
                        grouped_counts(
                            t,
                            rows,
                            &BRANCH_CIRCULATION_MEASURES,
                            &["reports-branch"],
                            |line| vec![line.branch.clone()],
                            None,
                        ),
                    )),
                    Self::Circulation(..) => None,
                }
            }
            BranchScope::One(id) => {
                let (_, branch) = current.iter().find(|(key, _)| *key == id)?;
                Some(match self {
                    Self::Comparison(_) => return None,
                    Self::Patrons(rows) => ("leitores", patrons_table(t, rows)),
                    Self::Circulation(rows, grouping) => {
                        let filename = match grouping {
                            CirculationGrouping::Day => "circulacao-diaria",
                            CirculationGrouping::Category => "circulacao-categorias",
                        };
                        (filename, grouped_table(t, branch, *grouping, rows))
                    }
                })
            }
        }
    }
}

// Each comparison and the fresh grant list include empty branches in name and ID order.
fn same_assignments(lines: &Lines, current: &[(BranchId, String)]) -> bool {
    if current.is_empty() {
        return false;
    }
    match lines {
        Lines::Patrons(rows) => {
            rows.iter()
                .map(|row| (&row.group, &row.branch))
                .zip(current)
                .all(|((group, branch), (id, name))| {
                    *group == PatronGroup::Home(*id) && branch == name
                })
                && rows.len() == current.len()
        }
        Lines::Comparison(rows) => rows
            .iter()
            .map(|row| (row.branch_id, &row.branch))
            .eq(current.iter().map(|(id, name)| (*id, name))),
        Lines::Circulation(..) => false,
    }
}

impl Template {
    fn dates(self, input: Option<Filters>, day: Date) -> (String, Option<(String, bool)>) {
        match (self, input) {
            (Self::Patrons, None) => (day.saturating_sub(1.year()).to_string(), None),
            (Self::Patrons, Some(f)) => (f.from, None),
            (Self::Circulation | Self::Comparison, None) => (
                day.first_of_month().to_string(),
                Some((day.to_string(), false)),
            ),
            (Self::Circulation | Self::Comparison, Some(f)) => {
                let by_category = f.grouping == Some(CirculationGrouping::Category);
                (f.from, Some((f.to.unwrap_or_default(), by_category)))
            }
        }
    }
}

impl Filters {
    fn query(&self, template: Template) -> Result<Query, &'static str> {
        let day = |s: &str| {
            let date = Date::strptime("%Y-%m-%d", s).map_err(|_| "reports-bad-day")?;
            (date.year() > 0).then_some(date).ok_or("reports-bad-day")
        };
        let from = day(&self.from)?;
        match template {
            Template::Patrons if self.to.is_none() && self.grouping.is_none() => {
                Ok(Query::Patrons(from))
            }
            Template::Patrons => Err("studio-patrons-range"),
            Template::Circulation | Template::Comparison => {
                let to = day(self.to.as_deref().unwrap_or_default())?;
                let period = Period::new(from, to).ok_or("reports-bad-period")?;
                if !period.fits_studio_circulation() {
                    return Err("studio-circulation-range");
                }
                match (template, self.branch, self.grouping) {
                    (Template::Comparison, BranchScope::Assigned, None) => {
                        Ok(Query::Comparison(period))
                    }
                    (Template::Comparison, _, _) => Err("studio-circulation-compare-hint"),
                    (Template::Circulation, BranchScope::One(branch), grouping) => Ok(
                        Query::Circulation(branch, period, grouping.unwrap_or_default()),
                    ),
                    _ => Err("studio-circulation-hint"),
                }
            }
        }
    }
}

pub(super) fn route(template: Template) -> axum::routing::MethodRouter<AppState> {
    axum::routing::get(move |State(state), headers| page(state, headers, template, None))
        .post(move |State(state), headers, Form(input)| page(state, headers, template, Some(input)))
        .layer(axum::extract::DefaultBodyLimit::max(2048))
}

async fn page(
    state: AppState,
    headers: HeaderMap,
    template: Template,
    input: Option<Filters>,
) -> Response {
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
    let scope = input
        .as_ref()
        .map_or(BranchScope::One(BranchId(0)), |f| f.branch);
    let query = input.as_ref().map(|f| f.query(template)).transpose();
    let Ok(Ok((lines, branches))) = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let lines = match query {
            Ok(Some(Query::Comparison(period))) => reader
                .circulation_by_branch(operator, period)?
                .map(Lines::Comparison),
            Ok(Some(Query::Circulation(branch, period, grouping))) => reader
                .circulation_totals(operator, branch, period, grouping)?
                .map(|rows| Lines::Circulation(rows, grouping)),
            Ok(Some(Query::Patrons(since))) => reader
                .patron_totals(operator, scope, since)?
                .map(Lines::Patrons),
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
    let table = if let Ok(Some(_)) = query {
        let Some((filename, table)) = lines
            .as_ref()
            .and_then(|rows| rows.table(t, scope, &branches))
        else {
            return StatusCode::FORBIDDEN.into_response();
        };
        if export {
            return csv(filename, &table);
        }
        Some(table)
    } else {
        None
    };
    let (from, period) = template.dates(input, today(&state));
    let page = StudioCirculation {
        t,
        comparison: matches!(template, Template::Comparison),
        csrf: &session.csrf,
        branch: match scope {
            BranchScope::One(id) => Some(id.0),
            BranchScope::Assigned => None,
        },
        from,
        period,
        table,
        branches: branches
            .into_iter()
            .map(|(id, name)| (id.0, name))
            .collect(),
        can_export: current.permissions.contains(&Permission::ReportExport),
        refused: query.err(),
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
    grouped_counts(
        t,
        groups,
        &CIRCULATION_MEASURES,
        &[grouping.label(), "reports-branch"],
        |row| {
            let label = match &row.group {
                CirculationGroup::Day(day) => day.to_string(),
                CirculationGroup::Category(category) => category
                    .clone()
                    .unwrap_or_else(|| t.get("reports-no-category")),
            };
            vec![label, branch.to_owned()]
        },
        Some(branch.to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_must_still_match_every_grant_before_delivery() {
        let patrons = Lines::Patrons(vec![PatronsLine {
            group: PatronGroup::Home(BranchId(1)),
            branch: "East".into(),
            patrons: 5,
            active: 3,
        }]);
        let events = Lines::Comparison(vec![CirculationLine {
            branch_id: BranchId(1),
            branch: "East".into(),
            category: None,
            checkouts: 2,
            returns: 1,
            local_uses: 0,
        }]);
        for rows in [patrons, events] {
            let east = (BranchId(1), "East".into());
            assert!(same_assignments(&rows, std::slice::from_ref(&east)));
            assert!(!same_assignments(&rows, &[]));
            assert!(!same_assignments(&rows, &[(BranchId(2), "East".into())]));
            assert!(!same_assignments(
                &rows,
                &[east, (BranchId(2), "West".into())]
            ));
        }
    }
}
