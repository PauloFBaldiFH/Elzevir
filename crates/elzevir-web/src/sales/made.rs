// SPDX-License-Identifier: GPL-3.0-or-later
//! The sales made, each with its receipt, and the money given back
//! (docs/specs/circulation/sales.md, items 13 to 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{AccountLineId, SendId};
use elzevir_app::cash::CashRegisterId;
use elzevir_app::patron_payment_methods::PaymentMethodId;
use elzevir_app::sales::{
    GiveBack, SALES_PAGE_SIZE, Sale, SaleId, SaleRow, SalesCommand, SalesDesk, SalesError, SoldItem,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_web_templates::{
    CashChoice, I18n, Notice, RefundTyped, SaleListRow, SalePage, SalesListPage, SoldRow,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::words::said;
use super::{Logged, PATH, failed, methods, opened, registers, with};
use crate::active_branch::within_reach;
use crate::cash::{answered, at_branch, counted, go, notice, stored_moment};
use crate::circulation::{money, now, ok, refused};
use crate::patron_account::typed_amount;
use crate::patron_trail::TrailQuery;
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: Permission = Permission::CashSessions;

/// The page of `sale`.
fn address(sale: SaleId) -> String {
    format!("{PATH}/{}", sale.0)
}

/// The page of a sale right after it was made.
pub(super) fn just_sold(sale: SaleId) -> String {
    format!("{}?feita=1", address(sale))
}

/// What the address of the list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Listed {
    /// The branch, or empty for the active one.
    biblioteca: String,
    /// The day, or empty for every one.
    dia: String,
    pagina: Option<usize>,
}

fn seller(t: &I18n, seller: Option<&String>) -> String {
    seller.cloned().unwrap_or_else(|| t.get("cash-somebody"))
}

fn some_money(t: &I18n, amount: Money) -> Option<String> {
    (amount.0 > 0).then(|| money(t, amount))
}

/// `GET /equipe/circulacao/vendas/lista`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Listed>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let branch = asked.biblioteca.trim().parse().ok().map(BranchId);
    let (branches, at) = match at_branch(&state, &session, (branch, NEEDED)).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let day: Option<Date> = asked.dia.trim().parse().ok();
    let page = asked.pagina.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(SALES_PAGE_SIZE);
    let read = match at {
        Some(at) => with(&port, move |port| port.sales(at, day, offset)).await,
        None => Ok(elzevir_app::sales::SalesPage::default()),
    };
    let read = match read {
        Ok(read) => read,
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    let day = day.map(|day| day.to_string()).unwrap_or_default();
    let branch = at.map_or(0, |at| at.0);
    let to = |page: usize| format!("{PATH}/lista?biblioteca={branch}&dia={day}&pagina={page}");
    render(&SalesListPage {
        t,
        total: counted(t, "sales-count", read.total),
        rows: read.rows.iter().map(|one| listed(t, one)).collect(),
        previous: (page > 1).then(|| to(page - 1)),
        next: (offset.saturating_add(SALES_PAGE_SIZE) < read.total).then(|| to(page + 1)),
        branches,
        day,
    })
}

fn listed(t: &I18n, one: &SaleRow) -> SaleListRow {
    SaleListRow {
        href: address(one.id),
        number: one.id.0,
        when: stored_moment(t, &one.at),
        seller: seller(t, one.seller.as_ref()),
        articles: one.articles,
        total: money(t, one.total),
        refunded: some_money(t, one.refunded),
    }
}

/// The sale `number`, for who works at its branch.
async fn of_reach(
    state: &AppState,
    session: &ActiveSession,
    port: &Arc<dyn SalesDesk>,
    (number, permission): (i64, Permission),
) -> Result<Sale, Response> {
    let found = match with(port, move |port| port.sale(SaleId(number))).await {
        Ok(Some(found)) => found,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => return Err(failed(&error, permission)),
    };
    within_reach(state, session, found.branch, permission).await?;
    Ok(found)
}

/// How a sale is opened.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Opened {
    /// It was made just now.
    feita: Option<String>,
    /// Only its receipt, to be printed from a frame of the same page.
    recibo: Option<String>,
}

/// `GET /equipe/circulacao/vendas/{sale}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(how): Query<Opened>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let sale = match of_reach(&state, &session, &port, (number, NEEDED)).await {
        Ok(sale) => sale,
        Err(response) => return response,
    };
    let framed = how.recibo.is_some();
    // The choice of the receipt of a payment (item 14).
    let prints = how.feita.is_some()
        && !framed
        && crate::policy_in_force::read(&state)
            .await
            .is_ok_and(|policy| policy.open_receipt_after_payment().value);
    let said = if framed {
        None
    } else {
        notice(&state, &headers, &session, &address(sale.id))
    };
    let mut response = page(&state, &session, &sale, (prints, said, None)).await;
    if framed {
        crate::contents::framed_by_own_pages(&mut response);
    }
    response
}

/// What was typed to give money back, beside what the page keeps of it.
struct Kept {
    typed: RefundTyped,
    method: Option<i64>,
    register: Option<i64>,
}

