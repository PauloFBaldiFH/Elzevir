// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/cursos`: the courses, their periods, and the Items set aside for each
//! (docs/specs/circulation/course-reserves.md, items 19 to 22).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::courses::{
    COURSES_PAGE_SIZE, Course, CourseDesk, CourseError, CourseId, CourseRefusal, Offering,
};
use elzevir_app::staff::Permission;
use elzevir_domain::course_rule::OfferingId;
use elzevir_web_templates::{CourseRow, CoursesPage, EndingPeriod, I18n, Notice, url_encode};
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::patron_trail::TrailQuery;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod back;
mod copies;
mod course;
mod items;
mod list;
mod period;
pub(crate) mod portal;
mod words;

pub(crate) use back::opening_count as to_put_back_count;
pub(crate) use words::{at_the_desk, days, held as lasting, logged, of_item};

/// The list of courses; the others are under it.
pub(crate) const PATH: &str = "/equipe/circulacao/cursos";
/// The permissions that open the pages, any of them (item 20).
const OPEN: [Permission; 3] = [
    Permission::CourseReserves,
    Permission::CourseItemsAdd,
    Permission::CourseItemsRemove,
];

type Port = Arc<dyn CourseDesk>;

/// What a History is of.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Logged {
    /// A course.
    Course(CourseId),
    /// One of its periods.
    Offering(OfferingId),
}

/// The addresses of the courses.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(all))
        .route(
            "/equipe/circulacao/cursos/novo",
            get(course::new).post(course::add),
        )
        .route(
            "/equipe/circulacao/cursos/devolver",
            get(back::show).post(back::act),
        )
        .route(
            "/equipe/circulacao/cursos/{course}",
            get(course::show).post(course::change),
        )
        .route(
            "/equipe/circulacao/cursos/{course}/historico",
            get(of_course),
        )
        .route(
            "/equipe/circulacao/cursos/{course}/ofertas/nova",
            get(period::new).post(period::add),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}",
            get(items::show).post(items::act),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}/editar",
            get(period::edit).post(period::change),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}/copiar",
            get(period::copying).post(period::copy),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}/vagas",
            get(copies::show),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}/historico",
            get(of_offering),
        )
        .route(
            "/equipe/circulacao/cursos/ofertas/{offering}/lista",
            get(list::show).post(list::act),
        )
        .route(
            "/equipe/circulacao/cursos/registro/{instance}",
            get(list::join).post(list::joined),
        )
}

/// Whether the operator opens the pages of the courses.
pub(crate) fn opens(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.courses().is_some() && OPEN.iter().any(|one| session.identity.can(*one))
}

/// Whether the operator keeps the courses and their periods.
pub(crate) fn keeps(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.courses().is_some() && session.identity.can(Permission::CourseReserves)
}

/// The page of a course.
fn course_address(course: CourseId) -> String {
    format!("{PATH}/{}", course.0)
}

/// The page of a period.
fn offering_address(offering: OfferingId) -> String {
    format!("{PATH}/ofertas/{}", offering.0)
}

/// The reading list of a period.
fn list_address(offering: OfferingId) -> String {
    format!("{}/lista", offering_address(offering))
}

/// The session and the courses, for who opens the pages or, with `needed`, has that
/// permission; else the answer to who has not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    needed: Option<Permission>,
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.courses().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let allowed = match needed {
        Some(needed) => session.identity.can(needed),
        None => OPEN.iter().any(|one| session.identity.can(*one)),
    };
    if allowed {
        Ok((session, port))
    } else {
        let lacking = needed.map_or_else(|| OPEN.to_vec(), |needed| vec![needed]);
        Err(Box::new(crate::refusal::lacks(&lacking)))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn CourseDesk) -> Result<T, CourseError> + Send + 'static,
) -> Result<T, CourseError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(CourseError::Unavailable(error.to_string())))
}

/// What was read, or the answer when it is not there or could not be read.
fn there<T>(read: Result<Option<T>, CourseError>) -> Result<T, Box<Response>> {
    match read {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error, &OPEN))),
    }
}

