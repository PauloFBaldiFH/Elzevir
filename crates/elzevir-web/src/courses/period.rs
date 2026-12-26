// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a period of a course (docs/specs/circulation/course-reserves.md, items 12 to
//! 14, 17 and 18).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::courses::{
    CourseCommand, CourseError, CourseId, CourseOutput, Offering, OfferingDetails,
};
use elzevir_app::staff::Permission;
use elzevir_domain::course_rule::OfferingId;
use elzevir_web_templates::{Notice, OfferingFormPage, OfferingTyped};
use serde::Deserialize;

use super::words::{period, said};
use super::{
    PATH, Port, answered, course_address, failed, go, is_gone, offering_address, opened, there,
    with,
};
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::CourseReserves;

/// What the form is about: a new period of a course, or one there is.
#[derive(Debug, Clone, Copy)]
enum About {
    New(CourseId),
    Kept(OfferingId),
}

/// `GET /equipe/circulacao/cursos/{course}/ofertas/nova`.
pub(super) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    show(&state, &headers, About::New(CourseId(number))).await
}

/// `GET /equipe/circulacao/cursos/ofertas/{offering}/editar`.
pub(super) async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    show(&state, &headers, About::Kept(OfferingId(number))).await
}

async fn show(state: &AppState, headers: &HeaderMap, about: About) -> Response {
    match opened(state, headers, Some(NEEDED)) {
        Ok((session, port)) => page(state, &session, &port, about, None).await,
        Err(response) => *response,
    }
}

fn typed_of(offering: &Offering) -> OfferingTyped {
    let details = &offering.details;
    OfferingTyped {
        term: details.term.clone(),
        class: details.class.clone(),
        first: details.first.to_string(),
        last: details
            .last
            .map(|last| last.to_string())
            .unwrap_or_default(),
        places: details.places.map(|n| n.to_string()).unwrap_or_default(),
        instructors: details.instructors.join("\n"),
        staff_note: details.staff_note.clone(),
        public_note: details.public_note.clone(),
        is_off: !details.is_on,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: &Port,
    about: About,
    refusal: Option<(Notice, Option<OfferingTyped>)>,
) -> Response {
    let read = with(port, move |port| {
        let kept = match about {
            About::New(_) => None,
            About::Kept(offering) => port.offering(offering)?,
        };
        let course = match (about, &kept) {
            (About::New(course), _) => Some(course),
            (About::Kept(_), kept) => kept.as_ref().map(|kept| kept.course),
        };
        let course = course.map(|course| port.course(course)).transpose()?;
        Ok(course.flatten().map(|course| (course, kept)))
    });
    let (course, kept) = match there(read.await) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    // Without them the field proposes nothing, and still takes what is typed.
    let words = with(port, |port| port.course_words()).await;
    let t = &state.inner.i18n;
    let is_refused = refusal.is_some();
    let (notice, typed) = refusal.unzip();
    let typed = typed.flatten();
    let page = OfferingFormPage {
        t,
        csrf: &session.csrf,
        url: match about {
            About::New(course) => format!("{}/ofertas/nova", course_address(course)),
            About::Kept(offering) => format!("{}/editar", offering_address(offering)),
        },
        notice,
        course: kept.as_ref().map_or_else(
            || course.details.title(),
            |kept| format!("{} · {}", course.details.title(), period(t, &kept.details)),
        ),
        back: match about {
            About::New(course) => course_address(course),
            About::Kept(offering) => offering_address(offering),
        },
        is_new: kept.is_none(),
        row_version: kept.as_ref().map_or(0, |kept| kept.row_version),
        leaving: t.get_numbers(
            "courses-period-delete-hint",
            &[("count", kept.as_ref().map_or(0, |kept| kept.items))],
        ),
        warns: typed.is_some(),
        typed: typed
            .or_else(|| kept.as_ref().map(typed_of))
            .unwrap_or_default(),
        terms: words.map(|words| words.terms).unwrap_or_default(),
    };
    answered(&page, is_refused)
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
    periodo: String,
    #[serde(default)]
    turma: String,
    #[serde(default)]
    inicio: String,
    #[serde(default)]
    fim: String,
    #[serde(default)]
    vagas: String,
    #[serde(default)]
    professores: String,
    #[serde(default)]
    nota_equipe: String,
    #[serde(default)]
    nota_publica: String,
    #[serde(default)]
    desligada: String,
}

impl Typed {
    /// What was typed, or the message of the field that says nothing readable.
    fn details(&self) -> Result<OfferingDetails, &'static str> {
        let last = match self.fim.trim() {
            "" => None,
            last => Some(last.parse().map_err(|_| "courses-refused-last-day")?),
        };
        let places = match self.vagas.trim() {
            "" => None,
            places => Some(
                places
                    .parse()
                    .map_err(|_| "courses-refused-places-number")?,
            ),
        };
        Ok(OfferingDetails {
            term: self.periodo.clone(),
            class: self.turma.clone(),
            first: (self.inicio.trim().parse()).map_err(|_| "courses-refused-first-day")?,
            last,
            places,
            instructors: self.professores.lines().map(str::to_owned).collect(),
            staff_note: self.nota_equipe.clone(),
            public_note: self.nota_publica.clone(),
            is_on: self.desligada != "sim",
        })
    }

    fn kept(self) -> OfferingTyped {
        OfferingTyped {
            term: self.periodo,
            class: self.turma,
            first: self.inicio,
            last: self.fim,
            places: self.vagas,
            instructors: self.professores,
            staff_note: self.nota_equipe,
            public_note: self.nota_publica,
            is_off: self.desligada == "sim",
        }
    }
}

