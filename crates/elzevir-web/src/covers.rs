// SPDX-License-Identifier: GPL-3.0-or-later
//! The covers of Instances: the staff page that sends, orders and removes them, and their
//! addresses (docs/specs/catalog/covers.md, items 4 to 8 and 24).

use std::sync::Arc;

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::content_images::MAX_IMAGE_BYTES;
use elzevir_app::cover_lookup::{CoverLink, LinkSource};
use elzevir_app::covers::{
    CoverCommand, CoverError, CoverId, CoverImageError, CoverLibrary, CoverRefusal, CoverSize,
    CoverSource, CoverSummary, MAX_COVERS, prepare,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{CoverRow, I18n, LinkRow, StaffCovers};
use serde::Deserialize;

use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Most bytes of an upload: the image and the form around it.
pub(crate) const MAX_COVER_UPLOAD: usize = MAX_IMAGE_BYTES + 64 * 1024;

/// A cover never changes: a new picture is a new cover (item 8).
const CACHE_A_YEAR: &str = "public, max-age=31536000, immutable";

/// The staff session that may change covers, and the covers.
/// Whether the operator may look after an Instance's covers: the test [`open`] applies,
/// for the registry of staff screens (interface §22 item 5).
pub(crate) fn keeps_covers(state: &AppState, session: &ActiveSession) -> bool {
    state.covers.is_some() && session.identity.can(Permission::Cataloguing)
}

pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CoverLibrary>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(covers) = state.covers.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    Ok((session, covers))
}

/// The page's address.
pub(crate) fn page_url(instance: InstanceId) -> String {
    format!("/equipe/acervo/instancia/{}/capas", instance.0)
}

/// A cover's line on the page.
fn row(t: &I18n, cover: &CoverSummary, main: bool) -> CoverRow {
    let source = match &cover.source {
        CoverSource::Local => t.get("covers-source-local"),
        CoverSource::OpenLibrary { cover_number } => t.get_numbers(
            "covers-source-open-library",
            &[("number", u64::try_from(*cover_number).unwrap_or_default())],
        ),
        CoverSource::InternetArchive { identifier } => t.get_with(
            "covers-source-internet-archive",
            "identifier",
            identifier.as_str(),
        ),
    };
    CoverRow {
        id: cover.id.0,
        thumbnail: cover.id.thumbnail_url(),
        image: cover.id.url(),
        source,
        size: t.get_numbers(
            "covers-size",
            &[
                ("width", u64::from(cover.width)),
                ("height", u64::from(cover.height)),
            ],
        ),
        main,
    }
}

/// The outside address's line on the page (item 24).
fn link_row(t: &I18n, link: &CoverLink) -> LinkRow {
    let source = match link.source() {
        LinkSource::Google => t.get("covers-source-google"),
        LinkSource::Amazon => t.get("covers-source-amazon"),
    };
    LinkRow {
        thumbnail: link.thumbnail_url(),
        image: link.url(),
        source,
    }
}

/// The message of a refused picture.
fn refusal_text(t: &I18n, error: CoverImageError) -> String {
    match error {
        CoverImageError::TooBig => t.get("covers-error-too-big"),
        CoverImageError::NotAnImage => t.get("covers-error-kind"),
        CoverImageError::Damaged => t.get("covers-error-damaged"),
        CoverImageError::TooManyPixels { width, height } => t.get_numbers(
            "covers-error-pixels",
            &[("width", u64::from(width)), ("height", u64::from(height))],
        ),
    }
}

