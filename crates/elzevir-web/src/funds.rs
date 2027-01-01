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
    BudgetChangeRefusal, BudgetCommand, BudgetLine, BudgetOutput, Budgets, BudgetsError, FundLine,
};
use elzevir_app::catalog::Named;
use elzevir_app::invoices::FundInvoiceCost;
use elzevir_app::order_lines::FundLineCost;
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::fund::{FundId, FundNode, FundRefusal, FundTree};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BudgetHead, FundChoice, FundRow, I18n, Notice, StaffBudgetFunds};
use serde::Deserialize;

use crate::budgets::{amount_field, amount_text, decimal_mark};
use crate::circulation::{ok, refused};
use crate::fund_form::{FieldProblem, FundFields, Offered, StaffName, chosen, form, problem_text};
use crate::fund_uses::use_rows;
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
        BudgetChangeRefusal::Stale => t.get("funds-error-stale"),
        BudgetChangeRefusal::Locked => t.get("funds-locked-hint"),
        BudgetChangeRefusal::CodeTaken(code) => {
            t.get_with("funds-error-code-taken", "code", code.as_str())
        }
        BudgetChangeRefusal::NotYours => t.get("funds-error-not-yours"),
        BudgetChangeRefusal::UnknownBranch(_) => t.get("funds-error-branch"),
        BudgetChangeRefusal::UnknownBudget(_) => t.get("budgets-error-unknown"),
        BudgetChangeRefusal::UnknownStaff(_) => t.get("funds-error-staff"),
        BudgetChangeRefusal::FundHasLines { lines } => t.get_numbers(
            "funds-error-has-lines",
            &[("count", u64::try_from(*lines).unwrap_or(u64::MAX))],
        ),
        BudgetChangeRefusal::FundHasInvoices { invoices } => t.get_numbers(
            "funds-error-has-invoices",
            &[("count", u64::try_from(*invoices).unwrap_or(u64::MAX))],
        ),
        // This page sends no budget change.
        BudgetChangeRefusal::AlreadySent(_)
        | BudgetChangeRefusal::UnknownFund(_)
        | BudgetChangeRefusal::Copy(_)
        | BudgetChangeRefusal::SameBudget
        | BudgetChangeRefusal::Inactive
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

/// Who may use a fund, as its row says it: the rule and the owner's login.
fn who(t: &I18n, line: &FundLine, staff: &[StaffName]) -> (String, Option<String>) {
    let rule = t.get(&format!(
        "funds-access-{}-short",
        line.draft.fund.access.as_str()
    ));
    let owner = line.draft.owner.map(|id| {
        staff
            .iter()
            .find(|(staff_id, _)| *staff_id == id)
            .map_or_else(|| id.0.to_string(), |(_, login)| login.clone())
    });
    (rule, owner)
}

fn rows(
    t: &I18n,
    ordered: &[(&FundLine, usize)],
    tree: &FundTree,
    stored: &Stored,
) -> Vec<FundRow> {
    ordered
        .iter()
        .map(|(line, depth)| {
            let fund = &line.draft.fund;
            let parent = tree.has_children(line.id);
            let free =
                i128::from(fund.allocated.millionths()) - tree.given_under(Some(line.id), None);
            let (rule, owner) = who(t, line, &stored.every_staff);
            FundRow {
                id: line.id.0,
                code: fund.code.as_str().to_owned(),
                name: fund.name.clone(),
                depth: (*depth).min(MAX_DRAWN_DEPTH),
                branch: fund.branch.map(|id| {
                    stored
                        .branches
                        .iter()
                        .find(|branch| branch.id == id)
                        .map_or_else(|| id.0.to_string(), |branch| branch.name.clone())
                }),
                allocated: amount_text(t, fund.allocated),
                free: parent.then(|| amount_text(t, Amount::clamped(free))),
                parent,
                rule,
                owner: owner.map(|login| t.get_with("funds-owner-named", "login", &login)),
                users: (!line.draft.users.is_empty()).then(|| {
                    let count = u64::try_from(line.draft.users.len()).unwrap_or(u64::MAX);
                    t.get_numbers("funds-users-count", &[("count", count)])
                }),
            }
        })
        .collect()
}

