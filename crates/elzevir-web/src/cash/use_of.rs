// SPDX-License-Identifier: GPL-3.0-or-later
//! One use of a register: what was counted, what was expected, and closing it
//! (docs/specs/circulation/cash-register.md, items 8 to 13, 39 and 40).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::LineKind;
use elzevir_app::cash::{
    CashCommand, CashError, CashOutput, CashSession, CashSessionId, SessionState,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{
    CashCountRow, CashFact, CashKindRow, CashSessionPage, CashSummaryPage, CashTakingsRow,
    CashTyped, I18n, Notice,
};
use serde::Deserialize;

use super::words::{by_at, difference, fact, movement, said, who};
use super::{Drawers, answered, failed, found, go, notice, opened, register, stored_moment, with};
use crate::active_branch::within_reach;
use crate::circulation::{money, ok, refused};
use crate::patron_account::{label_key, typed_amount};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: Permission = Permission::CashSessions;

/// The page of `session`.
pub(super) fn address(session: CashSessionId) -> String {
    format!("{}/sessoes/{}", super::PATH, session.0)
}

/// Goes to the page of a session just counted, which says whether the count agrees.
pub(super) fn after_count(
    state: &AppState,
    here: (&HeaderMap, &ActiveSession),
    session: CashSessionId,
    Money(difference): Money,
) -> Response {
    let t = &state.inner.i18n;
    let said = if difference == 0 {
        ok(t.get("cash-closed-even"))
    } else {
        refused(t.get("cash-count-off"))
    };
    go(state, here, &address(session), said)
}

/// The session `number`, for who works at its branch.
pub(super) async fn of_reach(
    state: &AppState,
    session: &ActiveSession,
    drawers: &Drawers,
    number: i64,
) -> Result<CashSession, Response> {
    let read = with(drawers, move |port| port.session(CashSessionId(number)));
    let found = match read.await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => return Err(failed(&error, NEEDED)),
    };
    within_reach(state, session, found.branch, NEEDED).await?;
    Ok(found)
}

