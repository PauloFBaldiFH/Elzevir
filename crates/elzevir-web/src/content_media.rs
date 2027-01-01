// SPDX-License-Identifier: GPL-3.0-or-later
//! The images of news and pages: the upload from the content form and their address
//! (docs/specs/interface/news-and-pages.md, items 17 and 18).

use axum::Json;
use axum::extract::multipart::{Field, MultipartRejection};
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::content_images::{ImageBytes, ImageError, ImageId, MAX_IMAGE_BYTES};
use elzevir_app::contents::{ContentCommand, ContentError, ContentOutput, ContentRefusal};
use serde_json::json;

use crate::AppState;
use crate::patron_login::no_store;
use crate::security::tokens_match;

/// Most bytes of an upload: the image and the form around it.
pub(crate) const MAX_IMAGE_UPLOAD: usize = MAX_IMAGE_BYTES + 64 * 1024;

/// Most bytes of the form token field.
pub(crate) const MAX_TOKEN_FIELD: usize = 1024;

/// An image never changes: a new upload is a new image (item 18).
const CACHE_A_YEAR: &str = "public, max-age=31536000, immutable";

/// What the upload sent, or why it cannot be read.
pub(crate) enum Sent {
    Read { csrf: String, image: Vec<u8> },
    TooBig,
    Malformed,
}

/// The bytes of `field`, or `None` past `limit` or on a broken body.
pub(crate) async fn bytes(mut field: Field<'_>, limit: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= limit.saturating_sub(bytes.len()) => {
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => return Some(bytes),
            _ => return None,
        }
    }
}

/// The form token and the `image` field of an upload, reading at most `limit` bytes of
/// the image, so one past the limit is refused by its checks rather than kept whole.
pub(crate) async fn sent(form: &mut Multipart, limit: usize) -> Sent {
    let mut csrf = None;
    let mut image = None;
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            // A body past the route's limit ends here.
            Err(_) => return Sent::TooBig,
        };
        match field.name() {
            Some("csrf") => {
                let Some(text) = bytes(field, MAX_TOKEN_FIELD).await else {
                    return Sent::Malformed;
                };
                csrf = String::from_utf8(text).ok();
            }
            Some("image") => {
                let Some(read) = bytes(field, limit).await else {
                    return Sent::TooBig;
                };
                image = Some(read);
            }
            _ => {}
        }
    }
    match (csrf, image) {
        (Some(csrf), Some(image)) => Sent::Read { csrf, image },
        _ => Sent::Malformed,
    }
}

/// An answer the form's script shows in place of the image.
fn error(state: &AppState, status: StatusCode, key: &str) -> Response {
    (status, Json(json!({ "error": state.inner.i18n.get(key) }))).into_response()
}

/// `POST /equipe/conteudo/imagem`: keeps an image and answers the Markdown that shows it
/// (item 17).
pub(crate) async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, library) = match crate::contents::open(&state, &headers) {
        Ok(open) => open,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // One byte past the limit lets `ImageBytes` refuse a file too big.
    let (csrf, image) = match sent(&mut form, MAX_IMAGE_BYTES + 1).await {
        Sent::Read { csrf, image } => (csrf, image),
        Sent::TooBig => {
            return error(
                &state,
                StatusCode::PAYLOAD_TOO_LARGE,
                "contents-image-too-big",
            );
        }
        Sent::Malformed => return StatusCode::BAD_REQUEST.into_response(),
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let image = match ImageBytes::new(image) {
        Ok(image) => image,
        Err(ImageError::TooBig) => {
            return error(
                &state,
                StatusCode::PAYLOAD_TOO_LARGE,
                "contents-image-too-big",
            );
        }
        Err(ImageError::TooManyPixels) => {
            return error(
                &state,
                StatusCode::UNPROCESSABLE_ENTITY,
                "contents-image-pixels",
            );
        }
        Err(ImageError::NotAnImage) => {
            return error(
                &state,
                StatusCode::UNPROCESSABLE_ENTITY,
                "contents-image-kind",
            );
        }
    };
    let command = ContentCommand::AddImage {
        image,
        author: session.identity.id,
        at: jiff::Timestamp::now(),
    };
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || library.change(actor, command)).await;
    match done {
        Ok(Ok(ContentOutput::Image(id))) => Json(json!({
            // A block's image field takes the address alone (page-builder.md, item 15).
            "url": id.url(),
            "markdown": format!(
                "![{}]({})",
                state.inner.i18n.get("contents-image-description"),
                id.url()
            )
        }))
        .into_response(),
        Ok(Err(ContentError::Refused(ContentRefusal::ImagesFull))) => error(
            &state,
            StatusCode::UNPROCESSABLE_ENTITY,
            "contents-error-images-full",
        ),
        Ok(Err(ContentError::Busy)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// `GET /media/{id}`: one image, for the OPAC and the staff alike, with no session
/// (item 18). One that only pages for who signed in show is given to them alone, and kept by
/// no cache (docs/specs/opac/restricted-pages.md, item 5).
pub(crate) async fn media(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(library) = state.contents.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = ImageId(id);
    let read = move || Ok((library.image(id)?, library.image_restricted(id)?));
    let read: Result<Result<_, ContentError>, _> = tokio::task::spawn_blocking(read).await;
    let (image, restricted) = match read {
        Ok(Ok((Some(image), restricted))) => (image, restricted),
        Ok(Ok((None, _))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if restricted && !crate::contents_shown::reads_restricted(&state, &headers) {
        return no_store(StatusCode::NOT_FOUND.into_response());
    }
    let kind = HeaderValue::from_static(image.kind.media_type());
    let mut answer = ([(header::CONTENT_TYPE, kind)], image.bytes).into_response();
    if restricted {
        return no_store(answer);
    }
    answer.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(CACHE_A_YEAR),
    );
    answer
}
