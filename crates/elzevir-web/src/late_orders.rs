// SPDX-License-Identifier: GPL-3.0-or-later
//! The late orders page (docs/specs/acquisitions/late-orders.md, items 5, 6 and 8): the
//! lines of closed baskets still waiting for copies, filtered by delay, expected window and
//! vendor, with the expected date's field for staff who may manage the basket.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::late_orders::{
    DeliveryChange, LateList, LateOrderCommand, LateOrderOutput, LateOrders, LateOrdersError,
    LateQuery, WaitingLine,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::late_order::{Delay, Window};
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_web_templates::{I18n, LateOrderRow, LateVendorChoice, Notice, StaffLateOrders};
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::basket_page;
use crate::budgets::{amount_text, balance_text};
use crate::circulation::{ok, refused};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PATH: &str = "/equipe/aquisicao/pedidos-atrasados";

/// Where the expected date's form is sent.
const DATE_PATH: &str = "/equipe/aquisicao/pedidos-atrasados/data-prevista";

/// The page's routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(show))
        .route(DATE_PATH, post(change_date))
}

/// Whether the staff member may see late orders, so the tools list the page (item 8).
pub(crate) fn checks_late_orders(state: &AppState, session: &ActiveSession) -> bool {
    state.late_orders.is_some() && session.identity.can(Permission::ReceiveOrders)
}

/// Whether the staff member may change expected dates: the writer then checks the basket
/// (item 6).
fn changes_dates(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Orders) || session.identity.can(Permission::AllOrders)
}

/// The signed-in staff member who may see late orders, with the port; or the answer that
/// ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn LateOrders>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(late_orders) = state.late_orders.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::ReceiveOrders) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, late_orders))
}

/// The filter as the address carries it (item 5); every field may be empty.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Filter {
    #[serde(default)]
    atraso: String,
    #[serde(default)]
    de: String,
    #[serde(default)]
    ate: String,
    #[serde(default)]
    fornecedor: String,
    /// The line whose expected date was just saved.
    #[serde(default)]
    salva: Option<i64>,
}

impl Filter {
    /// The filter as a query string, without the notice of the last change.
    fn query_string(&self) -> String {
        // Encoding plain text pairs cannot fail; an empty filter lists everything.
        serde_urlencoded::to_string([
            ("atraso", self.atraso.trim()),
            ("de", self.de.trim()),
            ("ate", self.ate.trim()),
            ("fornecedor", self.fornecedor.trim()),
        ])
        .unwrap_or_default()
    }

    /// The query the filter asks for on `today`, or the message key of why it is refused:
    /// a delay that is not a number from 0 to 999, a day that is not a date, or a first day
    /// after the last (items 2 and 3).
    fn query(&self, today: Date) -> Result<LateQuery, &'static str> {
        let delay = Delay::parse(&self.atraso).ok_or("late-orders-error-delay")?;
        let day = |text: &str| -> Result<Option<Date>, &'static str> {
            let text = text.trim();
            if text.is_empty() {
                return Ok(None);
            }
            text.parse().map(Some).map_err(|_| "late-orders-error-day")
        };
        let window =
            Window::new(day(&self.de)?, day(&self.ate)?).map_err(|_| "late-orders-error-window")?;
        let vendor = self.fornecedor.trim().parse().ok().map(VendorId);
        Ok(LateQuery {
            delay,
            window,
            vendor,
            today,
        })
    }
}

/// A day as the date field reads it.
fn field_day(day: Option<Date>) -> String {
    day.map(|day| day.to_string()).unwrap_or_default()
}