fn sold(t: &I18n, one: &SoldItem) -> SoldRow {
    SoldRow {
        line: one.line.0,
        name: one.name.clone(),
        quantity: one.quantity,
        unit: money(t, one.unit),
        amount: money(t, one.amount),
        refunded: some_money(t, one.refunded),
        refundable: some_money(t, one.refundable()),
    }
}

/// What the form starts with: the whole of the only article that may be given back.
fn first_typed(t: &I18n, sale: &Sale) -> RefundTyped {
    let mut left = sale.items.iter().filter(|one| one.refundable().0 > 0);
    match (left.next(), left.next()) {
        (Some(only), None) => RefundTyped {
            line: Some(only.line.0),
            amount: money(t, only.refundable()),
            reason: String::new(),
        },
        _ => RefundTyped::default(),
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    sale: &Sale,
    (prints, notice, kept): (bool, Option<Notice>, Option<Kept>),
) -> Response {
    let t = &state.inner.i18n;
    let gives_back = session.identity.can(Permission::RefundSales)
        && sale.items.iter().any(|one| one.refundable().0 > 0);
    let (methods, cash) = if gives_back {
        let method = kept.as_ref().and_then(|kept| kept.method);
        let register = kept.as_ref().and_then(|kept| kept.register);
        let methods = match methods(state, method).await {
            Ok(methods) => methods,
            Err(response) => return response,
        };
        let cash = registers(state, session, (Some(sale.branch.0), register)).await;
        (methods, cash)
    } else {
        (Vec::new(), CashChoice::default())
    };
    let Ok(send) = random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let warns = kept.is_some();
    let page = SalePage {
        t,
        csrf: &session.csrf,
        send,
        url: address(sale.id),
        title: t.get_with("sales-numbered", "number", &sale.id.0.to_string()),
        notice,
        branch: sale.branch_name.clone(),
        receipt: sale.receipt.clone(),
        when: stored_moment(t, &sale.at),
        seller: seller(t, sale.seller.as_ref()),
        method: sale.method.clone(),
        rows: sale.items.iter().map(|one| sold(t, one)).collect(),
        total: money(t, sale.total()),
        refunded: some_money(t, sale.refunded()),
        buyer: (sale.patron)
            .filter(|_| session.identity.can(Permission::OperateDesk))
            .map(|patron| format!("{}?secao=conta", crate::after_post::record_page(patron))),
        prints,
        gives_back,
        methods,
        cash,
        typed: kept.map_or_else(|| first_typed(t, sale), |kept| kept.typed),
        warns,
    };
    answered(&page, warns)
}

/// What a person sent to give money back.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    send: String,
    linha: i64,
    #[serde(default)]
    valor: String,
    #[serde(default)]
    motivo: String,
    #[serde(default)]
    metodo: String,
    #[serde(default)]
    caixa: String,
}

/// `POST /equipe/circulacao/vendas/{sale}`.
pub(super) async fn give_back(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let needed = Permission::RefundSales;
    let (session, port) = match opened(&state, &headers, needed) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let sale = match of_reach(&state, &session, &port, (number, needed)).await {
        Ok(sale) => sale,
        Err(response) => return response,
    };
    let Some(send) = SendId::parse(&typed.send) else {
        return (StatusCode::BAD_REQUEST, "unknown form").into_response();
    };
    let t = &state.inner.i18n;
    let method = typed.metodo.parse().ok();
    let register = typed.caixa.parse().ok();
    let notice = match typed_amount(&typed.valor) {
        None => refused(t.get("cash-refused-amount")),
        Some(amount) => {
            let command = SalesCommand::Refund(GiveBack {
                desk: sale.branch,
                register: register.map(CashRegisterId),
                method: method.map(PaymentMethodId),
                sale: sale.id,
                line: AccountLineId(typed.linha),
                amount,
                reason: typed.motivo.clone(),
                at: now(&state),
                send,
            });
            let chosen = (sale.branch, register.map(CashRegisterId));
            crate::cash::chosen(&state, &session, chosen);
            let actor = session.identity.id;
            match with(&port, move |port| port.change_sales(actor, command)).await {
                Ok(_) => {
                    let said = t.get_with("sales-given-back", "amount", &money(t, amount));
                    return go(&state, (&headers, &session), &address(sale.id), ok(said));
                }
                Err(SalesError::Refused(refusal)) => said(t, &refusal, &[]),
                Err(error) => return failed(&error, needed),
            }
        }
    };
    let kept = Kept {
        typed: RefundTyped {
            line: Some(typed.linha),
            amount: typed.valor,
            reason: typed.motivo,
        },
        method,
        register,
    };
    page(&state, &session, &sale, (false, Some(notice), Some(kept))).await
}

/// `GET /equipe/circulacao/vendas/{sale}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match of_reach(&state, &session, &port, (number, NEEDED)).await {
        Ok(sale) => {
            let of = Logged::Sale(sale.id);
            crate::entity_trail::of_sales(&state, &headers, of, &query).await
        }
        Err(response) => response,
    }
}