/// `GET /equipe/circulacao/caixa/sessoes/{session}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match of_reach(&state, &session, &drawers, number).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let notice = notice(&state, &headers, &session, &address(read.id));
    page(&state, &session, &drawers, &read, (notice, None)).await
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    drawers: &Drawers,
    read: &CashSession,
    (notice, typed): (Option<Notice>, Option<CashTyped>),
) -> Response {
    let register = match found(drawers, read.register).await {
        Ok(Some(register)) => register,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    let warns = typed.is_some();
    let counted = read.state != SessionState::Open;
    let page = CashSessionPage {
        t,
        csrf: &session.csrf,
        url: address(read.id),
        title: title(t, read, &register.details.name),
        notice,
        facts: facts(t, read),
        takings: counted.then(|| takings(t, read)),
        movements: read.movements.iter().map(|one| movement(t, one)).collect(),
        kinds: kinds(t, read),
        counts: counts(t, read),
        asks: (read.state == SessionState::Counted).then_some(read.counts.len()),
        typed: typed.unwrap_or_default(),
        warns,
        register_url: register::address(read.register),
    };
    answered(&page, warns)
}

fn title(t: &I18n, read: &CashSession, register: &str) -> String {
    let number = read.id.0.to_string();
    t.get_texts(
        "cash-session-named",
        &[("number", &number), ("name", register)],
    )
}

/// `GET /equipe/circulacao/caixa/sessoes/{session}/resumo`: the summary to print, which has
/// no name of a patron. While the session takes money there is none, because it would say
/// what the count should find.
///
/// Koha: `modals/cashup_summary.inc`, `Koha::Cash::Register::Cashup::summary`
pub(super) async fn summary(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match of_reach(&state, &session, &drawers, number).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    if read.state == SessionState::Open {
        let said = refused(t.get("cash-summary-not-counted"));
        return go(&state, (&headers, &session), &address(read.id), said);
    }
    let register = match found(&drawers, read.register).await {
        Ok(Some(register)) => register,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => return failed(&error, NEEDED),
    };
    let within = crate::active_branch::branches(&state, &session).await;
    render(&CashSummaryPage {
        t,
        back: address(read.id),
        title: title(t, &read, &register.details.name),
        branch: within
            .into_iter()
            .find(|branch| branch.id == read.branch.0)
            .map_or_else(String::new, |branch| branch.name),
        facts: facts(t, &read),
        takings: takings(t, &read),
        kinds: kinds(t, &read),
        movements: read.movements.iter().map(|one| movement(t, one)).collect(),
        counts: counts(t, &read),
    })
}

fn counts(t: &I18n, read: &CashSession) -> Vec<CashCountRow> {
    read.counts
        .iter()
        .map(|count| CashCountRow {
            when: stored_moment(t, &count.done.at),
            counted: money(t, count.counted),
            who: who(t, &count.done),
        })
        .collect()
}

fn kinds(t: &I18n, read: &CashSession) -> Vec<CashKindRow> {
    read.kinds
        .iter()
        .map(|of| CashKindRow {
            what: match of.kind {
                Some(kind) => t.get(&label_key(LineKind::Debit(kind))),
                None => t.get("cash-kind-none"),
            },
            received: money(t, of.received),
            given_back: money(t, of.given_back),
        })
        .collect()
}

fn facts(t: &I18n, read: &CashSession) -> Vec<CashFact> {
    if read.never_counted() {
        return koha_facts(t, read);
    }
    let state = match (read.state, &read.closed) {
        (SessionState::Open, _) => t.get("cash-session-open"),
        (SessionState::Closed, Some(closed)) => by_at(t, "cash-session-closed", closed),
        (SessionState::Counted | SessionState::Closed, _) => t.get("cash-session-counted"),
    };
    let mut facts = vec![
        fact(t, "cash-session-state", state),
        fact(
            t,
            "cash-opened-by",
            by_at(t, "cash-state-open", &read.opened),
        ),
        fact(t, "cash-started-with", money(t, read.float)),
    ];
    if let Some(last) = read.counts.last() {
        facts.push(fact(t, "cash-counted", money(t, last.counted)));
    }
    if let Some(expected) = read.expected {
        facts.push(fact(t, "cash-expected", money(t, expected)));
    }
    if let Some(off) = read.difference() {
        facts.push(fact(t, "cash-difference", difference(t, off)));
    }
    if !read.reason.is_empty() {
        facts.push(fact(t, "cash-reason", read.reason.clone()));
    }
    facts
}

/// What a cash-up of Koha says: there is no change at the start, no count, and no difference
/// to show (item 44).
fn koha_facts(t: &I18n, read: &CashSession) -> Vec<CashFact> {
    let closed = read.closed.as_ref();
    let mut facts = vec![
        fact(
            t,
            "cash-session-state",
            closed.map_or_else(String::new, |closed| by_at(t, "cash-koha-closed", closed)),
        ),
        fact(t, "cash-koha-since", stored_moment(t, &read.opened.at)),
    ];
    if let Some(amount) = read.expected {
        facts.push(fact(t, "cash-koha-amount", money(t, amount)));
    }
    facts
}

fn takings(t: &I18n, read: &CashSession) -> Vec<CashTakingsRow> {
    read.takings
        .iter()
        .map(|by| CashTakingsRow {
            method: by
                .method
                .clone()
                .unwrap_or_else(|| t.get("cash-method-none")),
            in_drawer: t.get(if by.in_drawer {
                "cash-in-drawer-yes"
            } else {
                "cash-in-drawer-no"
            }),
            received: money(t, by.received),
            given_back: money(t, by.given_back),
        })
        .collect()
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    /// `contar` or `explicar`.
    acao: String,
    /// How many counts the page showed.
    depois: u32,
    #[serde(default)]
    contado: String,
    #[serde(default)]
    motivo: String,
}

/// `POST /equipe/circulacao/caixa/sessoes/{session}`.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let read = match of_reach(&state, &session, &drawers, number).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (desk, id, after) = (read.branch, read.id, typed.depois);
    let command = match (typed.acao.as_str(), typed_amount(&typed.contado)) {
        ("contar", Some(counted)) => Some(CashCommand::Count {
            desk,
            session: id,
            counted,
            after,
        }),
        ("contar", None) => None,
        ("explicar", _) => Some(CashCommand::Explain {
            desk,
            session: id,
            reason: typed.motivo.clone(),
            after,
        }),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let kept = CashTyped {
        counted: typed.contado,
        reason: typed.motivo,
        ..CashTyped::default()
    };
    let Some(command) = command else {
        let notice = Some(refused(t.get("cash-refused-amount")));
        return page(&state, &session, &drawers, &read, (notice, Some(kept))).await;
    };
    let actor = session.identity.id;
    let changed = with(&drawers, move |port| port.change_cash(actor, command)).await;
    let here = (&headers, &session);
    match changed {
        Ok(CashOutput::Counted { difference, .. }) => after_count(&state, here, id, difference),
        Ok(_) => go(&state, here, &address(id), ok(t.get("cash-closed-reason"))),
        Err(CashError::Refused(refusal)) => {
            let notice = Some(said(t, &refusal));
            // Read again: somebody may have counted or closed it meanwhile.
            match of_reach(&state, &session, &drawers, number).await {
                Ok(read) => page(&state, &session, &drawers, &read, (notice, Some(kept))).await,
                Err(response) => response,
            }
        }
        Err(error) => failed(&error, NEEDED),
    }
}
