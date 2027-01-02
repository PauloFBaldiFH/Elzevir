// SPDX-License-Identifier: GPL-3.0-or-later
//! Subjects from the photographs of a table of contents or a back cover: the staff screen of
//! one record (docs/specs/catalog/ai-proposals.md, "Subjects from a photograph"). The model
//! only suggests words. What is added is a subject that the library has and a person marked.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Form, Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::ai_control::AiCause;
use elzevir_app::assistant::{EditSide, MoreSubjects, WorkSubjects, more_subjects, work_subjects};
use elzevir_app::editing::EditFailed;
use elzevir_app::staff::Permission;
use elzevir_app::subject_matching::{Match, MatchedTerms, match_terms};
use elzevir_domain::catalog::{InstanceId, SubjectId};
use elzevir_web_templates::{I18n, PhotoSubject, StaffPhotoSubjects};
use serde::Deserialize;
use tokio::task::spawn_blocking;

use super::{Photos, TOTAL, photo};
use crate::assistant::{failed_edit, subject_detail};
use crate::catalog::StaffPorts;
use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, CaptureApprovalError, render, undoing};

/// Most subjects that one request adds: every box a reading can show.
const MOST: usize = 40;

/// Most bytes of a form that are read. Past the first [`TOTAL`] they are only thrown away.
const READ: usize = 64 * 1024 * 1024;

/// How long the photographs may take to arrive, and what is left of a refused form.
const ARRIVAL: Duration = Duration::from_secs(30);

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/instancia/{id}/assuntos-por-foto",
            get(form).post(read).layer(DefaultBodyLimit::max(READ)),
        )
        .route(
            "/equipe/acervo/instancia/{id}/assuntos-por-foto/acrescentar",
            post(add).layer(DefaultBodyLimit::max(8 * 1024)),
        )
}

fn page_url(instance: InstanceId) -> String {
    format!("/equipe/acervo/instancia/{}/assuntos-por-foto", instance.0)
}

/// Whether the operator may take subjects from a photograph: the test [`open`] applies, for
/// the registry of staff screens and the cards of the catalog.
pub(crate) fn suggests(state: &AppState, session: &ActiveSession) -> bool {
    reader(state).is_some() && session.identity.can(Permission::Cataloguing)
}

/// The station, while it can suggest subjects.
fn reader(state: &AppState) -> Option<Arc<Photos>> {
    let photos = state.photos.reader()?;
    photos.subjects.get().is_some().then_some(photos)
}

fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<Photos>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(photos) = reader(state) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    Ok((session, photos))
}

fn side(ports: &StaffPorts) -> EditSide<'_> {
    EditSide {
        records: &*ports.records,
        suggestions: &*ports.suggestions,
        authorities: &*ports.authorities,
    }
}

