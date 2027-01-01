// SPDX-License-Identifier: GPL-3.0-or-later
//! "Look for covers": the staff page that searches Open Library and the Internet Archive
//! by title and contributor and keeps the cover chosen (docs/specs/catalog/covers.md,
//! item 33).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::cover_lookup::FoundCover;
use elzevir_app::cover_lookup::search::choices::{ChoiceSource, CoverChoice, CoverFinder};
use elzevir_app::covers::{CoverCommand, CoverError, CoverLibrary, CoverRefusal};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{ChoiceRow, I18n, StaffCoverChoices};
use serde::Deserialize;

use crate::covers::{apply, open, page_url, refused_answer};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// This page alone lets in pictures from the two searched sources: Open Library's covers
/// answer from `covers.openlibrary.org` and move to the Archive's servers, whose pictures
/// are on `archive.org` and its `*.us.archive.org` hosts (item 33).
const CHOICES_POLICY: &str = "default-src 'self'; img-src 'self' https://covers.openlibrary.org \
     https://archive.org https://*.us.archive.org; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";

/// A choice's line on the page.
fn row(t: &I18n, choice: &CoverChoice) -> ChoiceRow {
    let detail = [choice.publisher.as_deref(), choice.year.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let source = match choice.source {
        ChoiceSource::OpenLibrary { .. } => t.get("covers-look-from-open-library"),
        ChoiceSource::InternetArchive { .. } => t.get("covers-look-from-internet-archive"),
    };
    ChoiceRow {
        value: choice.source.form_value(),
        picture: choice.source.picture_url(),
        title: choice.title.clone(),
        detail,
        source,
    }
}

/// The staff session, the covers and the finder.
type Opened = (ActiveSession, Arc<dyn CoverLibrary>, Arc<dyn CoverFinder>);

/// [`Opened`]; 404 when "Look for covers" is off.
/// Whether the operator may look for covers in the configured sources: the test `opened`
/// applies, for the registry of staff screens (interface §22 item 5).
pub(crate) fn looks_for_covers(state: &AppState, session: &ActiveSession) -> bool {
    crate::covers::keeps_covers(state, session) && state.cover_finder.is_some()
}

fn opened(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let (session, covers) = open(state, headers)?;
    let Some(finder) = state.cover_finder.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, covers, finder))
}

/// `GET /equipe/acervo/instancia/{id}/capas/procurar` (item 33).
pub(crate) async fn look(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, covers, finder) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let instance = InstanceId(id);
    let found = tokio::task::spawn_blocking(move || {
        let Some(record) = covers.choice_record(instance).map_err(drop)? else {
            return Ok(None);
        };
        let choices = match record.key() {
            Some(key) => finder.find(&key).map_err(|_| ()),
            None => Ok(Vec::new()),
        };
        Ok::<_, ()>(Some((record.title, choices)))
    })
    .await;
    let (title, choices) = match found {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(())) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let (status, choices, failed) = match choices {
        Ok(choices) => (StatusCode::OK, choices, None),
        Err(()) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Vec::new(),
            Some(t.get("covers-look-failed")),
        ),
    };
    let html = render(&StaffCoverChoices {
        t,
        instance: instance.0,
        title,
        csrf: session.csrf.clone(),
        choices: choices.iter().map(|choice| row(t, choice)).collect(),
        failed,
    });
    let mut response = (status, html).into_response();
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CHOICES_POLICY),
    );
    response
}

/// The chosen cover and the form token.
#[derive(Debug, Deserialize)]
pub(crate) struct ChoiceFields {
    csrf: String,
    escolha: String,
}

/// `POST /equipe/acervo/instancia/{id}/capas/procurar`: fetches the chosen picture and
/// keeps it as the main cover (item 33).
pub(crate) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ChoiceFields>,
) -> Response {
    let (session, covers, finder) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(chosen) = ChoiceSource::from_form(&fields.escolha) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let instance = InstanceId(id);
    let t = &state.inner.i18n;
    let fetched = tokio::task::spawn_blocking(move || finder.fetch(&chosen)).await;
    let (cover, source) = match fetched {
        Ok(Ok(Some(FoundCover::Kept { cover, source }))) => (cover, source),
        Ok(Ok(_)) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, t.get("covers-look-gone")).into_response();
        }
        Ok(Err(_)) | Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, t.get("covers-look-failed")).into_response();
        }
    };
    let command = CoverCommand::Add {
        instance,
        cover,
        source,
        first: true,
        author: Some(session.identity.id),
        at: jiff::Timestamp::now(),
    };
    match apply(covers, &session, command).await {
        Ok(()) => Redirect::to(&format!("{}?feito=adicionada", page_url(instance))).into_response(),
        Err(CoverError::Refused(CoverRefusal::Full)) => {
            (StatusCode::UNPROCESSABLE_ENTITY, t.get("covers-full")).into_response()
        }
        Err(error) => refused_answer(&error),
    }
}