/// The page of `instance`'s covers with `notice` or `refused`, answered with `status`.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    covers: Arc<dyn CoverLibrary>,
    instance: InstanceId,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let view = catalog.instance(instance).map_err(drop)?;
        let kept = covers.covers(instance).map_err(drop)?;
        let link = covers.link(instance).map_err(drop)?;
        Ok::<_, ()>((view, kept, link))
    })
    .await;
    let (view, kept, link) = match read {
        Ok(Ok((Some(view), kept, link))) => (view, kept, link),
        Ok(Ok((None, _, _))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(())) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let (status, refused) = match refused {
        Some((status, message)) => (status, Some(message)),
        None => (StatusCode::OK, None),
    };
    let html = render(&StaffCovers {
        t,
        instance: instance.0,
        title: view.title,
        csrf: session.csrf.clone(),
        room: kept.len() < MAX_COVERS,
        can_look: state.cover_finder.is_some(),
        covers: (0..)
            .zip(&kept)
            .map(|(position, cover)| row(t, cover, position == 0))
            .collect(),
        // A kept cover always comes first (item 27).
        link: link
            .filter(|_| kept.is_empty())
            .map(|link| link_row(t, &link)),
        notice,
        refused,
    });
    (status, html).into_response()
}

/// What the last change did.
#[derive(Debug, Deserialize)]
pub(crate) struct PageParams {
    feito: Option<String>,
}

/// `GET /equipe/acervo/instancia/{id}/capas` (item 4).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, covers) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let key = match params.feito.as_deref() {
        Some("adicionada") => Some("covers-added"),
        Some("removida") => Some("covers-removed"),
        Some("principal") => Some("covers-made-main"),
        _ => None,
    };
    let notice = key.map(|key| state.inner.i18n.get(key));
    page(&state, &session, covers, InstanceId(id), notice, None).await
}

/// What the upload form sent.
struct Sent {
    csrf: String,
    image: Vec<u8>,
    first: bool,
}

/// The form token, the `image` field, at most `limit` bytes of it, and the "main cover"
/// box; `None` for a broken form, and `Some(Err)` for an image past the limit.
async fn sent(form: &mut Multipart, limit: usize) -> Option<Result<Sent, ()>> {
    let (mut csrf, mut image, mut first) = (None, None, false);
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            // A body past the route's limit ends here.
            Err(_) => return Some(Err(())),
        };
        match field.name() {
            Some("csrf") => csrf = String::from_utf8(bytes(field, MAX_TOKEN_FIELD).await?).ok(),
            Some("image") => match bytes(field, limit).await {
                Some(read) => image = Some(read),
                None => return Some(Err(())),
            },
            Some("first") => first = true,
            _ => {}
        }
    }
    Some(Ok(Sent {
        csrf: csrf?,
        image: image?,
        first,
    }))
}

/// Applies `command` as the session's staff member.
pub(crate) async fn apply(
    covers: Arc<dyn CoverLibrary>,
    session: &ActiveSession,
    command: CoverCommand,
) -> Result<(), CoverError> {
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || covers.change(actor, command)).await {
        Ok(done) => done.map(drop),
        Err(error) => Err(CoverError::Unavailable(error.to_string())),
    }
}

/// `POST /equipe/acervo/instancia/{id}/capas`: keeps a new cover, or shows the page with
/// the reason it was refused (items 5 and 6).
pub(crate) async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, covers) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let instance = InstanceId(id);
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let too_big = || {
        Some((
            StatusCode::PAYLOAD_TOO_LARGE,
            refusal_text(t, CoverImageError::TooBig),
        ))
    };
    // One byte past the limit lets `prepare` refuse a file too big.
    let sent = match sent(&mut form, MAX_IMAGE_BYTES + 1).await {
        Some(Ok(sent)) => sent,
        Some(Err(())) => {
            return page(&state, &session, covers, instance, None, too_big()).await;
        }
        None => return StatusCode::BAD_REQUEST.into_response(),
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let image = sent.image;
    let prepared = match tokio::task::spawn_blocking(move || prepare(&image)).await {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(error)) => {
            let status = if error == CoverImageError::TooBig {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            let refused = Some((status, refusal_text(t, error)));
            return page(&state, &session, covers, instance, None, refused).await;
        }
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let command = CoverCommand::Add {
        instance,
        cover: Box::new(prepared),
        source: CoverSource::Local,
        first: sent.first,
        author: Some(session.identity.id),
        at: jiff::Timestamp::now(),
    };
    match apply(Arc::clone(&covers), &session, command).await {
        Ok(()) => Redirect::to(&format!("{}?feito=adicionada", page_url(instance))).into_response(),
        Err(CoverError::Refused(CoverRefusal::Full)) => {
            let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, t.get("covers-full")));
            page(&state, &session, covers, instance, None, refused).await
        }
        Err(error) => refused_answer(&error),
    }
}