/// The subjects of the record now, or the answer when there is none to show.
async fn subjects_of(state: &AppState, instance: InstanceId) -> Result<WorkSubjects, StatusCode> {
    let ports = Arc::clone(&state.inner);
    let read = spawn_blocking(move || {
        let staff = &ports.staff_ports;
        work_subjects(
            &*ports.opac.catalog,
            &*staff.listing,
            &*staff.records,
            instance,
        )
    })
    .await;
    match read {
        Ok(Ok(Some(work))) => Ok(work),
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// What the screen says besides the record and its form.
#[derive(Default)]
struct Told {
    notice: Option<String>,
    undo: Option<String>,
    refused: Option<(StatusCode, String)>,
    matched: Option<MatchedTerms>,
}

impl Told {
    fn refused(t: &I18n, status: StatusCode, key: &str) -> Self {
        Self {
            refused: Some((status, t.get(key))),
            ..Self::default()
        }
    }
}

fn option(t: &I18n, one: &Match) -> PhotoSubject {
    let subject = &one.subject;
    PhotoSubject {
        id: subject.id.0,
        heading: subject.heading.clone(),
        detail: subject_detail(t, subject.kind, subject.thesaurus.as_deref()),
        works: subject.works,
        present: one.present,
    }
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    instance: InstanceId,
    work: WorkSubjects,
    told: Told,
) -> Response {
    let t = &state.inner.i18n;
    let (status, refused) = match told.refused {
        Some((status, message)) => (status, Some(message)),
        None => (StatusCode::OK, None),
    };
    let matched = told.matched.map(|matched| {
        let found: Vec<(String, Vec<PhotoSubject>)> = matched
            .found
            .iter()
            .map(|(term, found)| {
                (
                    term.clone(),
                    found.iter().map(|one| option(t, one)).collect(),
                )
            })
            .collect();
        (found, matched.unknown)
    });
    let (found, unknown) = matched.unwrap_or_default();
    let html = render(&StaffPhotoSubjects {
        t,
        csrf: &session.csrf,
        path: page_url(instance),
        instance: instance.0,
        title: work.title,
        editions: work.editions,
        subjects: work.subjects.into_iter().map(|one| one.heading).collect(),
        found,
        unknown,
        notice: told.notice,
        undo: told.undo,
        refused,
    });
    (status, html).into_response()
}

async fn shown(
    state: &AppState,
    session: &ActiveSession,
    instance: InstanceId,
    told: Told,
) -> Response {
    match subjects_of(state, instance).await {
        Ok(work) => page(state, session, instance, work, told),
        Err(status) => status.into_response(),
    }
}

/// What the last request did.
#[derive(Deserialize)]
pub(super) struct Done {
    acrescentados: Option<u16>,
    desfazer: Option<i64>,
}

/// `GET /equipe/acervo/instancia/{id}/assuntos-por-foto` (item 1).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let added = done.acrescentados.filter(|&count| count > 0);
    let told = Told {
        notice: added
            .map(|count| t.get_numbers("photo-subjects-added", &[("count", u64::from(count))])),
        undo: added.and(done.desfazer).map(undoing::address),
        ..Told::default()
    };
    shown(&state, &session, InstanceId(id), told).await
}

/// The form token and the photographs.
async fn sent(form: &mut Multipart) -> Result<(String, Vec<Vec<u8>>), StatusCode> {
    let (mut csrf, mut images, mut remaining) = (None, Vec::new(), TOTAL);
    while let Some(mut field) = form.next_field().await.map_err(|error| error.status())? {
        match field.name() {
            Some("csrf") => {
                let token = bytes(field, MAX_TOKEN_FIELD).await;
                csrf = token.and_then(|token| String::from_utf8(token).ok());
            }
            Some("photo") if images.len() == 3 => return Err(StatusCode::PAYLOAD_TOO_LARGE),
            Some("photo") => images.push(photo(&mut field, &mut remaining).await?),
            _ => return Err(StatusCode::UNPROCESSABLE_ENTITY),
        }
    }
    match csrf {
        Some(csrf) if !images.is_empty() => Ok((csrf, images)),
        _ => Err(StatusCode::UNPROCESSABLE_ENTITY),
    }
}

/// Takes what is left of a refused form and keeps none of it: a browser still sending when
/// the connection closes shows an error of its own in the place of the refusal.
async fn throw_away(mut form: Multipart) {
    let until = tokio::time::Instant::now() + ARRIVAL;
    // Past the time or the size, the refusal goes out all the same.
    while let Ok(Ok(Some(_))) = tokio::time::timeout_at(until, form.next_field()).await {}
}

/// The message of a request that sent no reading back.
fn why(t: &I18n, error: &CaptureApprovalError) -> Told {
    let (status, key) = match error {
        CaptureApprovalError::DailyLimit(reached) => {
            let message = super::super::daily_limit(t, *reached);
            return Told {
                refused: Some((StatusCode::TOO_MANY_REQUESTS, message)),
                ..Told::default()
            };
        }
        CaptureApprovalError::Denied => (StatusCode::FORBIDDEN, "photo-subjects-denied"),
        CaptureApprovalError::Unreadable => {
            (StatusCode::UNPROCESSABLE_ENTITY, "photo-subjects-invalid")
        }
        CaptureApprovalError::Stale
        | CaptureApprovalError::Invalid(_)
        | CaptureApprovalError::Unavailable => {
            (StatusCode::SERVICE_UNAVAILABLE, "photo-subjects-failed")
        }
        CaptureApprovalError::Provider(AiCause::Network) => {
            (StatusCode::SERVICE_UNAVAILABLE, "photo-subjects-network")
        }
        CaptureApprovalError::Provider(cause) => (
            StatusCode::SERVICE_UNAVAILABLE,
            super::super::provider_trouble(*cause).unwrap_or("photo-subjects-failed"),
        ),
    };
    Told::refused(t, status, key)
}

/// `POST /equipe/acervo/instancia/{id}/assuntos-por-foto`: one reading (items 2 to 5).
async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, photos) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (t, instance) = (&state.inner.i18n, InstanceId(id));
    let Ok(slot) = photos.slot.try_acquire() else {
        throw_away(form).await;
        let busy = Told::refused(t, StatusCode::TOO_MANY_REQUESTS, "capture-photos-busy");
        return shown(&state, &session, instance, busy).await;
    };
    let (csrf, images) = match tokio::time::timeout(ARRIVAL, sent(&mut form)).await {
        Ok(Ok(sent)) => sent,
        Ok(Err(status)) => {
            // Another reading does not wait for this one to be thrown away.
            drop(slot);
            throw_away(form).await;
            let refused = Told::refused(t, status, "photo-subjects-invalid");
            return shown(&state, &session, instance, refused).await;
        }
        Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Nothing is sent, nor spent, for a record that is gone.
    let work = match subjects_of(&state, instance).await {
        Ok(work) => work,
        Err(status) => return status.into_response(),
    };
    let Some(reader) = photos.subjects.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let terms = match reader(session.identity.id, images, t.lang()).await {
        Ok(terms) if terms.is_empty() => {
            let none = Told {
                notice: Some(t.get("photo-subjects-none")),
                ..Told::default()
            };
            return page(&state, &session, instance, work, none);
        }
        Ok(terms) => terms,
        Err(error) => return page(&state, &session, instance, work, why(t, &error)),
    };
    let ports = Arc::clone(&state.inner);
    let present = work.subjects.clone();
    let matched =
        spawn_blocking(move || match_terms(&terms, &present, &*ports.staff_ports.suggestions))
            .await;
    let told = match matched {
        Ok(Ok(matched)) => Told {
            matched: Some(matched),
            ..Told::default()
        },
        Ok(Err(_)) | Err(_) => {
            Told::refused(t, StatusCode::SERVICE_UNAVAILABLE, "photo-subjects-failed")
        }
    };
    page(&state, &session, instance, work, told)
}