/// The answer to what the person did not get wrong.
fn failed(error: &CourseError, needed: &[Permission]) -> Response {
    match error {
        CourseError::Denied => crate::refusal::lacks(needed),
        CourseError::Refused(_) | CourseError::Busy | CourseError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Whether `refusal` says that what the page is about is gone.
const fn is_gone(refusal: &CourseRefusal) -> bool {
    matches!(
        refusal,
        CourseRefusal::UnknownCourse | CourseRefusal::UnknownOffering
    )
}

/// What the last operation left for `page`.
fn notice(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Leaves `said` for the page at `address` and goes there.
fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Notice,
) -> Response {
    let page = address.split_once('?').map_or(address, |(page, _)| page);
    let kept = Kept::Notices(vec![said]);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    after_post::see_other(state, (headers, session), (page, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

/// A page rendered, with the status of a refusal when its form came back.
fn answered(page: &impl askama::Template, refused: bool) -> Response {
    let mut response = render(page);
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

pub(crate) fn counted(t: &I18n, key: &str, count: usize) -> String {
    t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))])
}

/// The addresses of the page before and of the one after, of `total` rows, `size` to a page.
pub(crate) fn around(
    (page, size, total): (usize, usize, usize),
    at: impl Fn(usize) -> String,
) -> (Option<String>, Option<String>) {
    (
        (page > 1).then(|| at(page - 1)),
        (page.saturating_mul(size) < total).then(|| at(page + 1)),
    )
}

/// What the address of the list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Asked {
    q: String,
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/cursos`.
async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let today = crate::patrons::today(&state);
    let page = asked.pagina.unwrap_or(1).max(1);
    let words: String = asked.q.trim().chars().take(200).collect();
    let (query, offset) = (words.clone(), (page - 1).saturating_mul(COURSES_PAGE_SIZE));
    // The search and the pages after the first are about the courses found.
    let begins = words.is_empty() && page == 1;
    let read = with(&port, move |port| {
        let ending = if begins {
            port.ending(today)?
        } else {
            Vec::new()
        };
        Ok((port.courses(&query, today, offset)?, ending))
    });
    let (read, ending) = match read.await {
        Ok(read) => read,
        Err(error) => return failed(&error, &OPEN),
    };
    let t = &state.inner.i18n;
    let (previous, next) = around((page, COURSES_PAGE_SIZE, read.total), |page| {
        format!("{PATH}?q={}&pagina={page}", url_encode(&words))
    });
    render(&CoursesPage {
        t,
        notice: notice(&state, &headers, &session, PATH),
        total: counted(t, "courses-total", read.total),
        rows: read.courses.iter().map(|one| row(t, one, today)).collect(),
        ending: ending.iter().map(|one| ending_row(t, one)).collect(),
        keeps: keeps(&state, &session),
        asked: words,
        previous,
        next,
    })
}

fn ending_row(t: &I18n, (course, offering): &(String, Offering)) -> EndingPeriod {
    let last = offering.details.last;
    EndingPeriod {
        href: offering_address(offering.id),
        name: format!("{course} · {}", words::period(t, &offering.details)),
        last: last.map_or_else(String::new, |last| crate::patrons::shown(t, last)),
        items: t.get_numbers("courses-items-total", &[("count", offering.items)]),
    }
}

/// How many periods are said to be ending, for the hub.
pub(crate) async fn ending_count(state: &AppState) -> Option<u64> {
    let today = crate::patrons::today(state);
    let read = with(state.modules.courses()?, move |port| port.ending(today));
    u64::try_from(read.await.ok()?.len()).ok()
}

fn row(t: &I18n, course: &Course, today: Date) -> CourseRow {
    // The period of the day, or else the latest.
    let shown = course
        .offerings
        .iter()
        .find(|one| one.holds_on(today))
        .or(course.offerings.first());
    CourseRow {
        href: course_address(course.id),
        title: course.details.title(),
        department: course.details.department.clone(),
        period: shown.map_or_else(
            || t.get("courses-no-period"),
            |one| {
                t.get_texts(
                    "courses-period-line",
                    &[
                        ("period", &words::period(t, &one.details)),
                        ("state", &words::state(t, one, today)),
                    ],
                )
            },
        ),
        instructors: shown.map_or_else(String::new, |one| one.details.instructors.join(", ")),
    }
}

/// `GET /equipe/circulacao/cursos/{course}/historico`.
async fn of_course(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let of = Logged::Course(CourseId(number));
    crate::entity_trail::of_courses(&state, &headers, of, &query).await
}

/// `GET /equipe/circulacao/cursos/ofertas/{offering}/historico`.
async fn of_offering(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let of = Logged::Offering(OfferingId(number));
    crate::entity_trail::of_courses(&state, &headers, of, &query).await
}
