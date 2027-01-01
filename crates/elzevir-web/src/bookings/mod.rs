// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/agendamentos`: the Items kept for patrons between two days; the bookings
//! of a title, with the form for another; one booking, to change or cancel; and what may be
//! booked (docs/specs/circulation/bookings.md, items 2 and 18 to 20).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::bookings::{
    BookingCommand, BookingFilter, BookingId, BookingLine, BookingOutput, BookingRefused,
    BookingWish,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::hold_reasons::CancellationReasonId;
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::Permission;
use elzevir_domain::booking::BookingRefusal;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    BookingForm, BookingRow, BookingView, I18n, Notice, PatronBookingRow, PatronPick, StaffBooking,
    StaffBookingTitle, StaffBookings,
};
use jiff::ToSpan as _;
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{desk_at, now, ok, pickups, refused};
use crate::patron_sight::{Elsewhere, work_at};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::title_holds::{For, Typed, patron_of, served};
use crate::{AppState, render};

mod bookable;
mod calendar;
mod copies;
pub(crate) mod own;

/// The address of the list.
pub(crate) const PATH: &str = "/equipe/circulacao/agendamentos";

/// How many bookings a page of the list has.
const PER_PAGE: usize = 50;

/// The days ahead the list opens with.
const WEEK: &str = "7";

/// The address of one booking.
pub(crate) fn address(booking: BookingId) -> String {
    format!("{PATH}/{}", booking.0)
}

/// The address of the bookings of a title.
pub(crate) fn title_address(instance: InstanceId) -> String {
    format!("{PATH}/titulo/{}", instance.0)
}

/// The routes of the pages.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(list))
        .route(
            "/equipe/circulacao/agendamentos/{booking}",
            get(show).post(act),
        )
        .route(
            "/equipe/circulacao/agendamentos/titulo/{instance}",
            get(of_title).post(make),
        )
        .merge(bookable::routes())
        .merge(own::routes())
}

/// Whether the operator keeps Items for patrons: the module is on, and the account works at the
/// desk with the permission of the bookings (item 21).
pub(crate) fn manages(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.has_bookings()
        && crate::staff_bar::circulates(state, session)
        && session.identity.can(Permission::ManageBookings)
}

/// Whether the operator says what may be booked (item 2).
pub(crate) fn chooses(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.has_bookings()
        && state.loans.is_some()
        && session.identity.can(Permission::CirculationPolicy)
}

/// The session and the desk, or the answer to give.
fn open(
    state: &AppState,
    headers: &HeaderMap,
    may: fn(&ActiveSession) -> bool,
) -> Result<(ActiveSession, Arc<dyn LoanDesk>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let on = state.modules.has_bookings() && state.patrons.is_some();
    let Some(loans) = state.loans.clone().filter(|_| on) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !may(&session) {
        return Err(Box::new(crate::refusal::lacking(&session, may)));
    }
    Ok((session, loans))
}

fn works(session: &ActiveSession) -> bool {
    session.identity.can(Permission::OperateDesk)
        && session.identity.can(Permission::ManageBookings)
}

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// Why something about the bookings was refused, in words.
pub(crate) fn refusal_text(t: &I18n, refusal: &BookingRefused) -> String {
    let key = refusal.message_key();
    match refusal {
        BookingRefused::Rules(BookingRefusal::Taken {
            free_from: Some(day),
            ..
        }) => t.get_with(key, "date", &shown(t, *day)),
        _ => t.get(key),
    }
}

/// What the address of the list asks for.
#[derive(Default, Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    dias: String,
    #[serde(default)]
    unidade: String,
    #[serde(default)]
    sem: String,
    #[serde(default)]
    pagina: String,
}

impl Params {
    /// The address of another page of the same list.
    fn page(&self, page: usize) -> String {
        let without = if self.sem == "sim" { "&sem=sim" } else { "" };
        format!(
            "{PATH}?dias={}&unidade={}{without}&pagina={page}",
            elzevir_web_templates::url_encode(&self.dias),
            elzevir_web_templates::url_encode(&self.unidade),
        )
    }
}

