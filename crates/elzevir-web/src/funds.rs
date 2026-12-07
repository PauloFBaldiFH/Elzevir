// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of one budget and its fund tree (docs/specs/acquisitions/budgets.md, items 9
//! to 14).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetLine, BudgetOutput, Budgets, BudgetsError, FundDraft,
    FundLine,
};
use elzevir_app::catalog::Named;
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, NumberRefusal};
use elzevir_domain::acquisitions::budget::{BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::fund::{
    Fund, FundAccess, FundCode, FundId, FundNode, FundRefusal, FundTree, Percent,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BudgetHead, FundChoice, FundForm, FundRow, I18n, Notice, StaffBudgetFunds,
};
use serde::Deserialize;

use crate::budgets::{amount_field, amount_text, decimal_mark};
use crate::circulation::{ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Depth past which the tree is drawn at the same indent.
const MAX_DRAWN_DEPTH: usize = 5;

/// Whether `session` may see budgets and their funds: any of the three permissions
/// (item 15).
pub(crate) fn sees_budgets(session: &ActiveSession) -> bool {
    [Permission::Budgets, Permission::Funds, Permission::AllFunds]
        .into_iter()
        .any(|permission| session.identity.can(permission))
}

/// Whether `session` may change funds (item 15); the writer still checks each fund.
fn changes_funds(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Funds) || session.identity.can(Permission::AllFunds)
}

/// The signed-in operator who may see budgets and the store, or the answer that ends the
/// request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Budgets>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(budgets) = state.budgets.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !sees_budgets(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, budgets))
}

/// A percentage as its field shows it: `90`, `12.5`.
fn percent_field(t: &I18n, percent: Percent) -> String {
    let mark = match decimal_mark(t) {
        DecimalMark::Comma => ',',
        DecimalMark::Point => '.',
    };
    let hundredths = percent.hundredths();
    let fraction = format!("{:02}", hundredths % 100);
    match fraction.trim_end_matches('0') {
        "" => (hundredths / 100).to_string(),
        kept => format!("{}{mark}{kept}", hundredths / 100),
    }
}

/// The form's fields as posted, also used to fill the form again after a refusal.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct FundFields {
    csrf: String,
    #[serde(default)]
    editing: Option<i64>,
    #[serde(default)]
    code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    parent: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    allocated: String,
    #[serde(default)]
    warn_percent: String,
    #[serde(default)]
    warn_amount: String,
    #[serde(default)]
    notes: String,
}

/// Why the form could not become a fund, before the writer saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldProblem {
    /// A select sent a value the page never offers.
    Choice,
    Code,
    Allocated(NumberRefusal),
    WarnPercent(NumberRefusal),
    WarnAmount(NumberRefusal),
}

/// An optional number chosen in a select: empty is none.
fn chosen(text: &str) -> Result<Option<i64>, FieldProblem> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|_| FieldProblem::Choice)
}

impl FundFields {
    /// The fields of a stored fund, for its edit form.
    fn of(t: &I18n, line: &FundLine) -> Self {
        let fund = &line.draft.fund;
        Self {
            csrf: String::new(),
            editing: Some(line.id.0),
            code: fund.code.as_str().to_owned(),
            name: fund.name.clone(),
            parent: fund.parent.map(|id| id.0.to_string()).unwrap_or_default(),
            branch: fund.branch.map(|id| id.0.to_string()).unwrap_or_default(),
            allocated: amount_field(t, fund.allocated),
            warn_percent: fund
                .warn_percent
                .map(|percent| percent_field(t, percent))
                .unwrap_or_default(),
            warn_amount: fund
                .warn_amount
                .map(|amount| amount_field(t, amount))
                .unwrap_or_default(),
            notes: fund.notes.clone(),
        }
    }

    /// An empty form for a fund under `parent`.
    fn under(parent: Option<i64>) -> Self {
        Self {
            parent: parent.map(|id| id.to_string()).unwrap_or_default(),
            ..Self::default()
        }
    }

