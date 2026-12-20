// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page of budgets (docs/specs/acquisitions/budgets.md, items 8, 13 and 14).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetLine, BudgetOutput, Budgets, BudgetsError,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, NumberRefusal};
use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_web_templates::{BudgetForm, BudgetRow, I18n, Notice, StaffBudgets};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The signed-in operator who may see budgets (any of `budgets`, `funds` and
/// `all_funds`) and the store, or the answer that ends the request (item 15). `changes`
/// asks for the budgets permission, which adds, edits, locks and deletes budgets.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
    changes: bool,
) -> Result<(ActiveSession, Arc<dyn Budgets>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(budgets) = state.budgets.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let allowed = if changes {
        session.identity.can(Permission::Budgets)
    } else {
        crate::funds::sees_budgets(&session)
    };
    if !allowed {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, budgets))
}

/// Whether the operator may see the budgets, for the drawer.
pub(crate) fn keeps_budgets(state: &AppState, session: &ActiveSession) -> bool {
    state.budgets.is_some() && crate::funds::sees_budgets(session)
}

/// Whether the operator may change the budgets, as `open` checks it with `changes`.
pub(crate) fn changes_budgets(state: &AppState, session: &ActiveSession) -> bool {
    state.budgets.is_some() && session.identity.can(Permission::Budgets)
}

/// The decimal mark of the page's language (spec item 10).
pub(crate) fn decimal_mark(t: &I18n) -> DecimalMark {
    if t.get("money-decimal-separator") == "," {
        DecimalMark::Comma
    } else {
        DecimalMark::Point
    }
}

/// An amount to the cent with the language's marks, thousands grouped: `1.234,56`.
pub(crate) fn amount_text(t: &I18n, amount: Amount) -> String {
    cents_text(t, i128::from(amount.cents()))
}

/// A balance to the cent, rounded half away from zero, as [`amount_text`] writes an
/// amount, with a minus sign when negative.
pub(crate) fn balance_text(t: &I18n, balance: Balance) -> String {
    cents_text(t, balance.cents())
}

/// `cents` with the language's marks, thousands grouped.
fn cents_text(t: &I18n, cents: i128) -> String {
    let (decimal, grouping) = match decimal_mark(t) {
        DecimalMark::Comma => (',', '.'),
        DecimalMark::Point => ('.', ','),
    };
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let whole = (cents / 100).to_string();
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(grouping);
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}{decimal}{:02}", cents % 100)
}

/// An amount as a form field shows it: every decimal place kept, at least two, no
/// grouping, so saving it again changes nothing.
pub(crate) fn amount_field(t: &I18n, amount: Amount) -> String {
    let mark = match decimal_mark(t) {
        DecimalMark::Comma => ',',
        DecimalMark::Point => '.',
    };
    let millionths = amount.millionths();
    let fraction = format!("{:06}", millionths % 1_000_000);
    let trimmed = fraction.trim_end_matches('0');
    let shown = if trimmed.len() < 2 {
        fraction.get(..2).unwrap_or("00")
    } else {
        trimmed
    };
    format!("{}{mark}{shown}", millionths / 1_000_000)
}

/// The amount the total's hint writes in the page's language: 1234.50.
pub(crate) const EXAMPLE: Amount = match Amount::from_millionths(1_234_500_000) {
    Ok(amount) => amount,
    Err(_) => Amount::ZERO,
};

/// The form's fields as posted, also used to fill the form again after a refusal.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct BudgetFields {
    csrf: String,
    #[serde(default)]
    editing: Option<i64>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    first_day: String,
    #[serde(default)]
    last_day: String,
    #[serde(default)]
    total: String,
    #[serde(default)]
    active: Option<String>,
    #[serde(default)]
    locked: Option<String>,
}

/// Why the form could not become a budget, before the writer saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldProblem {
    Day,
    Total(NumberRefusal),
}

impl BudgetFields {
    /// The fields of a stored budget, for its edit form.
    fn of(t: &I18n, line: &BudgetLine) -> Self {
        let budget = &line.budget;
        Self {
            csrf: String::new(),
            editing: Some(line.id.0),
            description: budget.description.clone(),
            first_day: budget.first_day.to_string(),
            last_day: budget.last_day.to_string(),
            total: budget
                .total
                .map(|total| amount_field(t, total))
                .unwrap_or_default(),
            active: budget.active.then(|| "1".to_owned()),
            locked: budget.locked.then(|| "1".to_owned()),
        }
    }

    /// The command the form asks for, or the field that is wrong.
    fn command(&self, mark: DecimalMark) -> Result<BudgetCommand, FieldProblem> {
        let day = |text: &str| text.trim().parse::<Date>().map_err(|_| FieldProblem::Day);
        let total = if self.total.trim().is_empty() {
            None
        } else {
            Some(Amount::parse(&self.total, mark).map_err(FieldProblem::Total)?)
        };
        let budget = Budget {
            description: self.description.clone(),
            first_day: day(&self.first_day)?,
            last_day: day(&self.last_day)?,
            total,
            active: self.active.is_some(),
            locked: self.locked.is_some(),
        };
        Ok(match self.editing {
            Some(id) => BudgetCommand::EditBudget {
                id: BudgetId(id),
                budget,
            },
            None => BudgetCommand::AddBudget(budget),
        })
    }
}

