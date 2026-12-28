// SPDX-License-Identifier: GPL-3.0-or-later
//! The fixed reports, on the page or as CSV (docs/specs/operations/reports.md, items 10
//! to 13).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::catalog::{
    BRANCH_CIRCULATION_MEASURES, CountMeasure, GIFT_MEASURES, PATRON_MEASURES,
};
use elzevir_app::reports::{
    CirculationLine, CollectionLine, GiftLine, MoneyLine, OPEN_LOANS_PER_PAGE, PatronGroup,
    PatronsLine, PaymentsLine, Period, RETURNS_PER_PAGE, ReportError, ReportReader,
};
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{I18n, ReportChart, ReportTable, StaffReports};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::money;
use crate::icons::content_badge;
use crate::inventory::cell;
use crate::patrons::{shown, today};
use crate::return_when::moment;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};
use elzevir_app::reports::institution::may_run;
use elzevir_app::staff::{Permission, StaffAccount};

/// Whether the operator may read the circulation reports, as `circulation_access` checks
/// it; the stored account is read again on the page.
pub(crate) fn reads_circulation(state: &AppState, session: &ActiveSession) -> bool {
    state.reports.is_some() && session.identity.can(Permission::OperateDesk)
}

/// Query string of `/equipe/relatorios`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ReportParams {
    relatorio: String,
    de: String,
    ate: String,
    desde: String,
    formato: String,
}

/// What was asked, once read.
enum Asked {
    /// One of the reports of [`ReportReader`].
    Fixed(Fixed),
    /// The uses of the cash registers, which belong to their module.
    CashUses(Period),
}

enum Fixed {
    Circulation(Period),
    Collection,
    Patrons(Date),
    Payments(Period),
    Gifts(Period),
}

pub(super) async fn staff_access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, StaffAccount), Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    let directory = Arc::clone(&state.inner.staff);
    let login = session.identity.login.clone();
    let account = tokio::task::spawn_blocking(move || directory.by_login(&login))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))?
        .filter(|a| {
            a.id == session.identity.id && a.permissions.contains(&Permission::StaffInterface)
        })
        .ok_or_else(|| Box::new(StatusCode::FORBIDDEN.into_response()))?;
    Ok((session, account))
}