    /// The command the form asks for, or the field that is wrong. Editing keeps who may
    /// use the fund as stored.
    fn command(
        &self,
        mark: DecimalMark,
        budget: BudgetId,
        stored: &[FundLine],
    ) -> Result<BudgetCommand, FieldProblem> {
        let code = FundCode::parse(&self.code).map_err(|_| FieldProblem::Code)?;
        let warn_amount = if self.warn_amount.trim().is_empty() {
            None
        } else {
            Some(Amount::parse(&self.warn_amount, mark).map_err(FieldProblem::WarnAmount)?)
        };
        let kept = self
            .editing
            .and_then(|id| stored.iter().find(|line| line.id.0 == id));
        let fund = Fund {
            code,
            name: self.name.clone(),
            parent: chosen(&self.parent)?.map(FundId),
            branch: chosen(&self.branch)?.map(BranchId),
            allocated: Amount::parse(&self.allocated, mark).map_err(FieldProblem::Allocated)?,
            warn_percent: Percent::parse(&self.warn_percent, mark)
                .map_err(FieldProblem::WarnPercent)?,
            warn_amount,
            notes: self.notes.clone(),
            access: kept.map_or(FundAccess::Anyone, |line| line.draft.fund.access),
        };
        let draft = FundDraft {
            fund,
            owner: kept.and_then(|line| line.draft.owner),
            users: kept.map_or_else(BTreeSet::new, |line| line.draft.users.clone()),
        };
        Ok(match self.editing {
            Some(id) => BudgetCommand::EditFund {
                id: FundId(id),
                draft,
                desk: None,
            },
            None => BudgetCommand::AddFund {
                budget,
                draft,
                desk: None,
            },
        })
    }
}

/// The text of a field problem.
fn problem_text(t: &I18n, problem: FieldProblem) -> String {
    match problem {
        FieldProblem::Choice => t.get("funds-error-unknown"),
        FieldProblem::Code => t.get("funds-error-code"),
        FieldProblem::Allocated(NumberRefusal::Malformed { .. })
        | FieldProblem::WarnAmount(NumberRefusal::Malformed { .. }) => t.get("funds-error-amount"),
        FieldProblem::Allocated(NumberRefusal::TooLarge)
        | FieldProblem::WarnAmount(NumberRefusal::TooLarge) => t.get("budgets-error-total-large"),
        FieldProblem::WarnPercent(_) => t.get("funds-error-percent"),
    }
}

/// The text of a writer's refusal.
fn refusal_text(t: &I18n, refusal: &BudgetChangeRefusal) -> String {
    match refusal {
        BudgetChangeRefusal::Fund(FundRefusal::CodeLength { .. }) => t.get("funds-error-code"),
        BudgetChangeRefusal::Fund(FundRefusal::NameLength { .. }) => t.get("funds-error-name"),
        BudgetChangeRefusal::Fund(FundRefusal::NotesLength { .. }) => t.get("funds-error-notes"),
        BudgetChangeRefusal::Fund(FundRefusal::ParentElsewhere | FundRefusal::ParentBelow) => {
            t.get("funds-error-parent")
        }
        BudgetChangeRefusal::Fund(FundRefusal::OverFree { free }) => {
            t.get_with("funds-error-over-free", "free", &amount_text(t, *free))
        }
        BudgetChangeRefusal::Fund(FundRefusal::BelowChildren { given }) => t.get_with(
            "funds-error-below-children",
            "given",
            &amount_text(t, *given),
        ),
        BudgetChangeRefusal::Fund(FundRefusal::HasChildren) => t.get("funds-error-has-children"),
        BudgetChangeRefusal::Locked => t.get("funds-locked-hint"),
        BudgetChangeRefusal::CodeTaken(code) => {
            t.get_with("funds-error-code-taken", "code", code.as_str())
        }
        BudgetChangeRefusal::NotYours => t.get("funds-error-not-yours"),
        BudgetChangeRefusal::UnknownBranch(_) => t.get("funds-error-branch"),
        BudgetChangeRefusal::UnknownBudget(_) => t.get("budgets-error-unknown"),
        // This page sends no budget change, and owners and users come from the stored fund.
        BudgetChangeRefusal::UnknownFund(_)
        | BudgetChangeRefusal::UnknownStaff(_)
        | BudgetChangeRefusal::Budget(
            BudgetRefusal::DescriptionLength { .. }
            | BudgetRefusal::LastBeforeFirst
            | BudgetRefusal::BelowFunds { .. }
            | BudgetRefusal::HasFunds,
        ) => t.get("funds-error-unknown"),
    }
}