/// The page's row for `line` (Koha: `acqui/lateorders.tt`).
fn row(t: &I18n, line: &WaitingLine, today: Date) -> LateOrderRow {
    let details = &line.details;
    let closed = line.wait.closed_on.map_or_else(String::new, |closed_on| {
        let days = line.wait.days_since_closed(today).unwrap_or(0).to_string();
        t.get_texts(
            "late-orders-closed-days",
            &[("day", &shown(t, closed_on)), ("days", &days)],
        )
    });
    let expected = line.expected_on();
    let remaining = line.wait.quantity.saturating_sub(line.wait.received);
    let subtotal =
        Balance::from_millionths(i128::from(details.retail.millionths()) * i128::from(remaining));
    let published = [details.publisher.as_deref(), details.published.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    LateOrderRow {
        line: line.line.0,
        row_version: line.row_version,
        closed,
        expected: expected.map(|day| shown(t, day)).unwrap_or_default(),
        expected_value: field_day(expected),
        vendor: line.vendor_name.clone(),
        title: line
            .title
            .clone()
            .unwrap_or_else(|| t.get("late-orders-no-record")),
        author: details.author.clone().unwrap_or_default(),
        published,
        quantity: line.wait.quantity,
        cost: t.get_texts(
            "late-orders-cost-text",
            &[
                ("price", &amount_text(t, details.retail)),
                ("copies", &remaining.to_string()),
                ("total", &balance_text(t, subtotal)),
            ],
        ),
        basket: t.get_texts(
            "late-orders-basket-text",
            &[
                ("name", &line.basket_name),
                ("number", &line.basket.0.to_string()),
            ],
        ),
        basket_href: basket_page(line.basket),
        basket_created: shown(t, details.basket_created_on),
        branch: details.branch.clone().unwrap_or_default(),
        budget: details.budget.clone(),
        fund: details.fund.clone(),
        claims: line.claims.len(),
        claimed: line
            .claims
            .last()
            .map(|day| shown(t, *day))
            .unwrap_or_default(),
        note: details.note.clone(),
        vendor_note: details.vendor_note.clone(),
        isbn: details.isbn.clone().unwrap_or_default(),
    }
}

/// The page for `filter`, with `notices`.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    late_orders: Arc<dyn LateOrders>,
    filter: &Filter,
    mut notices: Vec<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let today = today(state);
    let query = filter.query(today);
    let list = match query {
        Ok(query) => {
            let read = tokio::task::spawn_blocking(move || late_orders.late_lines(&query)).await;
            let Ok(Ok(list)) = read else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            list
        }
        Err(key) => {
            notices.push(refused(t.get(key)));
            LateList::default()
        }
    };
    let chosen = filter.fornecedor.trim().parse::<i64>().ok();
    let rows: Vec<LateOrderRow> = list.lines.iter().map(|line| row(t, line, today)).collect();
    let total = list.lines.iter().fold(Balance::ZERO, |sum, line| {
        let remaining = line.wait.quantity.saturating_sub(line.wait.received);
        sum + Balance::from_millionths(
            i128::from(line.details.retail.millionths()) * i128::from(remaining),
        )
    });
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffLateOrders {
        t,
        csrf: &session.csrf,
        notices,
        delay: filter.atraso.trim().to_owned(),
        from: filter.de.trim().to_owned(),
        to: filter.ate.trim().to_owned(),
        vendors: list
            .vendors
            .into_iter()
            .map(|vendor| LateVendorChoice {
                id: vendor.vendor.0,
                chosen: Some(vendor.vendor.0) == chosen,
                name: vendor.name,
            })
            .collect(),
        total_quantity: list
            .lines
            .iter()
            .map(|line| u64::from(line.wait.quantity))
            .sum(),
        total: balance_text(t, total),
        rows,
        changes_dates: changes_dates(session),
        filter: filter.query_string(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/pedidos-atrasados` (item 5).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
) -> Response {
    let (session, late_orders) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notices = filter
        .salva
        .map(|line| {
            ok(state
                .inner
                .i18n
                .get_with("late-orders-date-saved", "line", &line.to_string()))
        })
        .into_iter()
        .collect();
    page(&state, &session, late_orders, &filter, notices).await
}

/// The expected date's form (item 6).
#[derive(Deserialize)]
pub(crate) struct DateForm {
    csrf: String,
    linha: i64,
    versao: i64,
    #[serde(default)]
    data: String,
}

/// `POST /equipe/aquisicao/pedidos-atrasados/data-prevista` (item 6): saves the day typed,
/// or clears it when empty, and comes back to the same list.
pub(crate) async fn change_date(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
    Form(form): Form<DateForm>,
) -> Response {
    let (session, late_orders) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&form.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !changes_dates(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let typed = form.data.trim();
    let delivery_on = if typed.is_empty() {
        None
    } else if let Ok(day) = typed.parse::<Date>() {
        Some(day)
    } else {
        let notices = vec![refused(t.get("late-orders-error-day"))];
        return page(&state, &session, late_orders, &filter, notices).await;
    };
    let command = LateOrderCommand::ChangeDelivery(DeliveryChange {
        line: LineId(form.linha),
        row_version: form.versao,
        delivery_on,
    });
    let actor = session.identity.id;
    let port = Arc::clone(&late_orders);
    let sent = tokio::task::spawn_blocking(move || port.change_late_orders(actor, command)).await;
    match sent {
        Ok(Ok(LateOrderOutput::DeliveryChanged { line, .. })) => Redirect::to(&format!(
            "{PATH}?{}&salva={}#linha-{}",
            filter.query_string(),
            line.0,
            line.0
        ))
        .into_response(),
        Ok(Err(LateOrdersError::Refused(refusal))) => {
            let notices = vec![refused(t.get(refusal.message_key()))];
            page(&state, &session, late_orders, &filter, notices).await
        }
        Ok(Err(LateOrdersError::Busy)) => {
            let notices = vec![refused(t.get("circulation-busy"))];
            page(&state, &session, late_orders, &filter, notices).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