/// What the page reads before drawing.
struct Stored {
    budget: BudgetLine,
    funds: Vec<FundLine>,
    branches: Vec<Named<BranchId>>,
    /// Every staff account, to name owners.
    every_staff: Vec<StaffName>,
    /// The active ones, which the form offers.
    active_staff: Vec<StaffName>,
    /// The order lines charged to its funds; `None` when the library keeps no lines.
    lines: Option<Vec<FundLineCost>>,
    /// The invoices' shipping costs and adjustments charged to its funds.
    invoices: Vec<FundInvoiceCost>,
}

/// Reads the budget, its funds, the branches and the staff; `Err` ends the request.
async fn stored(state: &AppState, budgets: Arc<dyn Budgets>, id: i64) -> Result<Stored, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let profiles = state.staff_profiles.clone();
    let order_lines = state.order_lines.clone();
    let invoices = state.invoices.clone();
    let read = tokio::task::spawn_blocking(move || {
        let budget = budgets.budgets()?.into_iter().find(|line| line.id.0 == id);
        let funds = match &budget {
            Some(line) => budgets.funds(line.id)?,
            None => Vec::new(),
        };
        // Without the staff directory the form offers nobody to name.
        let members = profiles.map(|profiles| profiles.members());
        let lines = order_lines.map(|lines| lines.budget_lines(BudgetId(id)));
        let charged = invoices.map(|invoices| invoices.budget_invoices(BudgetId(id)));
        Ok::<_, BudgetsError>((budget, funds, catalog.codes(), members, (lines, charged)))
    })
    .await;
    let (budget, funds, codes, members, (lines, invoices)) = match read {
        Ok(Ok((Some(budget), funds, Ok(codes), members, read_costs))) => {
            (budget, funds, codes, members, read_costs)
        }
        Ok(Ok((None, ..))) => return Err(StatusCode::NOT_FOUND.into_response()),
        _ => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let lines = match lines {
        Some(Ok(lines)) => Some(lines),
        None => None,
        Some(Err(_)) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let invoices = match invoices {
        Some(Ok(invoices)) => invoices,
        None => Vec::new(),
        Some(Err(_)) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let members = match members {
        Some(Ok(members)) => members,
        None => Vec::new(),
        Some(Err(_)) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let mut every_staff: Vec<(StaffName, bool)> = members
        .into_iter()
        .map(|member| ((member.id, member.login), member.active))
        .collect();
    every_staff.sort_by(|left, right| left.0.1.cmp(&right.0.1));
    Ok(Stored {
        budget,
        funds,
        branches: codes.branches,
        active_staff: every_staff
            .iter()
            .filter(|(_, active)| *active)
            .map(|(name, _)| name.clone())
            .collect(),
        every_staff: every_staff.into_iter().map(|(name, _)| name).collect(),
        lines,
        invoices,
    })
}

/// What the page shows besides the stored rows.
struct Shown {
    notices: Vec<Notice>,
    fields: Option<FundFields>,
    params: PageParams,
}

/// The desk select above the tree, for staff whom a fund's branch rule may concern:
/// those who change funds without `all_funds`.
fn desks(session: &ActiveSession, branches: &[Named<BranchId>], desk: &str) -> Vec<FundChoice> {
    if session.identity.can(Permission::AllFunds) || !changes_funds(session) {
        return Vec::new();
    }
    let mut choices = vec![FundChoice {
        value: String::new(),
        label: String::new(),
        selected: desk.is_empty(),
    }];
    choices.extend(branches.iter().map(|branch| FundChoice {
        value: branch.id.0.to_string(),
        label: branch.name.clone(),
        selected: desk == branch.id.0.to_string(),
    }));
    if choices.len() == 1 {
        choices.clear();
    }
    choices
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
    let desk = shown
        .params
        .unidade
        .map(|desk| desk.to_string())
        .unwrap_or_default();
    let fields = shown.fields.unwrap_or_else(|| {
        shown
            .params
            .editar
            .and_then(|fund| stored.funds.iter().find(|line| line.id.0 == fund))
            .map_or_else(
                || FundFields::under(shown.params.sob, &desk),
                |line| FundFields::of(t, line, &desk),
            )
    });
    let mut desks = desks(session, &stored.branches, &fields.desk);
    if let Some(first) = desks.first_mut() {
        first.label = t.get("funds-desk-none");
    }
    let editable = changes_funds(session) && !stored.budget.budget.locked;
    let offered = Offered {
        branches: &stored.branches,
        staff: &stored.active_staff,
    };
    let refusal = shown.notices.iter().any(|notice| notice.refused);
    let values = state.technical().fund_values();
    let mut response = render(&StaffBudgetFunds {
        t,
        csrf: &session.csrf,
        notices: shown.notices,
        budget: head(t, &stored.budget, &tree),
        rows: rows(t, &ordered, &tree, &stored),
        form: editable.then(|| form(t, &fields, &ordered, &offered)),
        amount_hint: t.get_with(
            "funds-amount-hint",
            "example",
            &amount_field(t, crate::budgets::EXAMPLE),
        ),
        desks: if editable { desks } else { Vec::new() },
        desk: fields.desk.clone(),
        uses: stored.lines.as_ref().map(|lines| {
            use_rows(
                t,
                &ordered,
                |line| tree.has_children(line.id),
                lines,
                &stored.invoices,
                values,
                MAX_DRAWN_DEPTH,
            )
        }),
        with_tax: values.include_tax,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the page: the fund whose form opens, the parent of a new one, and the
/// branch the staff member works at.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    editar: Option<i64>,
    sob: Option<i64>,
    unidade: Option<i64>,
}

impl PageParams {
    /// The page after a change, at the same desk.
    fn at(desk: &str) -> Self {
        Self {
            unidade: desk.parse().ok(),
            ..Self::default()
        }
    }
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
        Ok(
            Ok(
                BudgetOutput::BudgetSaved(_)
                | BudgetOutput::BudgetDeleted(_)
                | BudgetOutput::Switched { .. }
                | BudgetOutput::Copied { .. }
                | BudgetOutput::LinesMoved(_),
            )
            | Err(_),
        )
        | Err(_) => None,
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
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let Some(fields) = FundFields::posted(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (session, budgets) = match open_for_change(&state, &headers, &fields.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let refused_with = |notice: Notice, fields: FundFields| Shown {
        notices: vec![notice],
        params: PageParams::at(&fields.desk),
        fields: Some(fields),
    };
    let command = match fields.command(decimal_mark(t), BudgetId(id)) {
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
                params: PageParams::at(&fields.desk),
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
    #[serde(default)]
    desk: String,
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
    let Ok(desk) = chosen(&form.desk) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let command = BudgetCommand::DeleteFund {
        id: FundId(form.id),
        desk: desk.map(BranchId),
    };
    match submit(&state, &session, &budgets, command).await {
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Some(Ok(notice) | Err(notice)) => {
            let shown = Shown {
                notices: vec![notice],
                fields: None,
                params: PageParams::at(&form.desk),
            };
            page(&state, &session, budgets, id, shown).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::budgets::FundDraft;
    use elzevir_domain::acquisitions::fund::{Fund, FundAccess, FundCode};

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
        // Stored by code: A, A1, A2, B, B1, B1a.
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
        let offered = Offered {
            branches: &[],
            staff: &[],
        };
        let parents: Vec<String> = form(&t, &fields, &ordered, &offered)
            .parents
            .into_iter()
            .map(|choice| choice.value)
            .collect();
        assert_eq!(parents, ["", "1", "4", "5"]);
    }
}