fn row(t: &I18n, elsewhere: &Elsewhere, line: BookingLine) -> BookingRow {
    let (patron, patron_url) = elsewhere.person(
        line.patron,
        line.patron_name,
        format!("/equipe/leitores/{}", line.patron.0),
    );
    BookingRow {
        url: address(line.booking),
        title: line.title,
        barcode: line.item.map(|(_, barcode)| barcode),
        patron,
        patron_url,
        first: shown(t, line.period.from.date()),
        last: shown(t, line.period.to.date()),
        pickup: line.pickup_name,
    }
}

/// The rows of `lines`, without the names of the patrons the account does not see.
async fn rows(
    state: &AppState,
    session: &ActiveSession,
    lines: Vec<BookingLine>,
) -> Result<Vec<BookingRow>, StatusCode> {
    let patrons = lines.iter().map(|line| line.patron).collect();
    let elsewhere = Elsewhere::among(state, session, patrons).await?;
    let t = &state.inner.i18n;
    Ok(lines
        .into_iter()
        .map(|line| row(t, &elsewhere, line))
        .collect())
}

/// What the last operation left for `page`.
fn said(state: &AppState, headers: &HeaderMap, session: &ActiveSession, page: &str) -> Vec<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    }
}

/// `GET /equipe/circulacao/agendamentos` (item 18).
///
/// Koha: `circ/pendingbookings.pl`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(mut params): Query<Params>,
) -> Response {
    let (session, loans) = match open(&state, &headers, works) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let chosen = match params.unidade.as_str() {
        "todas" => None,
        "" => desk_at(&state, &session, None).await,
        named => named.parse().ok().map(BranchId),
    };
    let at = match work_at(&state, &session, chosen, Permission::ManageBookings).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let today = now(&state).date();
    if !matches!(params.dias.as_str(), "1" | "30" | "todos") {
        WEEK.clone_into(&mut params.dias);
    }
    let days = params.dias.parse::<i64>().ok();
    let filter = BookingFilter {
        by: days.map(|days| today.saturating_add((days - 1).days())),
        pickup: at.branch,
        without_copy: params.sem == "sim",
        ..BookingFilter::default()
    };
    let read = tokio::task::spawn_blocking(move || loans.bookings(&filter)).await;
    let Ok(Ok(found)) = read else {
        return unavailable();
    };
    let total = found.len();
    let pages = total.div_ceil(PER_PAGE).max(1);
    let page = params.pagina.trim().parse().unwrap_or(1).max(1);
    if page > pages {
        return Redirect::to(&params.page(pages)).into_response();
    }
    let lines = found
        .into_iter()
        .skip((page - 1) * PER_PAGE)
        .take(PER_PAGE)
        .collect();
    let rows = match rows(&state, &session, lines).await {
        Ok(rows) => rows,
        Err(status) => return status.into_response(),
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let span = |value: &'static str, key| (value, t.get(key), params.dias == value);
    crate::patron_login::no_store(render(&StaffBookings {
        t,
        notices: said(&state, &headers, &session, PATH),
        bookable_url: chooses(&state, &session).then_some(bookable::PATH),
        spans: vec![
            span("1", "bookings-begin-today"),
            span(WEEK, "bookings-begin-week"),
            span("30", "bookings-begin-month"),
            span("todos", "bookings-begin-any"),
        ],
        every_branch: at.branch.is_none(),
        branches: at.options(codes.branches),
        without_copy: params.sem == "sim",
        total: t.get_numbers(
            "bookings-total",
            &[("count", u64::try_from(total).unwrap_or(u64::MAX))],
        ),
        rows,
        previous_url: (page > 1).then(|| params.page(page - 1)),
        next_url: (page < pages).then(|| params.page(page + 1)),
    }))
}

/// What the page of a title shows besides what it reads.
#[derive(Default)]
struct Answer {
    /// The first day of the calendar; today when it is not said.
    from: Option<Date>,
    status: StatusCode,
    notices: Vec<Notice>,
    typed: Typed,
    picks: Vec<PatronPick>,
}

/// The page of the bookings of `instance` (item 19).
async fn title_page(
    state: &AppState,
    session: &ActiveSession,
    instance: InstanceId,
    answer: Answer,
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = now(state);
    let moment = at.clone();
    let read = tokio::task::spawn_blocking(move || loans.title_bookings(instance, &moment)).await;
    let title = match read {
        Ok(Ok(Some(title))) => title,
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such title").into_response(),
        Ok(Err(_)) | Err(_) => return unavailable(),
    };
    let t = &state.inner.i18n;
    let days = (answer.from, at.date());
    let calendar = calendar::of(t, &title, &title_address(instance), days);
    let rows = match rows(state, session, title.bookings).await {
        Ok(rows) => rows,
        Err(status) => return status.into_response(),
    };
    let typed = answer.typed;
    let copies = copies::rows(t, title.copies, typed.items.first().copied());
    let form = if copies.iter().any(|copy| copy.bookable) {
        let named = typed.pickup.parse().ok().map(BranchId);
        let desk = desk_at(state, session, named).await;
        match pickups(state, desk).await {
            Ok(pickups) => Some(BookingForm {
                first: typed.first,
                last: typed.last,
                today: at.date().to_string(),
                pickups,
                copies: copies.clone(),
            }),
            Err(response) => return response,
        }
    } else {
        None
    };
    let mut response = crate::patron_login::no_store(render(&StaffBookingTitle {
        t,
        csrf: &session.csrf,
        address: title_address(instance),
        list_url: PATH,
        title: title.title,
        record_url: format!("/equipe/acervo/instancia/{}", instance.0),
        notices: answer.notices,
        found_by: typed.patron.clone(),
        patron: typed.patron,
        picks: answer.picks,
        form,
        copies,
        calendar,
        rows,
    }));
    *response.status_mut() = answer.status;
    response
}

/// `GET /equipe/circulacao/agendamentos/titulo/{instance}`; `leitor` fills the patron in.
pub(crate) async fn of_title(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers, works) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let instance = InstanceId(instance);
    let typed = Typed::read(&pairs);
    let picks = match state.patrons.clone().filter(|_| typed.patron.is_empty()) {
        Some(patrons) => served(&session, patrons).await,
        None => Vec::new(),
    };
    let answer = Answer {
        from: field(&pairs, "desde").parse().ok(),
        notices: said(&state, &headers, &session, &title_address(instance)),
        typed,
        picks,
        ..Answer::default()
    };
    title_page(&state, &session, instance, answer).await
}

