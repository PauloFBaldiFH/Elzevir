// SPDX-License-Identifier: GPL-3.0-or-later
//! One course: what it is called, and its periods
//! (docs/specs/circulation/course-reserves.md, items 11, 18 and 21).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::courses::{
    Course, CourseCommand, CourseDetails, CourseError, CourseId, CourseOutput,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{CoursePage, CourseTyped, Notice, OfferingRow};
use serde::Deserialize;

use super::words::{days, period, said, state as state_text};
use super::{
    PATH, Port, answered, counted, course_address, failed, go, is_gone, keeps, notice,
    offering_address, opened, there, with,
};
use crate::AppState;
use crate::circulation::ok;
use crate::security::tokens_match;
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::CourseReserves;

/// `GET /equipe/circulacao/cursos/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers, Some(NEEDED)) {
        Ok((session, port)) => page(&state, &session, &port, None, (None, None)).await,
        Err(response) => *response,
    }
}

/// `GET /equipe/circulacao/cursos/{course}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, None) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = CourseId(number);
    let course = match there(with(&port, move |port| port.course(id)).await) {
        Ok(course) => course,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, &course_address(id));
    page(&state, &session, &port, Some(course), (notice, None)).await
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: &Port,
    course: Option<Course>,
    (notice, typed): (Option<Notice>, Option<CourseTyped>),
) -> Response {
    // Without them the field proposes nothing, and still takes what is typed.
    let words = with(port, |port| port.course_words()).await;
    let t = &state.inner.i18n;
    let today = crate::patrons::today(state);
    let warns = typed.is_some();
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let details = course
        .as_ref()
        .map_or_else(CourseDetails::default, |course| course.details.clone());
    let offerings: Vec<OfferingRow> = course
        .iter()
        .flat_map(|course| &course.offerings)
        .map(|one| OfferingRow {
            href: offering_address(one.id),
            name: period(t, &one.details),
            days: days(t, one.details.first, one.details.last),
            state: state_text(t, one, today),
            instructors: one.details.instructors.join(", "),
            items: one.items,
        })
        .collect();
    let page = CoursePage {
        t,
        csrf: &session.csrf,
        url: course.as_ref().map_or_else(
            || format!("{PATH}/novo"),
            |course| course_address(course.id),
        ),
        notice,
        title: course.as_ref().map(|course| course.details.title()),
        department: details.department.clone(),
        row_version: course.as_ref().map_or(0, |course| course.row_version),
        total: counted(t, "courses-periods-total", offerings.len()),
        offerings,
        keeps: keeps(state, session),
        typed: typed.unwrap_or(CourseTyped {
            department: details.department,
            number: details.number,
            name: details.name,
        }),
        departments: words.map(|words| words.departments).unwrap_or_default(),
        warns,
    };
    answered(&page, refused)
}

/// What a person sent.
#[derive(Debug, Deserialize)]
pub(super) struct Typed {
    csrf: String,
    /// `salvar` or `excluir`.
    acao: String,
    #[serde(default)]
    versao: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    numero: String,
    #[serde(default)]
    departamento: String,
}

impl Typed {
    fn details(&self) -> CourseDetails {
        CourseDetails {
            department: self.departamento.clone(),
            number: self.numero.clone(),
            name: self.nome.clone(),
        }
    }

    fn kept(self) -> CourseTyped {
        CourseTyped {
            department: self.departamento,
            number: self.numero,
            name: self.nome,
        }
    }
}

/// `POST /equipe/circulacao/cursos/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    sent(&state, &headers, None, typed).await
}

/// `POST /equipe/circulacao/cursos/{course}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    sent(&state, &headers, Some(CourseId(number)), typed).await
}

async fn sent(
    state: &AppState,
    headers: &HeaderMap,
    course: Option<CourseId>,
    typed: Typed,
) -> Response {
    let (session, port) = match opened(state, headers, Some(NEEDED)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row_version = typed.versao;
    let (command, done) = match (typed.acao.as_str(), course) {
        ("salvar", None) => (CourseCommand::AddCourse(typed.details()), "courses-added"),
        ("salvar", Some(course)) => (
            CourseCommand::ChangeCourse {
                course,
                row_version,
                details: typed.details(),
            },
            "courses-saved",
        ),
        ("excluir", Some(course)) => (
            CourseCommand::DeleteCourse {
                course,
                row_version,
            },
            "courses-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, CourseCommand::DeleteCourse { .. });
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    match with(&port, move |port| port.change_course(actor, command)).await {
        Ok(CourseOutput::Course(course)) if !deletes => go(
            state,
            (headers, &session),
            &course_address(course),
            ok(t.get(done)),
        ),
        Ok(_) => go(state, (headers, &session), PATH, ok(t.get(done))),
        Err(CourseError::Refused(refusal)) => {
            let notice = said(t, &refusal);
            if is_gone(&refusal) {
                return go(state, (headers, &session), PATH, notice);
            }
            // Read again, with the version of now: somebody may have changed it meanwhile.
            let kept = match course {
                None => None,
                Some(id) => match there(with(&port, move |port| port.course(id)).await) {
                    Ok(kept) => Some(kept),
                    Err(response) => return *response,
                },
            };
            let typed = (!deletes).then(|| typed.kept());
            page(state, &session, &port, kept, (Some(notice), typed)).await
        }
        Err(error) => failed(&error, &[NEEDED]),
    }
}