/// The funds in the order the tree is read: each parent followed by its own funds, by
/// code; with each fund its depth.
fn tree_order(lines: &[FundLine]) -> Vec<(&FundLine, usize)> {
    let known: BTreeSet<FundId> = lines.iter().map(|line| line.id).collect();
    let mut children: BTreeMap<Option<FundId>, Vec<&FundLine>> = BTreeMap::new();
    for line in lines {
        // A parent outside the list cannot happen; drawn as a top fund if it does.
        let parent = line
            .draft
            .fund
            .parent
            .filter(|parent| known.contains(parent));
        children.entry(parent).or_default().push(line);
    }
    let mut ordered = Vec::with_capacity(lines.len());
    let mut stack: Vec<(&FundLine, usize)> = children
        .get(&None)
        .map(|top| top.iter().rev().map(|line| (*line, 0)).collect())
        .unwrap_or_default();
    while let Some((line, depth)) = stack.pop() {
        ordered.push((line, depth));
        if let Some(below) = children.get(&Some(line.id)) {
            stack.extend(below.iter().rev().map(|child| (*child, depth + 1)));
        }
    }
    ordered
}

fn tree_of(lines: &[FundLine]) -> FundTree {
    lines
        .iter()
        .map(|line| FundNode {
            id: line.id,
            parent: line.draft.fund.parent,
            allocated: line.draft.fund.allocated,
        })
        .collect()
}

fn head(t: &I18n, line: &BudgetLine, tree: &FundTree) -> BudgetHead {
    let budget = &line.budget;
    let given = tree.given_under(None, None);
    BudgetHead {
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
        given: amount_text(t, Amount::clamped(given)),
        free: budget
            .total
            .map(|total| amount_text(t, Amount::clamped(i128::from(total.millionths()) - given))),
        active: budget.active,
        locked: budget.locked,
    }
}

fn rows(
    t: &I18n,
    ordered: &[(&FundLine, usize)],
    tree: &FundTree,
    branches: &[Named<BranchId>],
) -> Vec<FundRow> {
    ordered
        .iter()
        .map(|(line, depth)| {
            let fund = &line.draft.fund;
            let parent = tree.has_children(line.id);
            let free =
                i128::from(fund.allocated.millionths()) - tree.given_under(Some(line.id), None);
            FundRow {
                id: line.id.0,
                code: fund.code.as_str().to_owned(),
                name: fund.name.clone(),
                depth: (*depth).min(MAX_DRAWN_DEPTH),
                branch: fund.branch.map(|id| {
                    branches
                        .iter()
                        .find(|branch| branch.id == id)
                        .map_or_else(|| id.0.to_string(), |branch| branch.name.clone())
                }),
                allocated: amount_text(t, fund.allocated),
                free: parent.then(|| amount_text(t, Amount::clamped(free))),
                parent,
            }
        })
        .collect()
}

/// The form, its selects filled: a fund cannot go under itself or its own funds.
fn form(
    t: &I18n,
    fields: &FundFields,
    ordered: &[(&FundLine, usize)],
    branches: &[Named<BranchId>],
) -> FundForm {
    let editing = fields
        .editing
        .and_then(|id| ordered.iter().find(|(line, _)| line.id.0 == id));
    let mut below = BTreeSet::new();
    if let Some((fund, fund_depth)) = editing {
        // In tree order, a fund's own funds follow it until the depth returns to its own.
        let mut inside = false;
        for (line, depth) in ordered {
            if line.id == fund.id {
                inside = true;
            } else if inside && *depth <= *fund_depth {
                break;
            }
            if inside {
                below.insert(line.id.0);
            }
        }
    }
    let none = |label: String, selected: bool| FundChoice {
        value: String::new(),
        label,
        selected,
    };
    let mut parents = vec![none(t.get("funds-no-parent"), fields.parent.is_empty())];
    parents.extend(
        ordered
            .iter()
            .filter(|(line, _)| !below.contains(&line.id.0))
            .map(|(line, depth)| FundChoice {
                value: line.id.0.to_string(),
                label: format!(
                    "{}{} – {}",
                    "\u{a0}\u{a0}".repeat(*depth),
                    line.draft.fund.code.as_str(),
                    line.draft.fund.name
                ),
                selected: fields.parent == line.id.0.to_string(),
            }),
    );
    let mut branch_choices = vec![none(t.get("funds-any-branch"), fields.branch.is_empty())];
    branch_choices.extend(branches.iter().map(|branch| FundChoice {
        value: branch.id.0.to_string(),
        label: branch.name.clone(),
        selected: fields.branch == branch.id.0.to_string(),
    }));
    FundForm {
        editing: editing.map(|(line, _)| (line.id.0, line.draft.fund.code.as_str().to_owned())),
        code: fields.code.clone(),
        name: fields.name.clone(),
        parents,
        branches: branch_choices,
        allocated: fields.allocated.clone(),
        warn_percent: fields.warn_percent.clone(),
        warn_amount: fields.warn_amount.clone(),
        notes: fields.notes.clone(),
    }
}