/// The days, the copy and the branch the form asks for; the Fluent key of what is missing.
fn wish(typed: &Typed) -> Result<BookingWish, &'static str> {
    let (Some((Some(first), Some(last))), Ok(pickup)) = (typed.days(), typed.pickup.parse()) else {
        return Err("booking-error-days-missing");
    };
    Ok(BookingWish {
        item: typed.items.first().copied(),
        first,
        last,
        pickup: BranchId(pickup),
    })
}

/// What a write about bookings came to: what it touched, or the status and the words of why not.
async fn write(
    state: &AppState,
    session: &ActiveSession,
    command: BookingCommand,
) -> Result<BookingOutput, (StatusCode, Vec<Notice>)> {
    let t = &state.inner.i18n;
    let failed = || {
        let busy = vec![refused(t.get("circulation-busy"))];
        (StatusCode::SERVICE_UNAVAILABLE, busy)
    };
    let Some(loans) = state.loans.clone() else {
        return Err(failed());
    };
    let actor = session.identity.id;
    let command = CirculationCommand::Booking(command);
    match tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await {
        Ok(Ok(CirculationOutput::Booking(done))) => Ok(done),
        Ok(Err(CirculationDeskError::Refused(refusal))) => Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::loan_refusals::explained(state, session, &refusal).await,
        )),
        Ok(Ok(_) | Err(_)) | Err(_) => Err(failed()),
    }
}

/// The value of a field of the form.
fn field<'a>(pairs: &'a [(String, String)], wanted: &str) -> &'a str {
    pairs
        .iter()
        .find(|(name, _)| name == wanted)
        .map_or("", |(_, value)| value.trim())
}