/// `GET /equipe/relatorios`: the forms, and the report asked for, on the page or as CSV
/// (items 10 to 13).
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ReportParams>,
) -> Response {
    let (session, account) = match staff_access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let circulation = account.permissions.contains(&Permission::OperateDesk);
    let studio = account.permissions.contains(&Permission::ReportStudio);
    let runs = may_run(&account.permissions);
    let payments = account.permissions.contains(&Permission::ReceivePayments);
    let cash = crate::cash::operates(&state, &session);
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let today = today(&state);
    let from = or_default(&params.de, today.first_of_month());
    let to = or_default(&params.ate, today);
    let since = or_default(&params.desde, today.saturating_sub(1.year()));
    let t = &state.inner.i18n;
    let asked = match asked(&params) {
        Ok(Some(Asked::Fixed(Fixed::Payments(_)))) if !payments => {
            Err((StatusCode::FORBIDDEN, Some("reports-payments-refused")))
        }
        // While the module is off there is no such report.
        Ok(Some(Asked::CashUses(_))) if state.modules.cash().is_none() => {
            Err((StatusCode::UNPROCESSABLE_ENTITY, Some("reports-unknown")))
        }
        Ok(Some(Asked::CashUses(_))) if !cash => {
            Err((StatusCode::FORBIDDEN, Some("reports-cash-refused")))
        }
        Ok(asked) => Ok(asked),
        Err(refused) => Err((StatusCode::UNPROCESSABLE_ENTITY, refused)),
    };
    let asked = match asked {
        Ok(asked) => asked,
        Err((status, refused)) => {
            let page = StaffReports {
                circulation,
                payments,
                cash,
                studio,
                runs,
                t,
                report: &params.relatorio,
                from: &from,
                to: &to,
                since: &since,
                refused,
                table: None,
                csv_url: None,
            };
            return (status, render(&page)).into_response();
        }
    };
    let table = match asked {
        None => None,
        Some(Asked::CashUses(period)) => {
            match crate::cash::ended_table(&state, &session, period).await {
                Ok(table) => table,
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
        Some(Asked::Fixed(asked)) => match read(reader, asked).await {
            Ok(lines) => Some(table(t, &lines)),
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
    };
    if params.formato == "csv" {
        return match table {
            Some(table) => csv(&params.relatorio, &table),
            None => StatusCode::BAD_REQUEST.into_response(),
        };
    }
    let csv_url = table.as_ref().map(|_| csv_url(&params));
    render(&StaffReports {
        circulation,
        payments,
        cash,
        studio,
        runs,
        t,
        report: &params.relatorio,
        from: &from,
        to: &to,
        since: &since,
        refused: None,
        table,
        csv_url,
    })
}

/// Query string of the open loans.
#[derive(Default, Deserialize)]
pub(crate) struct OpenLoansQuery {
    #[serde(default)]
    pagina: String,
    due_before: Option<Date>,
}

/// The address of `page` of the open loans, with the same cutoff.
fn open_loans_url(due_before: Option<Date>, page: usize) -> String {
    let cutoff = due_before.map_or_else(String::new, |day| format!("&due_before={day}"));
    format!("/equipe/relatorios/emprestimos?pagina={page}{cutoff}")
}

/// `GET /equipe/relatorios/emprestimos`: the open loans at the account's report branches
/// (reports.md, "Report branches").
pub(crate) async fn open_loans(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OpenLoansQuery>,
) -> Response {
    let (operator, reader) = match circulation_access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let due_before = query.due_before;
    let page: usize = query.pagina.trim().parse().unwrap_or(1).clamp(1, 100_000);
    let Ok(Ok(read)) =
        tokio::task::spawn_blocking(move || reader.open_loans(operator, page, due_before)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = usize::try_from(read.total)
        .unwrap_or(usize::MAX)
        .div_ceil(OPEN_LOANS_PER_PAGE)
        .max(1);
    if page > last {
        return Redirect::to(&open_loans_url(due_before, last)).into_response();
    }
    let scope = scope(&state, operator).await;
    let t = &state.inner.i18n;
    let shown = (read.rows.len(), read.total);
    let page = elzevir_web_templates::OpenLoans {
        t,
        scope,
        due_before: due_before.unwrap_or_else(|| today(&state)).to_string(),
        filtered: due_before.is_some(),
        range: (shown.0 > 0)
            .then(|| crate::overdue_loans::range(t, page, OPEN_LOANS_PER_PAGE, shown)),
        previous_url: (page > 1).then(|| open_loans_url(due_before, page - 1)),
        next_url: (page < last).then(|| open_loans_url(due_before, page + 1)),
        rows: read
            .rows
            .into_iter()
            .map(|loan| {
                let barcode = loan.barcode.unwrap_or_else(|| t.get("loans-no-barcode"));
                let due = moment(t, loan.due);
                ([loan.branch, barcode, loan.title, due], loan.days_overdue)
            })
            .collect(),
    };
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

async fn circulation_access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(elzevir_app::staff::StaffId, Arc<dyn ReportReader>), Box<Response>> {
    let (_, account) = staff_access(state, headers).await?;
    if !account.permissions.contains(&Permission::OperateDesk) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let reader = state
        .reports
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    Ok((account.id, reader))
}

/// The sentence that names the account's report branches, or says it has none and who
/// grants them (reports.md, "Report branches"); empty when they cannot be read, since the
/// rows below already follow the grants.
async fn scope(state: &AppState, operator: elzevir_app::staff::StaffId) -> String {
    let Some(profiles) = state.staff_profiles.clone() else {
        return String::new();
    };
    let read = tokio::task::spawn_blocking(move || profiles.report_branches(operator)).await;
    let Ok(Ok(Some((_, branches)))) = read else {
        return String::new();
    };
    let names: Vec<String> = branches
        .into_iter()
        .filter(|branch| branch.granted)
        .map(|branch| branch.name)
        .collect();
    let t = &state.inner.i18n;
    if names.is_empty() {
        t.get("reports-branches-none")
    } else {
        t.get_with("reports-branches-yours", "branches", &names.join(", "))
    }
}

#[derive(Deserialize)]
pub(crate) struct ReturnsQuery {
    day: Option<Date>,
    #[serde(default)]
    pagina: String,
}

/// The address of `page` of the returns of `day`.
fn returns_url(day: Date, page: usize) -> String {
    format!("/equipe/relatorios/devolucoes?day={day}&pagina={page}")
}

pub(crate) async fn daily_returns(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReturnsQuery>,
) -> Response {
    let (operator, reader) = match circulation_access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let day = query.day.unwrap_or_else(|| today(&state));
    let page: usize = query.pagina.trim().parse().unwrap_or(1).clamp(1, 100_000);
    let Ok(Ok(read)) =
        tokio::task::spawn_blocking(move || reader.daily_returns(operator, day, page)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = usize::try_from(read.total)
        .unwrap_or(usize::MAX)
        .div_ceil(RETURNS_PER_PAGE)
        .max(1);
    if page > last {
        return Redirect::to(&returns_url(day, last)).into_response();
    }
    let scope = scope(&state, operator).await;
    let t = &state.inner.i18n;
    let page = elzevir_web_templates::DailyReturns {
        t,
        scope,
        day: day.to_string(),
        range: returns_range(t, page, read.rows.len(), read.total),
        previous_url: (page > 1).then(|| returns_url(day, page - 1)),
        next_url: (page < last).then(|| returns_url(day, page + 1)),
        rows: read
            .rows
            .into_iter()
            .map(|row| {
                // A deleted Item leaves its returns behind, without its barcode.
                let (barcode, title) = match row.title {
                    Some(title) => (
                        row.barcode.unwrap_or_else(|| t.get("loans-no-barcode")),
                        title,
                    ),
                    None => (String::new(), t.get("reports-item-gone")),
                };
                [row.branch, barcode, title, moment(t, row.returned_at)]
            })
            .collect(),
    };
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

/// "Returns 1 to 50 of 120".
fn returns_range(t: &I18n, page: usize, shown: usize, total: u64) -> String {
    let whole = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let before = whole((page - 1).saturating_mul(RETURNS_PER_PAGE));
    t.get_numbers(
        "reports-returns-range",
        &[
            ("first", before.saturating_add(1)),
            ("last", before.saturating_add(whole(shown))),
            ("total", total),
        ],
    )
}

/// The typed value, else the default day.
fn or_default(typed: &str, day: Date) -> String {
    if typed.is_empty() {
        day.to_string()
    } else {
        typed.to_owned()
    }
}

/// The report asked for, `None` for none, or the key of why it is refused.
fn asked(params: &ReportParams) -> Result<Option<Asked>, Option<&'static str>> {
    let day = |text: &str| text.parse::<Date>().map_err(|_| Some("reports-bad-day"));
    let period =
        || Period::new(day(&params.de)?, day(&params.ate)?).ok_or(Some("reports-bad-period"));
    Ok(Some(match params.relatorio.as_str() {
        "" => return Ok(None),
        "circulacao" => Asked::Fixed(Fixed::Circulation(period()?)),
        "recebido" => Asked::Fixed(Fixed::Payments(period()?)),
        "caixas" => Asked::CashUses(period()?),
        "entradas" => Asked::Fixed(Fixed::Gifts(period()?)),
        "acervo" => Asked::Fixed(Fixed::Collection),
        "leitores" => Asked::Fixed(Fixed::Patrons(day(&params.desde)?)),
        _ => return Err(Some("reports-unknown")),
    }))
}

/// The lines of one report.
enum Lines {
    Circulation(Vec<CirculationLine>),
    Collection(Vec<CollectionLine>),
    Patrons(Vec<PatronsLine>),
    Payments(Vec<PaymentsLine>),
    Gifts(Vec<GiftLine>),
}

async fn read(reader: Arc<dyn ReportReader>, asked: Fixed) -> Result<Lines, ReportError> {
    tokio::task::spawn_blocking(move || match asked {
        Fixed::Circulation(period) => reader.circulation(period).map(Lines::Circulation),
        Fixed::Collection => reader.collection().map(Lines::Collection),
        Fixed::Patrons(since) => reader.patrons(since).map(Lines::Patrons),
        Fixed::Payments(period) => reader.payments(period).map(Lines::Payments),
        Fixed::Gifts(period) => reader.gifts(period).map(Lines::Gifts),
    })
    .await
    .map_err(|error| ReportError(error.to_string()))?
}

/// Rank the full set of grouped counts. The synthetic total is added later and cannot
/// become a category, even when a real branch happens to share its display name.
fn chart(
    t: &I18n,
    measure: &str,
    rows: &[Vec<String>],
    values: impl Iterator<Item = u64>,
) -> ReportChart {
    let mut points: Vec<_> = rows
        .iter()
        .zip(values)
        .map(|(row, n)| {
            let group = row
                .iter()
                .take(2)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            (group, n)
        })
        .collect();
    points.sort_by(|(an, a), (bn, b)| b.cmp(a).then_with(|| an.cmp(bn)));
    let omitted = points.len().saturating_sub(12);
    points.truncate(12);
    ReportChart {
        measure: t.get(measure),
        maximum: points.first().map_or(1, |(_, n)| (*n).max(1)),
        omitted,
        points,
    }
}

/// Item 12: each report as headers and rows, with a last row of totals.
fn table(t: &I18n, lines: &Lines) -> ReportTable {
    match lines {
        Lines::Circulation(lines) => circulation_table(t, lines),
        Lines::Collection(lines) => collection_table(t, lines),
        Lines::Patrons(lines) => patrons_table(t, lines),
        Lines::Payments(lines) => payments_table(t, lines),
        Lines::Gifts(lines) => gifts_table(t, lines),
    }
}

fn headers(t: &I18n, keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| t.get(key)).collect()
}

fn circulation_table(t: &I18n, lines: &[CirculationLine]) -> ReportTable {
    grouped_counts(
        t,
        lines,
        &BRANCH_CIRCULATION_MEASURES,
        &["reports-branch", "reports-category"],
        |line| {
            vec![
                line.branch.clone(),
                line.category
                    .clone()
                    .unwrap_or_else(|| t.get("reports-no-category")),
            ]
        },
        None,
    )
}

fn collection_table(t: &I18n, lines: &[CollectionLine]) -> ReportTable {
    let mut rows: Vec<Vec<String>> = lines
        .iter()
        .map(|line| {
            vec![
                line.class.map_or_else(
                    || t.get("reports-no-class"),
                    |class| format!("{class:03}–{:03}", class + 99),
                ),
                line.content.map_or_else(
                    || t.get("reports-no-content"),
                    |kind| t.get(content_badge(kind).label_key),
                ),
                line.items.to_string(),
            ]
        })
        .collect();
    let charts = vec![chart(
        t,
        "reports-items",
        &rows,
        lines.iter().map(|l| l.items),
    )];
    rows.push(vec![
        t.get("reports-total"),
        String::new(),
        lines.iter().map(|line| line.items).sum::<u64>().to_string(),
    ]);
    ReportTable {
        charts,
        headers: headers(t, &["reports-class", "reports-content", "reports-items"]),
        rows,
    }
}

/// Item 9b: what was received and what was handed back stand in columns of their own, so
/// that neither is written with a sign a spreadsheet would misread.
fn payments_table(t: &I18n, lines: &[PaymentsLine]) -> ReportTable {
    let total = |handed: bool| {
        lines
            .iter()
            .filter(|line| (line.what == MoneyLine::HandedBack) == handed)
            .map(|line| line.amount.0)
            .sum()
    };
    let mut rows: Vec<Vec<String>> = lines
        .iter()
        .map(|line| {
            let amount = money(t, line.amount);
            let (method, received, handed) = match &line.what {
                MoneyLine::Received(method) => (method.clone(), amount, String::new()),
                MoneyLine::NotStated => (t.get("reports-method-none"), amount, String::new()),
                MoneyLine::HandedBack => (t.get("reports-refunds"), String::new(), amount),
            };
            let branch = line.branch.clone();
            let branch = branch.unwrap_or_else(|| t.get("reports-no-branch"));
            vec![branch, method, line.entries.to_string(), received, handed]
        })
        .collect();
    let entries: u64 = lines.iter().map(|line| line.entries).sum();
    rows.push(vec![
        t.get("reports-total"),
        String::new(),
        entries.to_string(),
        money(t, Money(total(false))),
        money(t, Money(total(true))),
    ]);
    ReportTable {
        charts: Vec::new(),
        headers: headers(
            t,
            &[
                "reports-branch",
                "reports-method",
                "reports-entries",
                "reports-received",
                "reports-handed-back",
            ],
        ),
        rows,
    }
}

pub(super) fn patrons_table(t: &I18n, lines: &[PatronsLine]) -> ReportTable {
    let dimensions = if lines
        .first()
        .is_some_and(|line| matches!(line.group, PatronGroup::Home(_)))
    {
        &["reports-branch"][..]
    } else {
        &["reports-branch", "reports-category"][..]
    };
    grouped_counts(
        t,
        lines,
        &PATRON_MEASURES,
        dimensions,
        |line| match &line.group {
            PatronGroup::Category(category) => vec![line.branch.clone(), category.clone()],
            PatronGroup::Home(_) => vec![line.branch.clone()],
        },
        None,
    )
}

/// Items 9e to 9g: an entry a line, called as on its own page, and never its donor.
fn gifts_table(t: &I18n, lines: &[GiftLine]) -> ReportTable {
    grouped_counts(
        t,
        lines,
        &GIFT_MEASURES,
        &["gift-entry", "gift-received-on", "reports-branch"],
        |line| {
            vec![
                crate::gifts::entry_name(t, line.entry, line.kind),
                shown(t, line.received_on),
                line.branch.clone(),
            ]
        },
        None,
    )
}

/// Render the same measures in the table, charts, totals and CSV.
pub(super) fn grouped_counts<Row>(
    t: &I18n,
    groups: &[Row],
    measures: &[CountMeasure<Row>],
    dimensions: &[&str],
    labels: impl Fn(&Row) -> Vec<String>,
    total_detail: Option<String>,
) -> ReportTable {
    let rows: Vec<_> = groups.iter().map(labels).collect();
    // Rank before appending measures so a count can never become part of a label.
    let charts = measures
        .iter()
        .map(|measure| chart(t, measure.label, &rows, groups.iter().map(measure.value)))
        .collect();
    let mut table = ReportTable {
        headers: headers(t, dimensions),
        rows,
        charts,
    };
    let mut total = vec![t.get("reports-total")];
    if dimensions.len() > 1 {
        total.push(total_detail.unwrap_or_default());
        total.resize(dimensions.len(), String::new());
    }
    for measure in measures {
        table.headers.push(t.get(measure.label));
        let counts = groups.iter().map(measure.value);
        total.push(counts.clone().sum::<u64>().to_string());
        for (row, count) in table.rows.iter_mut().zip(counts) {
            row.push(count.to_string());
        }
    }
    table.rows.push(total);
    table
}

/// The link to the same report as CSV.
fn csv_url(params: &ReportParams) -> String {
    let encode = |value: &str| {
        if value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            value.to_owned()
        } else {
            String::new()
        }
    };
    format!(
        "/equipe/relatorios?relatorio={}&de={}&ate={}&desde={}&formato=csv",
        encode(&params.relatorio),
        encode(&params.de),
        encode(&params.ate),
        encode(&params.desde),
    )
}

/// Item 13: the table as CSV, as the inventory writes it.
pub(super) fn csv(report: &str, table: &ReportTable) -> Response {
    let line = |values: &[String]| {
        values
            .iter()
            .map(|value| cell(value))
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut body = format!("{}\r\n", line(&table.headers));
    for row in &table.rows {
        body.push_str(&line(row));
        body.push_str("\r\n");
    }
    let name = match report {
        "circulacao" => "circulacao",
        "circulacao-diaria" => "circulacao-diaria",
        "circulacao-unidades" => "circulacao-unidades",
        "circulacao-categorias" => "circulacao-categorias",
        "acervo" => "acervo",
        "recebido" => "recebido",
        "caixas" => "caixas",
        "entradas" => "entradas",
        "pedidos-por-fundo" => "pedidos-por-fundo",
        "leitores-unidades" => "leitores-unidades",
        _ => "leitores",
    };
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"relatorio-{name}.csv\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_ranks_all_real_groups_before_adding_the_total() {
        let i18n = I18n::english().unwrap();
        let groups = (1..=15)
            .map(|count| PatronsLine {
                branch: if count == 15 {
                    "Total".into()
                } else {
                    format!("Branch {count}")
                },
                group: PatronGroup::Category("Adults".into()),
                patrons: count,
                active: 1,
            })
            .collect();
        let table = table(&i18n, &Lines::Patrons(groups));
        let chart = table.charts.first().unwrap();
        assert_eq!(chart.points.first(), Some(&("Total · Adults".into(), 15)));
        assert_eq!(
            (chart.points.len(), chart.maximum, chart.omitted),
            (12, 15, 3)
        );
        assert_eq!(table.rows.last().unwrap().get(2).unwrap(), "120");
    }
}
