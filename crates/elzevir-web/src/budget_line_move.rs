// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page that moves a budget's awaited order lines to the funds with the same
//! codes in another budget at the year close (docs/specs/acquisitions/budgets.md, items
//! 25 and 26; orders.md, item 22).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetLine, BudgetOutput, Budgets, BudgetsError, FundMoved,
    LineMove,
};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_web_templates::{I18n, MoveTarget, MovedFundRow, Notice, StaffBudgetMove};
use serde::Deserialize;

use crate::budgets::{amount_text, open};
use crate::circulation::{ok, refused};
use crate::patrons::shown as day_shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The form's fields as posted.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct MoveFields {
    csrf: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    move_unspent: Option<String>,
}

/// Every budget, read off the writer's thread.
async fn every_budget(budgets: &Arc<dyn Budgets>) -> Result<Vec<BudgetLine>, Response> {
    let reader = Arc::clone(budgets);
    match tokio::task::spawn_blocking(move || reader.budgets()).await {
        Ok(Ok(lines)) => Ok(lines),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The budgets that may take the lines of budget `from`: the other active, unlocked ones.
fn targets(lines: &[BudgetLine], from: BudgetId, chosen: Option<i64>) -> Vec<MoveTarget> {
    lines
        .iter()
        .filter(|line| line.id != from && line.budget.active && !line.budget.locked)
        .map(|line| MoveTarget {
            id: line.id.0,
            description: line.budget.description.clone(),
            chosen: chosen == Some(line.id.0),
        })
        .collect()
}

/// The report's row for one fund.
fn row(t: &I18n, moved: &FundMoved) -> MovedFundRow {
    MovedFundRow {
        code: moved.code.as_str().to_owned(),
        matched: moved.to.is_some(),
        lines: moved.lines.to_string(),
        added: amount_text(t, moved.unspent_moved),
        carried: moved
            .carried_on
            .map(|day| t.get_with("budget-move-carried", "date", &day_shown(t, day))),
    }
}

/// The Fluent key of a writer's refusal.
const fn refusal_key(refusal: &BudgetChangeRefusal) -> &'static str {
    match refusal {
        BudgetChangeRefusal::SameBudget => "budget-move-error-same",
        BudgetChangeRefusal::Inactive => "budget-move-error-inactive",
        BudgetChangeRefusal::Locked => "budget-move-error-locked",
        _ => "budgets-error-unknown",
    }
}

/// What the page shows besides the budgets.
struct Shown {
    chosen: Option<i64>,
    move_unspent: bool,
    notices: Vec<Notice>,
    report: Option<Vec<MovedFundRow>>,
}

/// The page for budget `line`, among `lines`.
fn page(
    state: &AppState,
    session: &ActiveSession,
    line: &BudgetLine,
    lines: &[BudgetLine],
    shown: Shown,
) -> Response {
    let refusal = shown.notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffBudgetMove {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notices: shown.notices,
        id: line.id.0,
        original: line.budget.description.clone(),
        targets: targets(lines, line.id, shown.chosen),
        move_unspent: shown.move_unspent,
        report: shown.report,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/orcamentos/{id}/mover-linhas`: the move form, with the budgets
/// permission (item 15; Koha's close needs `period_manage`).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let lines = match every_budget(&budgets).await {
        Ok(lines) => lines,
        Err(response) => return response,
    };
    let Some(line) = lines.iter().find(|line| line.id.0 == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let shown = Shown {
        chosen: None,
        move_unspent: false,
        notices: Vec::new(),
        report: None,
    };
    page(&state, &session, line, &lines, shown)
}

/// `POST /equipe/aquisicao/orcamentos/{id}/mover-linhas`: moves the lines and shows what
/// moved; a refusal shows the form again with its reason. Sent again, it finds nothing
/// left to move, and carries no money again.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<MoveFields>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let lines = match every_budget(&budgets).await {
        Ok(lines) => lines,
        Err(response) => return response,
    };
    let Some(line) = lines.iter().find(|line| line.id.0 == id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(to) = fields.to.trim().parse::<i64>() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let values = state.technical().fund_values();
    let command = BudgetCommand::MoveLines(LineMove {
        from: line.id,
        to: BudgetId(to),
        move_unspent: fields.move_unspent.is_some(),
        include_tax: values.include_tax,
        rounding: values.rounding,
    });
    let actor = session.identity.id;
    let writer = Arc::clone(&budgets);
    let done = tokio::task::spawn_blocking(move || writer.change_budgets(actor, command)).await;
    let t = &state.inner.i18n;
    let mut shown = Shown {
        chosen: Some(to),
        move_unspent: fields.move_unspent.is_some(),
        notices: Vec::new(),
        report: None,
    };
    match done {
        Ok(Ok(BudgetOutput::LinesMoved(funds))) => {
            shown.notices.push(ok(t.get("budget-move-done")));
            shown.report = Some(funds.iter().map(|moved| row(t, moved)).collect());
        }
        Ok(Err(BudgetsError::Refused(refusal))) => {
            shown.notices.push(refused(t.get(refusal_key(&refusal))));
        }
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
    // The move may have changed the funds' amounts, so the budgets are read again.
    let lines = every_budget(&budgets).await.unwrap_or(lines);
    page(&state, &session, &line, &lines, shown)
}
