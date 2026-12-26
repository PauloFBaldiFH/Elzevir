// SPDX-License-Identifier: GPL-3.0-or-later
//! The uses a register had, and the History of it and of each one
//! (docs/specs/circulation/cash-register.md, items 41 and 42).

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::cash::{CashRegisterId, CashSessionId, CashUse, SessionState, USES_PAGE_SIZE};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{CashUseRow, CashUsesPage, I18n};

use super::words::{by_at, difference};
use super::{counted, failed, opened, register, stored_moment, use_of, with};
use crate::circulation::money;
use crate::patron_trail::TrailQuery;
use crate::{AppState, render};

const NEEDED: Permission = Permission::CashSessions;

/// What a History is of.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Logged {
    /// A register.
    Register(CashRegisterId),
    /// One use of a register.
    Session(CashSessionId),
}

/// The list of the uses of `register`.
pub(super) fn address(register: CashRegisterId) -> String {
    format!("{}/usos", register::address(register))
}

/// `GET /equipe/circulacao/caixa/{register}/usos`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let of = match register::of_reach(&state, &session, &drawers, number).await {
        Ok(of) => of,
        Err(response) => return response,
    };
    let (id, page) = (of.id, query.page());
    let offset = (page - 1).saturating_mul(USES_PAGE_SIZE);
    let read = match with(&drawers, move |port| port.uses(id, offset)).await {
        Ok(read) => read,
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    let at = |page: usize| format!("{}?pagina={page}", address(id));
    render(&CashUsesPage {
        t,
        register: of.details.name,
        register_url: register::address(id),
        total: counted(t, "cash-uses-total", read.total),
        rows: read.uses.iter().map(|one| row(t, one)).collect(),
        previous: (page > 1).then(|| at(page - 1)),
        next: (offset.saturating_add(USES_PAGE_SIZE) < read.total).then(|| at(page + 1)),
    })
}

fn row(t: &I18n, one: &CashUse) -> CashUseRow {
    let off = one
        .counted
        .zip(one.expected)
        .map(|(counted, expected)| elzevir_domain::catalog::Money(counted.0 - expected.0));
    CashUseRow {
        href: use_of::address(one.id),
        number: one.id.0,
        opened: if one.never_counted() {
            stored_moment(t, &one.opened.at)
        } else {
            by_at(t, "cash-by-at", &one.opened)
        },
        state: match (&one.closed, one.state) {
            (Some(closed), _) if one.never_counted() => by_at(t, "cash-koha-closed", closed),
            (Some(closed), _) => by_at(t, "cash-session-closed", closed),
            (None, SessionState::Open) => t.get("cash-session-open"),
            (None, _) => t.get("cash-session-counted"),
        },
        counted: one.counted.map(|amount| money(t, amount)),
        difference: off.map(|off| difference(t, off)),
    }
}

/// `GET /equipe/circulacao/caixa/{register}/historico`.
pub(super) async fn of_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match register::of_reach(&state, &session, &drawers, number).await {
        Ok(of) => {
            let of = Logged::Register(of.id);
            crate::entity_trail::of_cash(&state, &headers, of, &query).await
        }
        Err(response) => response,
    }
}

/// `GET /equipe/circulacao/caixa/sessoes/{session}/historico`.
pub(super) async fn of_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, drawers) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match use_of::of_reach(&state, &session, &drawers, number).await {
        Ok(of) => {
            let of = Logged::Session(of.id);
            crate::entity_trail::of_cash(&state, &headers, of, &query).await
        }
        Err(response) => response,
    }
}