/// The answer to a refusal or failure other than a full Instance.
pub(crate) fn refused_answer(error: &CoverError) -> Response {
    match error {
        CoverError::Refused(_) => StatusCode::NOT_FOUND.into_response(),
        CoverError::Busy | CoverError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The form token of the buttons.
#[derive(Debug, Deserialize)]
pub(crate) struct ButtonFields {
    csrf: String,
}

/// Runs a button's command and goes back to the page with `done`.
async fn button(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    instance: InstanceId,
    command: CoverCommand,
    done: &str,
) -> Response {
    let (session, covers) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match apply(covers, &session, command).await {
        Ok(()) => Redirect::to(&format!("{}?feito={done}", page_url(instance))).into_response(),
        Err(error) => refused_answer(&error),
    }
}

/// `POST /equipe/acervo/instancia/{id}/capas/{cover}/remover` (item 6).
pub(crate) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, cover)): Path<(i64, i64)>,
    Form(fields): Form<ButtonFields>,
) -> Response {
    let instance = InstanceId(id);
    let command = CoverCommand::Remove {
        instance,
        cover: CoverId(cover),
    };
    button(
        &state,
        &headers,
        &fields.csrf,
        instance,
        command,
        "removida",
    )
    .await
}

/// `POST /equipe/acervo/instancia/{id}/capas/endereco/remover`: removes the outside
/// address and blocks its ISBN (item 24).
pub(crate) async fn remove_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<ButtonFields>,
) -> Response {
    let instance = InstanceId(id);
    let command = CoverCommand::RemoveLink { instance };
    button(
        &state,
        &headers,
        &fields.csrf,
        instance,
        command,
        "removida",
    )
    .await
}

/// `POST /equipe/acervo/instancia/{id}/capas/{cover}/principal` (item 6).
pub(crate) async fn make_main(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, cover)): Path<(i64, i64)>,
    Form(fields): Form<ButtonFields>,
) -> Response {
    let instance = InstanceId(id);
    let command = CoverCommand::MakeMain {
        instance,
        cover: CoverId(cover),
    };
    button(
        &state,
        &headers,
        &fields.csrf,
        instance,
        command,
        "principal",
    )
    .await
}

/// One size of a cover; the cover of an Instance hidden from the OPAC only for a staff
/// session (item 8), or for a patron the rules do not hold for (docs/specs/catalog/
/// opac-visibility.md, item 26).
async fn serve(state: &AppState, headers: &HeaderMap, cover: CoverId, size: CoverSize) -> Response {
    let Some(covers) = state.covers.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let patron = crate::opac_rules::signed_in(state, headers);
    let worker_state = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let Some((file, hiding)) = covers.file(cover, size)? else {
            return Ok(None);
        };
        // Whether the rules let this patron see it is asked for a hidden record alone.
        let shown = hiding.is_some()
            && crate::opac_rules::sight_of(&worker_state, patron).sees_instance(hiding);
        Ok::<_, CoverError>(Some((file, hiding, shown)))
    });
    let (file, cache) = match read.await {
        Ok(Ok(Some((file, None, _)))) => (file, CACHE_A_YEAR),
        // Only the staff member's own browser keeps a hidden record's cover.
        Ok(Ok(Some((file, Some(_), _)))) if current_session(state, headers).is_some() => {
            (file, "private, max-age=3600")
        }
        // A patron may be on a shared computer (opac-visibility.md, item 28).
        Ok(Ok(Some((file, Some(_), true)))) => (file, "no-store"),
        Ok(Ok(_)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(file.format.media_type()),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        file.bytes,
    )
        .into_response()
}

/// `GET /capa/{id}`: a cover's image.
pub(crate) async fn image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    serve(&state, &headers, CoverId(id), CoverSize::Image).await
}

/// `GET /capa/{id}/miniatura`: a cover's thumbnail.
pub(crate) async fn thumbnail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    serve(&state, &headers, CoverId(id), CoverSize::Thumbnail).await
}