/// `POST /equipe/circulacao/agendamentos/titulo/{instance}`: books a copy.
///
/// Koha: `Koha::REST::V1::Bookings::add`.
pub(crate) async fn make(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(instance): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers, works) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, field(&pairs, "csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let instance = InstanceId(instance);
    let typed = Typed::read(&pairs);
    let t = &state.inner.i18n;
    let Some(patrons) = state.patrons.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (actor, asked) = (session.identity.id, Arc::new(typed));
    let typed = Arc::clone(&asked);
    let found = tokio::task::spawn_blocking(move || patron_of(&*patrons, actor, &typed)).await;
    let mut answer = Answer {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        ..Answer::default()
    };
    let patron = match found {
        Ok(Ok(For::One(patron))) => Some(patron),
        Ok(Ok(For::Pick(picks))) => {
            answer.picks = picks;
            answer.notices.push(refused(t.get("title-holds-pick")));
            None
        }
        Ok(Ok(For::Nobody(why))) => {
            answer.notices.push(refused(t.get(why)));
            None
        }
        Ok(Err(_)) | Err(_) => return unavailable(),
    };
    let wanted = wish(&asked);
    if let Err(key) = wanted {
        answer.notices.push(refused(t.get(key)));
    }
    if let (Some(patron), Ok(wish)) = (patron, wanted) {
        let command = BookingCommand::Make {
            patron,
            instance,
            wish,
            at: now(&state),
        };
        match write(&state, &session, command).await {
            Ok(_) => {
                let page = title_address(instance);
                let done = Kept::Notices(vec![ok(t.get("booking-made"))]);
                let to = (page.as_str(), page.as_str());
                return match after_post::see_other(&state, (&headers, &session), to, done) {
                    Ok(response) => response,
                    Err(_) => Redirect::to(&page).into_response(),
                };
            }
            Err((status, notices)) => (answer.status, answer.notices) = (status, notices),
        }
    }
    answer.typed = Arc::into_inner(asked).unwrap_or_default();
    title_page(&state, &session, instance, answer).await
}

/// The page of one booking, under what was just said; `typed` is a change that was refused.
async fn booking_page(
    state: &AppState,
    session: &ActiveSession,
    booking: BookingId,
    (status, mut notices, typed): (StatusCode, Vec<Notice>, Option<Typed>),
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = now(state);
    let moment = at.clone();
    let read = tokio::task::spawn_blocking(move || {
        let only = BookingFilter {
            booking: Some(booking),
            ..BookingFilter::default()
        };
        let Some(line) = loans.bookings(&only)?.pop() else {
            return Ok(None);
        };
        let title = loans.title_bookings(line.instance, &moment)?;
        let reasons = loans.cancellation_reasons()?;
        Ok::<_, CirculationDeskError>(Some((line, title, reasons)))
    });
    let t = &state.inner.i18n;
    let view = match read.await {
        Ok(Ok(Some((line, title, reasons)))) => {
            let typed = typed.unwrap_or_else(|| Typed {
                items: line.asked_item.into_iter().collect(),
                pickup: line.pickup.0.to_string(),
                first: line.period.from.date().to_string(),
                last: line.period.to.date().to_string(),
                ..Typed::default()
            });
            let desk = typed.pickup.parse().ok().map(BranchId);
            let pickups = match pickups(state, desk).await {
                Ok(pickups) => pickups,
                Err(response) => return response,
            };
            let copies = title.map(|title| title.copies).unwrap_or_default();
            let form = BookingForm {
                first: typed.first,
                last: typed.last,
                // A booking that began keeps its first day.
                today: at.date().min(line.period.from.date()).to_string(),
                pickups,
                copies: copies::rows(t, copies, typed.items.first().copied()),
            };
            let (title_url, version) = (title_address(line.instance), line.row_version);
            let row = match rows(state, session, vec![line]).await {
                Ok(mut rows) => rows.pop(),
                Err(status) => return status.into_response(),
            };
            row.map(|row| BookingView {
                row,
                title_url,
                version,
                form,
                reasons: reasons
                    .into_iter()
                    .map(|reason| (reason.id.0, reason.name))
                    .collect(),
            })
        }
        Ok(Ok(None)) => {
            if !notices.iter().any(|notice| notice.refused) {
                notices.push(refused(t.get("booking-error-not-open")));
            }
            None
        }
        Ok(Err(_)) | Err(_) => return unavailable(),
    };
    let mut response = crate::patron_login::no_store(render(&StaffBooking {
        t,
        csrf: &session.csrf,
        address: address(booking),
        list_url: PATH,
        notices,
        booking: view,
    }));
    *response.status_mut() = status;
    response
}

