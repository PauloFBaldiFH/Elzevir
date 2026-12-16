// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered amounts at the direct fund grain. No line details enter Report Studio.

use std::sync::Arc;

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::catalog::{FundOrder, FundOrders};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_web_templates::{I18n, ReportTable, StudioFundOrders};
use serde::Deserialize;

use super::Format;
use crate::budgets::balance_text;
use crate::security::tokens_match;
use crate::{AppState, render};

#[derive(Deserialize)]
struct Filters {
    csrf: String,
    budget: i64,
    #[serde(default)]
    prefix: String,
    format: Format,
}

pub(super) fn allowed(account: &StaffAccount) -> bool {
    account.active
        && [Permission::Budgets, Permission::Funds, Permission::AllFunds]
            .into_iter()
            .any(|grant| account.permissions.contains(&grant))
}

fn budget_choice(line: elzevir_app::budgets::BudgetLine) -> (i64, String, String) {
    (
        line.id.0,
        line.budget.description,
        line.budget.first_day.to_string(),
    )
}

fn valid_prefix(prefix: &str) -> bool {
    prefix.chars().count() <= 30 && !prefix.chars().any(char::is_control)
}

pub(super) async fn parameters<'a>(
    state: &AppState,
    account: &StaffAccount,
    input: &'a super::Input,
) -> Result<elzevir_web_templates::FundParameters<'a>, StatusCode> {
    if !allowed(account) {
        return Err(StatusCode::FORBIDDEN);
    }
    if !valid_prefix(&input.prefix) || input.amount.len() > 48 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let budgets = state.budgets.clone().ok_or(StatusCode::NOT_FOUND)?;
    let budgets = tokio::task::spawn_blocking(move || budgets.budgets())
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(elzevir_web_templates::FundParameters {
        budgets: budgets.into_iter().map(budget_choice).collect(),
        selected: input.budget,
        prefix: &input.prefix,
        amount: &input.amount,
    })
}

fn table(t: &I18n, funds: Vec<FundOrder>) -> ReportTable {
    let mut total = Balance::ZERO;
    let mut rows = Vec::with_capacity(funds.len() + 1);
    for fund in funds {
        total = total + fund.totals.ordered;
        rows.push(vec![
            fund.code,
            fund.name,
            balance_text(t, fund.totals.ordered),
        ]);
    }
    rows.push(vec![
        t.get("reports-total"),
        String::new(),
        balance_text(t, total),
    ]);
    ReportTable {
        charts: Vec::new(),
        headers: vec![
            t.get("funds-code"),
            t.get("funds-name"),
            t.get("funds-ordered"),
        ],
        rows,
    }
}

pub(super) fn route() -> axum::routing::MethodRouter<AppState> {
    axum::routing::get(|State(state), headers| page(state, headers, None))
        .post(|State(state), headers, Form(input)| page(state, headers, Some(input)))
        .layer(axum::extract::DefaultBodyLimit::max(2048))
}

async fn page(state: AppState, headers: HeaderMap, input: Option<Filters>) -> Response {
    let (session, account) = match super::access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let export = input
        .as_ref()
        .is_some_and(|f| matches!(f.format, Format::Csv));
    let permitted = |staff: &StaffAccount| {
        allowed(staff) && (!export || staff.permissions.contains(&Permission::ReportExport))
    };
    if !permitted(&account)
        || input
            .as_ref()
            .is_some_and(|f| !tokens_match(&session.csrf, &f.csrf))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (Some(budgets), Some(reader)) = (state.budgets.clone(), state.reports.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let selected = input.as_ref().map(|f| f.budget);
    let prefix = input.map(|f| f.prefix).unwrap_or_default();
    if !valid_prefix(&prefix) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let operator = account.id;
    let values = state.inner.config.fund_values;
    let filter = prefix.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let budgets = budgets
            .budgets()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let result = if let Some(id) = selected {
            if !budgets.iter().any(|line| line.id == BudgetId(id)) {
                return Err(StatusCode::NOT_FOUND);
            }
            Some(
                reader
                    .fund_orders(operator, BudgetId(id), &filter, values)
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                    .ok_or(StatusCode::FORBIDDEN)?,
            )
        } else {
            None
        };
        Ok((budgets, result))
    })
    .await;
    let (budgets, result) = match loaded {
        Ok(Ok(data)) => data,
        Ok(Err(status)) => return status.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok((_, current)) = super::access(&state, &headers).await else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if current.id != operator || !permitted(&current) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let mut page = StudioFundOrders {
        t,
        csrf: &session.csrf,
        selected,
        prefix: &prefix,
        budgets: budgets.into_iter().map(budget_choice).collect(),
        can_export: current.permissions.contains(&Permission::ReportExport),
        table: None,
        too_many: false,
    };
    match result {
        Some(FundOrders::Complete(funds)) => {
            let table = table(t, funds);
            if export {
                return crate::reports::csv("pedidos-por-fundo", &table);
            }
            page.table = Some(table);
        }
        Some(FundOrders::TooMany) => page.too_many = true,
        None => {}
    }
    let status = if page.too_many {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}
