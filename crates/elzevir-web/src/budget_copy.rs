// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff page that copies a budget with its funds to close the year
//! (docs/specs/acquisitions/budgets.md, item 24).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetCopy, BudgetLine, BudgetOutput, Budgets, BudgetsError,
};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::budget::{BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::budget_copy::{AmountChange, CopyOptions, CopyRefusal};
use elzevir_web_templates::{BudgetCopyForm, I18n, Notice, StaffBudgetCopy};
use jiff::ToSpan as _;
use jiff::civil::Date;
use serde::Deserialize;

use crate::budgets::{amount_field, decimal_mark, open};
use crate::circulation::refused;
use crate::security::{sending, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The step the hint writes in the page's language: 50.00.
const STEP_EXAMPLE: Amount = match Amount::from_millionths(50_000_000) {
    Ok(amount) => amount,
    Err(_) => Amount::ZERO,
};

/// The form's fields as posted.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct CopyFields {
    csrf: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    first_day: String,
    #[serde(default)]
    last_day: String,
    #[serde(default)]
    percent: String,
    #[serde(default)]
    step: String,
    #[serde(default)]
    zero_funds: Option<String>,
    #[serde(default)]
    retire_original: Option<String>,
    #[serde(default)]
    send: String,
}

/// Why the form could not become a copy, before the writer saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FieldProblem {
    Day,
    Change(CopyRefusal),
}

impl CopyFields {
    /// The fields first offered: the original's description and its days a year later.
    fn offered(line: &BudgetLine) -> Self {
        let later = |day: Date| day.checked_add(1.year()).unwrap_or(day).to_string();
        Self {
            description: line.budget.description.clone(),
            first_day: later(line.budget.first_day),
            last_day: later(line.budget.last_day),
            ..Self::default()
        }
    }

    /// The copy the form asks for, or the field that is wrong.
    fn copy(&self, from: BudgetId, mark: DecimalMark) -> Result<BudgetCopy, FieldProblem> {
        let day = |text: &str| text.trim().parse::<Date>().map_err(|_| FieldProblem::Day);
        let change =
            AmountChange::parse(&self.percent, &self.step, mark).map_err(FieldProblem::Change)?;
        Ok(BudgetCopy {
            from,
            description: self.description.clone(),
            first_day: day(&self.first_day)?,
            last_day: day(&self.last_day)?,
            options: CopyOptions {
                change,
                zero_funds: self.zero_funds.is_some(),
                retire_original: self.retire_original.is_some(),
            },
            send: SendId::parse(&self.send),
        })
    }

    fn form(&self) -> BudgetCopyForm {
        BudgetCopyForm {
            description: self.description.clone(),
            first_day: self.first_day.clone(),
            last_day: self.last_day.clone(),
            percent: self.percent.clone(),
            step: self.step.clone(),
            zero_funds: self.zero_funds.is_some(),
            retire_original: self.retire_original.is_some(),
            send: sending(&self.send),
        }
    }
}

/// The Fluent key of a copy refusal.
const fn copy_key(refusal: &CopyRefusal) -> &'static str {
    match refusal {
        CopyRefusal::Percent => "budget-copy-error-percent",
        CopyRefusal::Step => "budget-copy-error-step",
        CopyRefusal::StepWithoutChange => "budget-copy-error-step-alone",
        CopyRefusal::TooLarge => "budget-copy-error-too-large",
        CopyRefusal::Budget(BudgetRefusal::DescriptionLength { .. }) => "budgets-error-description",
        CopyRefusal::Budget(BudgetRefusal::LastBeforeFirst) => "budgets-error-days",
        // A copy is checked as a new budget, which has no funds yet.
        CopyRefusal::Budget(BudgetRefusal::BelowFunds { .. } | BudgetRefusal::HasFunds) => {
            "budgets-error-unknown"
        }
    }
}

/// The text of a field problem or a writer's refusal.
fn problem_text(t: &I18n, problem: &FieldProblem) -> String {
    match problem {
        FieldProblem::Day => t.get("budgets-error-day"),
        FieldProblem::Change(refusal) => t.get(copy_key(refusal)),
    }
}