/// The Fluent key of a field problem.
const fn problem_key(problem: FieldProblem) -> &'static str {
    match problem {
        FieldProblem::Day => "budgets-error-day",
        FieldProblem::Total(NumberRefusal::Malformed { .. }) => "budgets-error-total",
        FieldProblem::Total(NumberRefusal::TooLarge) => "budgets-error-total-large",
    }
}

/// The text of a writer's refusal.
fn refusal_text(t: &I18n, refusal: &BudgetChangeRefusal) -> String {
    match refusal {
        BudgetChangeRefusal::Budget(BudgetRefusal::DescriptionLength { .. }) => {
            t.get("budgets-error-description")
        }
        BudgetChangeRefusal::Budget(BudgetRefusal::LastBeforeFirst) => t.get("budgets-error-days"),
        BudgetChangeRefusal::Budget(BudgetRefusal::BelowFunds { given }) => t.get_with(
            "budgets-error-below-funds",
            "given",
            &amount_text(t, *given),
        ),
        BudgetChangeRefusal::Budget(BudgetRefusal::HasFunds) => t.get("budgets-error-has-funds"),
        // The fund page names the fund refusals; this page sends no fund command.
        BudgetChangeRefusal::UnknownBudget(_)
        | BudgetChangeRefusal::Fund(_)
        | BudgetChangeRefusal::UnknownFund(_)
        | BudgetChangeRefusal::Locked
        | BudgetChangeRefusal::SameBudget
        | BudgetChangeRefusal::Inactive
        | BudgetChangeRefusal::CodeTaken(_)
        | BudgetChangeRefusal::NotYours
        | BudgetChangeRefusal::UnknownBranch(_)
        | BudgetChangeRefusal::UnknownStaff(_)
        | BudgetChangeRefusal::FundHasLines { .. }
        | BudgetChangeRefusal::FundHasInvoices { .. }
        | BudgetChangeRefusal::Copy(_) => t.get("budgets-error-unknown"),
    }
}

fn rows(t: &I18n, lines: &[BudgetLine]) -> Vec<BudgetRow> {
    lines
        .iter()
        .map(|line| {
            let budget = &line.budget;
            BudgetRow {
                id: line.id.0,
                description: budget.description.clone(),
                days: t.get_texts(
                    "budgets-days",
                    &[
                        ("first", &shown(t, budget.first_day)),
                        ("last", &shown(t, budget.last_day)),
                    ],
                ),
                total: budget.total.map(|total| amount_text(t, total)),
                funds: line.funds,
                funds_label: t.get_numbers(
                    "budgets-funds-count",
                    &[("count", u64::try_from(line.funds).unwrap_or(u64::MAX))],
                ),
                active: budget.active,
                locked: budget.locked,
            }
        })
        .collect()
}

fn form(fields: &BudgetFields) -> BudgetForm {
    BudgetForm {
        editing: fields.editing,
        description: fields.description.clone(),
        first_day: fields.first_day.clone(),
        last_day: fields.last_day.clone(),
        total: fields.total.clone(),
        // A new budget is active unless the form came back unticked.
        active: fields.active.is_some() || (fields.editing.is_none() && fields.csrf.is_empty()),
        locked: fields.locked.is_some(),
    }
}

/// The page, with the notices of the last change and the form's fields.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    budgets: Arc<dyn Budgets>,
    notices: Vec<Notice>,
    fields: Option<BudgetFields>,
    editing: Option<i64>,
) -> Response {
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || budgets.budgets()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let fields = fields
        .or_else(|| {
            let editing = editing?;
            stored
                .iter()
                .find(|line| line.id.0 == editing)
                .map(|line| BudgetFields::of(t, line))
        })
        .unwrap_or_default();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffBudgets {
        t,
        csrf: &session.csrf,
        notices,
        rows: rows(t, &stored),
        form: session
            .identity
            .can(Permission::Budgets)
            .then(|| form(&fields)),
        total_hint: t.get_with("budgets-total-hint", "example", &amount_field(t, EXAMPLE)),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the page: the budget whose form opens.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    editar: Option<i64>,
}

/// `GET /equipe/aquisicao/orcamentos`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    match open(&state, &headers, false) {
        Ok((session, budgets)) => {
            page(&state, &session, budgets, Vec::new(), None, params.editar).await
        }
        Err(response) => *response,
    }
}

