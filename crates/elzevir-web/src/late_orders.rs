// SPDX-License-Identifier: GPL-3.0-or-later
//! The late orders page (docs/specs/acquisitions/late-orders.md, items 5 to 8): the lines
//! of closed baskets still waiting for copies, filtered by delay, expected window and
//! vendor, with the expected date's field for staff who may manage the basket, and the
//! ticked lines exported as CSV.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::late_orders::{
    ClaimRecorded, DeliveryChange, LateList, LateOrderCommand, LateOrderOutput, LateOrderRefusal,
    LateOrders, LateOrdersError, LateQuery, OrderClaim, WaitingLine, prepare_claim,
};
use elzevir_app::order_lines::LineId;
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::late_order::{Delay, Window};
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_domain::notice_text::NoticeTextKind;
use elzevir_web_templates::{
    BasketFact, I18n, LateOrderRow, LateVendorChoice, Notice, StaffLateOrders,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::basket_page;
use crate::budgets::{amount_text, balance_text};
use crate::circulation::{ok, refused};
use crate::inventory::cell;
use crate::patrons::{shown, today};
use crate::print_notices::built_in_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PATH: &str = "/equipe/aquisicao/pedidos-atrasados";

/// Where the expected date's form is sent.
const DATE_PATH: &str = "/equipe/aquisicao/pedidos-atrasados/data-prevista";

/// Where the ticked lines are sent to be claimed.
const CLAIM_PATH: &str = "/equipe/aquisicao/pedidos-atrasados/reclamar";

/// Where the ticked lines are sent for the CSV export.
const CSV_PATH: &str = "/equipe/aquisicao/pedidos-atrasados/csv";

/// The page's routes.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(show))
        .route(DATE_PATH, post(change_date))
        .route(CSV_PATH, post(export))
        .route(CLAIM_PATH, post(claim))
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
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::ReceiveOrders,
        ])));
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
    /// Whether the chosen vendor's lines start ticked.
    #[serde(default)]
    todas: Option<String>,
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

/// The basket's closing day with the days since, as the page and the export say it.
fn closed_text(t: &I18n, line: &WaitingLine, today: Date) -> String {
    line.wait.closed_on.map_or_else(String::new, |closed_on| {
        let days = line.wait.days_since_closed(today).unwrap_or(0).to_string();
        t.get_texts(
            "late-orders-closed-days",
            &[("day", &shown(t, closed_on)), ("days", &days)],
        )
    })
}

/// The copies still to receive and their retail cost (Koha: `rrp` times
/// `quantity - quantityreceived`).
fn still_to_come(line: &WaitingLine) -> (u32, Balance) {
    let remaining = line.wait.quantity.saturating_sub(line.wait.received);
    let cost = Balance::from_millionths(
        i128::from(line.details.retail.millionths()) * i128::from(remaining),
    );
    (remaining, cost)
}

/// The record's title, or what the page says of a deleted record.
fn title_text(t: &I18n, line: &WaitingLine) -> String {
    line.title
        .clone()
        .unwrap_or_else(|| t.get("late-orders-no-record"))
}

/// The basket's name and number.
fn basket_text(t: &I18n, line: &WaitingLine) -> String {
    t.get_texts(
        "late-orders-basket-text",
        &[
            ("name", &line.basket_name),
            ("number", &line.basket.0.to_string()),
        ],
    )
}