/// The form token and the boxes marked, each one a subject once.
fn marked(fields: Vec<(String, String)>) -> Option<(String, Vec<SubjectId>)> {
    let (mut csrf, mut chosen) = (None, Vec::new());
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => csrf = Some(value),
            "subject" => {
                let id = SubjectId(value.parse().ok()?);
                if !chosen.contains(&id) {
                    chosen.push(id);
                }
            }
            _ => return None,
        }
    }
    (chosen.len() <= MOST).then_some((csrf?, chosen))
}

/// What came of adding.
enum Added {
    /// So many subjects, and the save that undoes it.
    Done(usize, Option<i64>),
    /// Nothing changed, for this reason.
    Nothing(MoreSubjects),
    /// The record changed at that very moment.
    Changed,
}

/// `POST /equipe/acervo/instancia/{id}/assuntos-por-foto/acrescentar` (item 6).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, chosen)) = marked(fields) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (t, instance) = (&state.inner.i18n, InstanceId(id));
    if chosen.is_empty() {
        let none = Told::refused(t, StatusCode::UNPROCESSABLE_ENTITY, "photo-subjects-choose");
        return shown(&state, &session, instance, none).await;
    }
    let (ports, actor) = (Arc::clone(&state.inner), session.identity.id);
    let done = spawn_blocking(move || {
        let (catalog, staff) = (&*ports.opac.catalog, &ports.staff_ports);
        let unavailable = |error: elzevir_app::catalog::CatalogReadError| {
            EditFailed::Unavailable(error.to_string())
        };
        let more = more_subjects(catalog, &*staff.listing, side(staff), instance, &chosen);
        let edited = match more.map_err(unavailable)? {
            MoreSubjects::Edit(edited) => edited,
            why => return Ok(Added::Nothing(why)),
        };
        let edit = edited.edit(catalog, &*staff.listing, side(staff));
        let Some(edit) = edit.map_err(unavailable)? else {
            return Ok(Added::Changed);
        };
        let (outcome, save) =
            undoing::applied(staff.editor.as_ref(), staff.history.as_ref(), actor, edit);
        outcome.map(|_| Added::Done(edited.added(), save))
    })
    .await;
    let conflict = |key| Told::refused(t, StatusCode::CONFLICT, key);
    let told = match done {
        Ok(Ok(Added::Done(count, save))) => {
            let undo = save.map_or_else(String::new, |save| format!("&desfazer={save}"));
            let page = page_url(instance);
            return Redirect::to(&format!("{page}?acrescentados={count}{undo}")).into_response();
        }
        Ok(Ok(Added::Nothing(MoreSubjects::NoSubject))) => conflict("photo-subjects-gone"),
        Ok(Ok(Added::Nothing(MoreSubjects::NoRecord))) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Ok(Ok(Added::Nothing(_))) => conflict("photo-subjects-present"),
        Ok(Ok(Added::Changed)) => conflict("photo-subjects-changed"),
        Ok(Err(error)) => {
            let (status, key) = failed_edit(&error);
            Told::refused(t, status, key)
        }
        Err(_) => Told::refused(t, StatusCode::SERVICE_UNAVAILABLE, "photo-subjects-unsure"),
    };
    shown(&state, &session, instance, told).await
}