/// What the page reads before drawing.
struct Stored {
    budget: BudgetLine,
    funds: Vec<FundLine>,
    branches: Vec<Named<BranchId>>,
}

/// Reads the budget, its funds and the branches; `Err` ends the request.
async fn stored(state: &AppState, budgets: Arc<dyn Budgets>, id: i64) -> Result<Stored, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let budget = budgets.budgets()?.into_iter().find(|line| line.id.0 == id);
        let funds = match &budget {
            Some(line) => budgets.funds(line.id)?,
            None => Vec::new(),
        };
        Ok::<_, BudgetsError>((budget, funds, catalog.codes()))
    })
    .await;
    match read {
        Ok(Ok((Some(budget), funds, Ok(codes)))) => Ok(Stored {
            budget,
            funds,
            branches: codes.branches,
        }),
        Ok(Ok((None, ..))) => Err(StatusCode::NOT_FOUND.into_response()),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// What the page shows besides the stored rows.
struct Shown {
    notices: Vec<Notice>,
    fields: Option<FundFields>,
    params: PageParams,
}

/// The page.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    budgets: Arc<dyn Budgets>,
    id: i64,
    shown: Shown,
) -> Response {
    let stored = match stored(state, budgets, id).await {
        Ok(stored) => stored,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let ordered = tree_order(&stored.funds);
    let tree = tree_of(&stored.funds);
    let fields = shown.fields.unwrap_or_else(|| {
        shown
            .params
            .editar
            .and_then(|fund| stored.funds.iter().find(|line| line.id.0 == fund))
            .map_or_else(
                || FundFields::under(shown.params.sob),
                |line| FundFields::of(t, line),
            )
    });
    let editable = changes_funds(session) && !stored.budget.budget.locked;
    let refusal = shown.notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffBudgetFunds {
        t,
        csrf: &session.csrf,
        notices: shown.notices,
        budget: head(t, &stored.budget, &tree),
        rows: rows(t, &ordered, &tree, &stored.branches),
        form: editable.then(|| form(t, &fields, &ordered, &stored.branches)),
        amount_hint: t.get_with(
            "funds-amount-hint",
            "example",
            &amount_field(t, crate::budgets::EXAMPLE),
        ),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the page: the fund whose form opens, or the parent of a new one.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    editar: Option<i64>,
    sob: Option<i64>,
}

/// `GET /equipe/aquisicao/orcamentos/{id}`.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, budgets)) => {
            let shown = Shown {
                notices: Vec::new(),
                fields: None,
                params,
            };
            page(&state, &session, budgets, id, shown).await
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
        Ok(Ok(BudgetOutput::FundSaved(_))) => Some(Ok(ok(t.get("budgets-saved")))),
        Ok(Ok(BudgetOutput::FundDeleted(_))) => Some(Ok(ok(t.get("funds-deleted")))),
        Ok(Err(BudgetsError::Refused(refusal))) => Some(Err(refused(refusal_text(t, &refusal)))),
        // This page sends no budget command, so a budget answer means a mix-up.
        Ok(Ok(BudgetOutput::BudgetSaved(_) | BudgetOutput::BudgetDeleted(_)) | Err(_)) | Err(_) => {
            None
        }
    }
}

/// The operator who may change funds, or the answer that ends the request.
fn open_for_change(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
) -> Result<(ActiveSession, Arc<dyn Budgets>), Box<Response>> {
    let (session, budgets) = open(state, headers)?;
    if !changes_funds(&session) || !tokens_match(&session.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, budgets))
}

/// `POST /equipe/aquisicao/orcamentos/{id}`: adds, edits or moves a fund.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<FundFields>,
) -> Response {
    let (session, budgets) = match open_for_change(&state, &headers, &fields.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let reader = Arc::clone(&budgets);
    let Ok(Ok(funds)) = tokio::task::spawn_blocking(move || reader.funds(BudgetId(id))).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let refused_with = |notice: Notice, fields: FundFields| Shown {
        notices: vec![notice],
        fields: Some(fields),
        params: PageParams::default(),
    };
    let command = match fields.command(decimal_mark(t), BudgetId(id), &funds) {
        Ok(command) => command,
        Err(FieldProblem::Choice) => return StatusCode::BAD_REQUEST.into_response(),
        Err(problem) => {
            let notice = refused(problem_text(t, problem));
            return page(&state, &session, budgets, id, refused_with(notice, fields)).await;
        }
    };
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice)) => {
            let shown = Shown {
                notices: vec![notice],
                fields: None,
                params: PageParams::default(),
            };
            page(&state, &session, budgets, id, shown).await
        }
        Some(Err(notice)) => {
            page(&state, &session, budgets, id, refused_with(notice, fields)).await
        }
    }
}