/// `GET /equipe/circulacao/agendamentos/{booking}`.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(booking): Path<i64>,
) -> Response {
    let (session, _) = match open(&state, &headers, works) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let booking = BookingId(booking);
    let notices = said(&state, &headers, &session, &address(booking));
    booking_page(&state, &session, booking, (StatusCode::OK, notices, None)).await
}

/// `POST /equipe/circulacao/agendamentos/{booking}`: changes or cancels it (item 10).
///
/// Koha: `Koha::REST::V1::Bookings::update` and `Koha::Booking::cancel`.
pub(crate) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(booking): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers, works) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, field(&pairs, "csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let booking = BookingId(booking);
    let (t, at) = (&state.inner.i18n, now(&state));
    let mut typed = None;
    let page = address(booking);
    let (command, done, page) = match field(&pairs, "op") {
        "alterar" => {
            let asked = Typed::read(&pairs);
            let (wish, version) = (wish(&asked), field(&pairs, "versao").parse());
            let (Ok(wish), Ok(row_version)) = (wish, version) else {
                let why = vec![refused(t.get("booking-error-days-missing"))];
                let answer = (StatusCode::UNPROCESSABLE_ENTITY, why, Some(asked));
                return booking_page(&state, &session, booking, answer).await;
            };
            typed = Some(asked);
            let command = BookingCommand::Change {
                booking,
                row_version,
                wish,
                at,
            };
            (command, "booking-changed", page.as_str())
        }
        "cancelar" => {
            let reason = field(&pairs, "motivo");
            let reason = reason.parse().ok().map(CancellationReasonId);
            let command = BookingCommand::Cancel {
                booking,
                reason,
                at,
            };
            (command, "booking-cancelled", PATH)
        }
        _ => return (StatusCode::BAD_REQUEST, "unknown act").into_response(),
    };
    match write(&state, &session, command).await {
        Ok(_) => {
            let done = Kept::Notices(vec![ok(t.get(done))]);
            match after_post::see_other(&state, (&headers, &session), (page, page), done) {
                Ok(response) => response,
                Err(_) => Redirect::to(page).into_response(),
            }
        }
        Err((status, notices)) => {
            booking_page(&state, &session, booking, (status, notices, typed)).await
        }
    }
}

/// The open bookings of `patron`, for their record (item 20). Nothing without the module: it
/// stops nothing then, and its page does not answer.
pub(crate) async fn patron_rows(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
) -> Result<Vec<PatronBookingRow>, Response> {
    let on = state.modules.has_bookings();
    let Some(loans) = state.loans.clone().filter(|_| on) else {
        return Ok(Vec::new());
    };
    let only = BookingFilter {
        patron: Some(patron),
        ..BookingFilter::default()
    };
    let read = tokio::task::spawn_blocking(move || loans.bookings(&only)).await;
    let Ok(Ok(lines)) = read else {
        return Err(unavailable());
    };
    let (t, manages) = (&state.inner.i18n, manages(state, session));
    Ok(lines
        .into_iter()
        .map(|line| PatronBookingRow {
            url: manages.then(|| address(line.booking)),
            title: line.title,
            barcode: line.item.map(|(_, barcode)| barcode),
            days: days_text(t, (line.period.from.date(), line.period.to.date())),
            pickup: line.pickup_name,
        })
        .collect())
}

/// The days of an open booking, for the lines of the record of the patron.
fn days_text(t: &I18n, (first, last): (Date, Date)) -> String {
    t.get_texts(
        "booking-days",
        &[("first", &shown(t, first)), ("last", &shown(t, last))],
    )
}