/// The budget `id` as listed, read off the writer's thread.
async fn listed(budgets: &Arc<dyn Budgets>, id: i64) -> Result<Option<BudgetLine>, Response> {
    let reader = Arc::clone(budgets);
    match tokio::task::spawn_blocking(move || reader.budgets()).await {
        Ok(Ok(lines)) => Ok(lines.into_iter().find(|line| line.id.0 == id)),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The page for `line`, with `fields` and the notices of a refused attempt.
fn page(
    state: &AppState,
    session: &ActiveSession,
    line: &BudgetLine,
    fields: &CopyFields,
    notices: Vec<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let refusal = !notices.is_empty();
    let mut response = render(&StaffBudgetCopy {
        t,
        csrf: &session.csrf,
        notices,
        id: line.id.0,
        original: line.budget.description.clone(),
        funds_label: t.get_numbers(
            "budgets-funds-count",
            &[("count", u64::try_from(line.funds).unwrap_or(u64::MAX))],
        ),
        form: fields.form(),
        step_hint: t.get_with(
            "budget-copy-step-hint",
            "example",
            &amount_field(t, STEP_EXAMPLE),
        ),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/orcamentos/{id}/copiar`: the copy form, with the budgets
/// permission (item 15).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match listed(&budgets, id).await {
        Ok(Some(line)) => page(
            &state,
            &session,
            &line,
            &CopyFields::offered(&line),
            Vec::new(),
        ),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => response,
    }
}

/// `POST /equipe/aquisicao/orcamentos/{id}/copiar`: copies the budget and opens the
/// copy's funds; a refusal shows the form again with what was typed.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<CopyFields>,
) -> Response {
    let (session, budgets) = match open(&state, &headers, true) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let line = match listed(&budgets, id).await {
        Ok(Some(line)) => line,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let copy = match fields.copy(line.id, decimal_mark(t)) {
        Ok(copy) => copy,
        Err(problem) => {
            let notice = refused(problem_text(t, &problem));
            return page(&state, &session, &line, &fields, vec![notice]);
        }
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&budgets);
    let command = BudgetCommand::CopyBudget(copy);
    let done = tokio::task::spawn_blocking(move || writer.change_budgets(actor, command)).await;
    match done {
        // The same form sent twice opens the copy the first one made.
        Ok(
            Ok(BudgetOutput::Copied { id, .. })
            | Err(BudgetsError::Refused(BudgetChangeRefusal::AlreadySent(id))),
        ) => Redirect::to(&format!("/equipe/aquisicao/orcamentos/{}", id.0)).into_response(),
        Ok(Err(BudgetsError::Refused(refusal))) => {
            let text = match refusal {
                BudgetChangeRefusal::Copy(refusal) => t.get(copy_key(&refusal)),
                _ => t.get("budgets-error-unknown"),
            };
            page(&state, &session, &line, &fields, vec![refused(text)])
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use elzevir_domain::acquisitions::budget::Budget;
    use jiff::civil::date;

    use super::*;

    fn line() -> BudgetLine {
        BudgetLine {
            id: BudgetId(7),
            budget: Budget {
                description: "Livros 2028".to_owned(),
                first_day: date(2028, 1, 1),
                last_day: date(2028, 2, 29),
                total: None,
                active: true,
                locked: false,
            },
            funds: 2,
        }
    }

    #[test]
    fn the_form_offers_the_original_a_year_later() {
        let offered = CopyFields::offered(&line());
        assert_eq!(offered.description, "Livros 2028");
        assert_eq!(
            (offered.first_day.as_str(), offered.last_day.as_str()),
            ("2029-01-01", "2029-02-28")
        );
    }

    #[test]
    fn the_form_becomes_a_copy_or_names_the_field() {
        let fields = |percent: &str, step: &str, first: &str| CopyFields {
            description: "Livros 2029".to_owned(),
            first_day: first.to_owned(),
            last_day: "2029-12-31".to_owned(),
            percent: percent.to_owned(),
            step: step.to_owned(),
            zero_funds: Some("1".to_owned()),
            ..CopyFields::default()
        };
        let copy = fields("-12,5", "0,01", "2029-01-01")
            .copy(BudgetId(7), DecimalMark::Comma)
            .unwrap();
        assert_eq!(copy.from, BudgetId(7));
        assert_eq!(copy.options.change.map(AmountChange::percent), Some(-1_250));
        assert!(copy.options.zero_funds && !copy.options.retire_original);
        assert_eq!(
            fields("", "5", "2029-01-01").copy(BudgetId(7), DecimalMark::Comma),
            Err(FieldProblem::Change(CopyRefusal::StepWithoutChange))
        );
        assert_eq!(
            fields("10", "", "31/12/2029").copy(BudgetId(7), DecimalMark::Comma),
            Err(FieldProblem::Day)
        );
    }
}