/// Sends `command` to the writer and turns the answer into a notice; `None` when storage
/// failed.
async fn submit(
    state: &AppState,
    session: &ActiveSession,
    budgets: &Arc<dyn Budgets>,
    command: BudgetCommand,
) -> Option<Result<Notice, Notice>> {
    let actor = session.identity.id;
    let writer = Arc::clone(budgets);
    let done = tokio::task::spawn_blocking(move || writer.change_budgets(actor, command)).await;
    let t = &state.inner.i18n;
    match done {
        Ok(Ok(BudgetOutput::BudgetSaved(_))) => Some(Ok(ok(t.get("budgets-saved")))),
        Ok(Ok(BudgetOutput::BudgetDeleted(_))) => Some(Ok(ok(t.get("budgets-deleted")))),
        Ok(Err(BudgetsError::Refused(refusal))) => Some(Err(refused(refusal_text(t, &refusal)))),
        // This page sends no fund command, so a fund answer means a mix-up.
        Ok(
            Ok(
                BudgetOutput::FundSaved(_)
                | BudgetOutput::FundDeleted(_)
                | BudgetOutput::Switched { .. }
                | BudgetOutput::Copied { .. }
                | BudgetOutput::LinesMoved(_),
            )
            | Err(_),
        )
        | Err(_) => None,
    }
}

/// `POST /equipe/aquisicao/orcamentos`: adds or edits a budget.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<BudgetFields>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let command = match fields.command(decimal_mark(t)) {
        Ok(command) => command,
        Err(problem) => {
            let notice = refused(t.get(problem_key(problem)));
            return page(&state, &session, budgets, vec![notice], Some(fields), None).await;
        }
    };
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice)) => page(&state, &session, budgets, vec![notice], None, None).await,
        Some(Err(notice)) => {
            page(&state, &session, budgets, vec![notice], Some(fields), None).await
        }
    }
}

/// The lock and delete buttons' form.
#[derive(Deserialize)]
pub(crate) struct RowForm {
    csrf: String,
    id: i64,
    #[serde(default)]
    lock: Option<String>,
}

/// `POST /equipe/aquisicao/orcamentos/travar`: locks or unlocks a budget (item 8).
pub(crate) async fn lock(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RowForm>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let reader = Arc::clone(&budgets);
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || reader.budgets()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(line) = stored.into_iter().find(|line| line.id.0 == form.id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut budget = line.budget;
    budget.locked = form.lock.as_deref() == Some("1");
    let command = BudgetCommand::EditBudget {
        id: line.id,
        budget,
    };
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice) | Err(notice)) => {
            page(&state, &session, budgets, vec![notice], None, None).await
        }
    }
}

/// `POST /equipe/aquisicao/orcamentos/apagar` (item 13).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RowForm>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = BudgetCommand::DeleteBudget(BudgetId(form.id));
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice) | Err(notice)) => {
            page(&state, &session, budgets, vec![notice], None, None).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(total: &str, first: &str) -> BudgetFields {
        BudgetFields {
            description: "Livros 2027".to_owned(),
            first_day: first.to_owned(),
            last_day: "2027-12-31".to_owned(),
            total: total.to_owned(),
            active: Some("1".to_owned()),
            ..BudgetFields::default()
        }
    }

    #[test]
    fn the_form_becomes_a_command_or_a_field_problem() {
        let Ok(BudgetCommand::AddBudget(budget)) =
            fields("1.234,56", "2027-01-01").command(DecimalMark::Comma)
        else {
            panic!("expected an add")
        };
        assert_eq!(budget.total.map(Amount::millionths), Some(1_234_560_000));
        assert!(budget.active && !budget.locked);
        let Ok(BudgetCommand::AddBudget(budget)) =
            fields(" ", "2027-01-01").command(DecimalMark::Comma)
        else {
            panic!("expected an add")
        };
        assert_eq!(budget.total, None);
        assert_eq!(
            fields("12,3,4", "2027-01-01").command(DecimalMark::Comma),
            Err(FieldProblem::Total(NumberRefusal::Malformed { places: 6 }))
        );
        assert_eq!(
            fields("", "01/01/2027").command(DecimalMark::Comma),
            Err(FieldProblem::Day)
        );
        let edit = BudgetFields {
            editing: Some(7),
            ..fields("", "2027-01-01")
        };
        assert!(matches!(
            edit.command(DecimalMark::Comma),
            Ok(BudgetCommand::EditBudget {
                id: BudgetId(7),
                ..
            })
        ));
    }

    #[test]
    fn amounts_follow_the_language_marks() {
        let english = I18n::english().unwrap();
        let portuguese = I18n::portuguese().unwrap();
        let amount = Amount::from_millionths(1_234_567_891_250_000).unwrap();
        assert_eq!(amount_text(&english, amount), "1,234,567,891.25");
        assert_eq!(amount_text(&portuguese, amount), "1.234.567.891,25");
        assert_eq!(amount_text(&portuguese, Amount::ZERO), "0,00");
        assert_eq!(amount_field(&portuguese, amount), "1234567891,25");
        let fine = Amount::from_millionths(10_123_400).unwrap();
        assert_eq!(amount_field(&english, fine), "10.1234");
        assert_eq!(amount_field(&english, EXAMPLE), "1234.50");
        // What the field shows parses back to the same amount.
        assert_eq!(
            Amount::parse(&amount_field(&portuguese, fine), DecimalMark::Comma),
            Ok(fine)
        );
    }
}