/// The delete button's form.
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
    id: i64,
}

/// `POST /equipe/aquisicao/orcamentos/{id}/apagar`: deletes a fund without funds under it
/// (item 13).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Response {
    let (session, budgets) = match open_for_change(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let command = BudgetCommand::DeleteFund {
        id: FundId(form.id),
        desk: None,
    };
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice) | Err(notice)) => {
            let shown = Shown {
                notices: vec![notice],
                fields: None,
                params: PageParams::default(),
            };
            page(&state, &session, budgets, id, shown).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i64, code: &str, parent: Option<i64>) -> FundLine {
        FundLine {
            id: FundId(id),
            draft: FundDraft {
                fund: Fund {
                    code: FundCode::parse(code).unwrap(),
                    name: code.to_owned(),
                    parent: parent.map(FundId),
                    branch: None,
                    allocated: Amount::ZERO,
                    warn_percent: None,
                    warn_amount: None,
                    notes: String::new(),
                    access: FundAccess::Owner,
                },
                owner: None,
                users: BTreeSet::new(),
            },
        }
    }

    #[test]
    fn the_tree_reads_each_parent_before_its_funds() {
        // Stored by code: A, A1, A2, B, B1.
        let lines = [
            line(1, "A", None),
            line(4, "A1", Some(1)),
            line(5, "A2", Some(1)),
            line(2, "B", None),
            line(3, "B1", Some(2)),
            line(6, "B1a", Some(3)),
        ];
        let order: Vec<(i64, usize)> = tree_order(&lines)
            .into_iter()
            .map(|(line, depth)| (line.id.0, depth))
            .collect();
        assert_eq!(order, [(1, 0), (4, 1), (5, 1), (2, 0), (3, 1), (6, 2)]);
        // B cannot go under itself or its own funds.
        let ordered = tree_order(&lines);
        let fields = FundFields {
            editing: Some(2),
            ..FundFields::default()
        };
        let t = I18n::english().unwrap();
        let offered: Vec<String> = form(&t, &fields, &ordered, &[])
            .parents
            .into_iter()
            .map(|choice| choice.value)
            .collect();
        assert_eq!(offered, ["", "1", "4", "5"]);
    }

    #[test]
    fn editing_keeps_who_may_use_the_fund() {
        let mut stored = line(7, "LIV", None);
        stored.draft.owner = Some(elzevir_app::staff::StaffId(3));
        let fields = FundFields {
            editing: Some(7),
            code: " LIV ".to_owned(),
            name: "Livros".to_owned(),
            allocated: "1.000,5".to_owned(),
            warn_percent: "90".to_owned(),
            ..FundFields::default()
        };
        let Ok(BudgetCommand::EditFund { id, draft, desk }) =
            fields.command(DecimalMark::Comma, BudgetId(1), &[stored])
        else {
            panic!("expected an edit")
        };
        assert_eq!((id, desk), (FundId(7), None));
        assert_eq!(draft.fund.access, FundAccess::Owner);
        assert_eq!(draft.owner, Some(elzevir_app::staff::StaffId(3)));
        assert_eq!(draft.fund.allocated.millionths(), 1_000_500_000);
        assert_eq!(
            draft.fund.warn_percent.map(Percent::hundredths),
            Some(9_000)
        );
        let bad = FundFields {
            parent: "x".to_owned(),
            ..fields.clone()
        };
        assert_eq!(
            bad.command(DecimalMark::Comma, BudgetId(1), &[]),
            Err(FieldProblem::Choice)
        );
        let code = FundFields {
            code: " ".to_owned(),
            ..fields
        };
        assert_eq!(
            code.command(DecimalMark::Comma, BudgetId(1), &[]),
            Err(FieldProblem::Code)
        );
    }

    #[test]
    fn percentages_show_as_typed() {
        let t = I18n::portuguese().unwrap();
        let shown = |hundredths| percent_field(&t, Percent::from_hundredths(hundredths).unwrap());
        assert_eq!(shown(9_000), "90");
        assert_eq!(shown(1_250), "12,5");
        assert_eq!(shown(5), "0,05");
    }
}