/// The page's row for `line` (Koha: `acqui/lateorders.tt`).
fn row(t: &I18n, line: &WaitingLine, today: Date, ticked: bool) -> LateOrderRow {
    let details = &line.details;
    let expected = line.expected_on();
    let (remaining, subtotal) = still_to_come(line);
    let published = [details.publisher.as_deref(), details.published.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    LateOrderRow {
        line: line.line.0,
        ticked,
        row_version: line.row_version,
        closed: closed_text(t, line, today),
        expected: expected.map(|day| shown(t, day)).unwrap_or_default(),
        expected_value: field_day(expected),
        vendor: line.vendor_name.clone(),
        title: title_text(t, line),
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
        basket: basket_text(t, line),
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
    (mut notices, ticked): (Vec<Notice>, &[LineId]),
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
    let all_ticked = chosen.is_some() && filter.todas.is_some();
    let rows: Vec<LateOrderRow> = list
        .lines
        .iter()
        .map(|line| row(t, line, today, all_ticked || ticked.contains(&line.line)))
        .collect();
    let total = list
        .lines
        .iter()
        .fold(Balance::ZERO, |sum, line| sum + still_to_come(line).1);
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
        tick_all: chosen.map(|_| format!("{PATH}?{}&todas=1", filter.query_string())),
        can_claim: state.order_mail.is_some() && state.vendors.is_some(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The list's rows as it opens, with no filter, for the Acquisitions hub page (interface
/// §22 item 19). `None` when they cannot be read.
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    let late_orders = state.late_orders.clone()?;
    let query = Filter::default().query(today(state)).ok()?;
    let read = tokio::task::spawn_blocking(move || late_orders.late_lines(&query));
    let list = read.await.ok()?.ok()?;
    u64::try_from(list.lines.len()).ok()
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
    page(&state, &session, late_orders, &filter, (notices, &[])).await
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
        return page(&state, &session, late_orders, &filter, (notices, &[])).await;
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
            page(&state, &session, late_orders, &filter, (notices, &[])).await
        }
        Ok(Err(LateOrdersError::Busy)) => {
            let notices = vec![refused(t.get("circulation-busy"))];
            page(&state, &session, late_orders, &filter, (notices, &[])).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The CSV export's headings, as Koha's default columns (`csv/lateorders.tt`, item 7).
const CSV_HEADINGS: [&str; 11] = [
    "late-orders-csv-closed",
    "late-orders-csv-expected",
    "late-orders-csv-vendor",
    "late-orders-csv-information",
    "late-orders-csv-cost",
    "late-orders-csv-basket",
    "late-orders-csv-claims",
    "late-orders-csv-claimed",
    "late-orders-csv-note",
    "late-orders-csv-vendor-note",
    "late-orders-csv-isbn",
];

/// The record as Koha's export writes it: the title, then the author and the publisher
/// when known.
fn information_text(t: &I18n, line: &WaitingLine) -> String {
    let details = &line.details;
    let mut parts = vec![title_text(t, line)];
    if let Some(author) = &details.author {
        parts.push(t.get_with("late-orders-csv-author", "author", author));
    }
    if let Some(publisher) = &details.publisher {
        parts.push(t.get_with("late-orders-csv-publisher", "publisher", publisher));
    }
    parts.join(" ")
}

/// One line of the export.
fn csv_line(t: &I18n, line: &WaitingLine, today: Date) -> [String; 11] {
    let details = &line.details;
    let (remaining, subtotal) = still_to_come(line);
    [
        closed_text(t, line, today),
        line.expected_on()
            .map(|day| shown(t, day))
            .unwrap_or_default(),
        t.get_texts(
            "late-orders-csv-vendor-text",
            &[
                ("name", &line.vendor_name),
                ("number", &line.vendor.0.to_string()),
            ],
        ),
        information_text(t, line),
        t.get_texts(
            "late-orders-csv-cost-text",
            &[
                ("price", &amount_text(t, details.retail)),
                ("copies", &remaining.to_string()),
                ("total", &balance_text(t, subtotal)),
                ("fund", &details.fund),
            ],
        ),
        basket_text(t, line),
        line.claims.len().to_string(),
        line.claims
            .last()
            .map(|day| shown(t, *day))
            .unwrap_or_default(),
        details.note.clone(),
        details.vendor_note.clone(),
        details.isbn.clone().unwrap_or_default(),
    ]
}

/// The export of `lines` as `late-orders.csv`: the headings, one row per line, and a last
/// row with the number of lines (item 7).
///
/// Koha: `acqui/lateorders-export.pl` with `csv/lateorders.tt`
fn csv(t: &I18n, lines: &[WaitingLine], today: Date) -> Response {
    let joined = |cells: &[String]| {
        cells
            .iter()
            .map(|value| cell(value))
            .collect::<Vec<_>>()
            .join(",")
    };
    let headings: Vec<String> = CSV_HEADINGS.iter().map(|key| t.get(key)).collect();
    let mut body = format!("{}\r\n", joined(&headings));
    for line in lines {
        body.push_str(&joined(&csv_line(t, line, today)));
        body.push_str("\r\n");
    }
    let count = [
        String::new(),
        String::new(),
        t.get("late-orders-csv-count"),
        lines.len().to_string(),
    ];
    body.push_str(&joined(&count));
    body.push_str("\r\n");
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"late-orders.csv\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// `POST /equipe/aquisicao/pedidos-atrasados/csv` (item 7): the ticked lines that still
/// wait for copies, in the page's order; none ticked is refused on the page.
pub(crate) async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, late_orders) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(ticked) = ticked_lines(&session, pairs) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let t = &state.inner.i18n;
    if ticked.is_empty() {
        let notices = vec![refused(t.get("late-orders-error-none-ticked"))];
        return page(&state, &session, late_orders, &filter, (notices, &[])).await;
    }
    let read = tokio::task::spawn_blocking(move || late_orders.waiting_lines()).await;
    let Ok(Ok(waiting)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut by_line: BTreeMap<LineId, WaitingLine> =
        waiting.into_iter().map(|line| (line.line, line)).collect();
    let lines: Vec<WaitingLine> = ticked
        .iter()
        .filter_map(|line| by_line.remove(line))
        .collect();
    csv(t, &lines, today(&state))
}

/// The ticked lines of a posted form, in their order; `None` when the form's token is not
/// the session's.
fn ticked_lines(session: &ActiveSession, pairs: Vec<(String, String)>) -> Option<Vec<LineId>> {
    let mut token = String::new();
    let mut ticked: Vec<LineId> = Vec::new();
    for (name, value) in pairs {
        match name.as_str() {
            "csrf" => token = value,
            "linha" => ticked.extend(value.trim().parse().ok().map(LineId)),
            _ => {}
        }
    }
    tokens_match(&token, &session.csrf).then_some(ticked)
}

/// One line of the claim's e-mail: title, ISBN, basket, closing day, copies ordered and
/// still to come, and the list price in the line's currency (item 12; Koha's `ACQCLAIM`
/// `<order>` loop).
fn claim_line(t: &I18n, line: &WaitingLine) -> String {
    let details = &line.details;
    let price = amount_text(t, details.list_price);
    let price = match &details.currency {
        Some(currency) => t.get_texts(
            "notice-order-claim-price",
            &[("price", &price), ("currency", currency)],
        ),
        None => price,
    };
    let closed = line
        .wait
        .closed_on
        .map(|day| shown(t, day))
        .unwrap_or_default();
    let remaining = line
        .wait
        .quantity
        .saturating_sub(line.wait.received)
        .to_string();
    let quantity = line.wait.quantity.to_string();
    let title = title_text(t, line);
    let mut values = vec![
        ("title", title.as_str()),
        ("basket", line.basket_name.as_str()),
        ("closed", closed.as_str()),
        ("remaining", remaining.as_str()),
        ("quantity", quantity.as_str()),
        ("price", price.as_str()),
    ];
    match &details.isbn {
        Some(isbn) => {
            values.push(("isbn", isbn.as_str()));
            t.get_texts("notice-order-claim-line-isbn", &values)
        }
        None => t.get_texts("notice-order-claim-line", &values),
    }
}

/// What a claim read before it is written: every waiting line, the library's text and the
/// vendor of the first line ticked (Koha: the vendor of the first order).
struct ClaimRead {
    waiting: Vec<WaitingLine>,
    text: Option<elzevir_domain::notice_text::NoticeText>,
    vendor: Option<elzevir_app::vendors::StoredVendor>,
}

async fn claim_read(
    late_orders: Arc<dyn LateOrders>,
    vendors: Arc<dyn elzevir_app::vendors::Vendors>,
    first: LineId,
) -> Option<ClaimRead> {
    tokio::task::spawn_blocking(move || {
        let waiting = late_orders.waiting_lines().ok()?;
        let text = late_orders.claim_text().ok()?;
        let vendor = match waiting.iter().find(|line| line.line == first) {
            Some(line) => vendors.vendor(line.vendor).ok()?,
            None => None,
        };
        Some(ClaimRead {
            waiting,
            text,
            vendor,
        })
    })
    .await
    .ok()
    .flatten()
}

/// What the page says after a claim was recorded: to whom it went, how many lines got a
/// claim, and which were no longer waiting (item 14).
fn claimed_notices(t: &I18n, to: &str, recorded: &ClaimRecorded) -> Vec<Notice> {
    let mut notices = vec![ok(t.get_texts(
        "late-orders-claimed-to",
        &[("count", &recorded.claimed.len().to_string()), ("to", to)],
    ))];
    if !recorded.kept.is_empty() {
        let kept: Vec<String> = recorded
            .kept
            .iter()
            .map(|line| line.0.to_string())
            .collect();
        notices.push(refused(t.get_with(
            "late-orders-claim-kept",
            "lines",
            &kept.join(", "),
        )));
    }
    notices
}

/// `POST /equipe/aquisicao/pedidos-atrasados/reclamar` (items 10 to 14): e-mails the claim
/// of the ticked lines to their vendor at once, then records one claim per line that still
/// waits; nothing is recorded unless the e-mail went, and a refusal keeps the ticks.
pub(crate) async fn claim(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filter): Query<Filter>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, late_orders) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(ticked) = ticked_lines(&session, pairs) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let (Some(mail), Some(vendors)) = (state.order_mail.clone(), state.vendors.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let t = &state.inner.i18n;
    let port = Arc::clone(&late_orders);
    let refusal = |refusal: LateOrderRefusal| {
        let notices = vec![refused(t.get(refusal.message_key()))];
        page(
            &state,
            &session,
            Arc::clone(&port),
            &filter,
            (notices, &ticked),
        )
    };
    let Some(&first) = ticked.first() else {
        return refusal(LateOrderRefusal::Empty).await;
    };
    let Some(read) = claim_read(Arc::clone(&late_orders), vendors, first).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(vendor) = read.vendor else {
        return refusal(LateOrderRefusal::UnknownLine(first)).await;
    };
    let prepared = match prepare_claim(&vendor, &ticked, &read.waiting) {
        Ok(prepared) => prepared,
        Err(refused) => return refusal(refused).await,
    };
    let text = read
        .text
        .unwrap_or_else(|| built_in_text(state.library_texts(), NoticeTextKind::OrderClaim));
    let written: Vec<String> = prepared
        .lines
        .iter()
        .map(|line| claim_line(state.library_texts(), line))
        .collect();
    let message = prepared.message(&text, &written);
    let to = message.to.email.clone();
    let sent = tokio::task::spawn_blocking(move || mail.send_order(&message)).await;
    if !matches!(sent, Ok(Ok(()))) {
        let notices = vec![refused(t.get("late-orders-claim-mail-failed"))];
        return page(&state, &session, late_orders, &filter, (notices, &ticked)).await;
    }
    let command = LateOrderCommand::Claim(OrderClaim {
        vendor: vendor.id,
        lines: ticked.clone(),
        today: today(&state),
    });
    let actor = session.identity.id;
    let writer = Arc::clone(&late_orders);
    let recorded =
        tokio::task::spawn_blocking(move || writer.change_late_orders(actor, command)).await;
    let notices = match recorded {
        Ok(Ok(LateOrderOutput::Claimed(recorded))) => claimed_notices(t, &to, &recorded),
        // The e-mail went: the page says it was not recorded rather than sending again.
        _ => vec![refused(t.get("late-orders-claim-unrecorded"))],
    };
    page(&state, &session, late_orders, &filter, (notices, &[])).await
}

/// The claims of a stored line as its page shows them: how many and their days, nothing
/// without claims or when they cannot be read (item 14).
pub(crate) async fn claim_facts(state: &AppState, line: Option<LineId>) -> Vec<BasketFact> {
    let (Some(late_orders), Some(line)) = (state.late_orders.clone(), line) else {
        return Vec::new();
    };
    let read = tokio::task::spawn_blocking(move || late_orders.claims_of(line)).await;
    // The claims add to the line's page; a failed read leaves them out rather than the page.
    let Ok(Ok(days)) = read else {
        return Vec::new();
    };
    if days.is_empty() {
        return Vec::new();
    }
    let t = &state.inner.i18n;
    let shown_days: Vec<String> = days.iter().map(|day| shown(t, *day)).collect();
    vec![BasketFact {
        label: t.get("late-orders-line-claims"),
        value: t.get_texts(
            "late-orders-line-claims-value",
            &[
                ("count", &days.len().to_string()),
                ("days", &shown_days.join(", ")),
            ],
        ),
    }]
}