/// `POST /equipe/circulacao/cursos/{course}/ofertas/nova`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    sent(&state, &headers, About::New(CourseId(number)), typed).await
}

/// `POST /equipe/circulacao/cursos/ofertas/{offering}/editar`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    sent(&state, &headers, About::Kept(OfferingId(number)), typed).await
}

async fn sent(state: &AppState, headers: &HeaderMap, about: About, typed: Typed) -> Response {
    let (session, port) = match opened(state, headers, Some(NEEDED)) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let row_version = typed.versao;
    let (command, done) = match (typed.acao.as_str(), about) {
        ("salvar", about) => {
            let details = match typed.details() {
                Ok(details) => details,
                Err(key) => {
                    let refusal = Some((refused(t.get(key)), Some(typed.kept())));
                    return page(state, &session, &port, about, refusal).await;
                }
            };
            match about {
                About::New(course) => (
                    CourseCommand::AddOffering { course, details },
                    "courses-period-added",
                ),
                About::Kept(offering) => (
                    CourseCommand::ChangeOffering {
                        offering,
                        row_version,
                        details,
                    },
                    "courses-period-saved",
                ),
            }
        }
        ("excluir", About::Kept(offering)) => (
            CourseCommand::DeleteOffering {
                offering,
                row_version,
            },
            "courses-period-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, CourseCommand::DeleteOffering { .. });
    let actor = session.identity.id;
    let here = (headers, &session);
    match with(&port, move |port| port.change_course(actor, command)).await {
        Ok(CourseOutput::Offering(course, offering)) => {
            let address = if deletes {
                course_address(course)
            } else {
                offering_address(offering)
            };
            go(state, here, &address, ok(t.get(done)))
        }
        Ok(_) => go(state, here, PATH, ok(t.get(done))),
        Err(CourseError::Refused(refusal)) => {
            let notice = said(t, &refusal);
            if is_gone(&refusal) {
                return go(state, here, PATH, notice);
            }
            let typed = (!deletes).then(|| typed.kept());
            page(state, &session, &port, about, Some((notice, typed))).await
        }
        Err(error) => failed(&error, &[NEEDED]),
    }
}
