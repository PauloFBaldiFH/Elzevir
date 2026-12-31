// SPDX-License-Identifier: GPL-3.0-or-later
//! The barcode in a picture from the camera of a staff member's phone
//! (docs/specs/interface/camera.md, items 7 to 10).

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use elzevir_app::barcode_picture::{MAX_PICTURE_BYTES, PictureError, barcode_in};
use serde::Serialize;
use tokio::sync::Semaphore;

use crate::AppState;
use crate::staff::current_session;

/// The address a picture is sent to.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/camera/codigo",
        post(read).layer(DefaultBodyLimit::max(MAX_PICTURE_BYTES)),
    )
}

/// How many pictures are searched at once, so that a room of phones leaves the processor to
/// the desk. The others wait: each phone sends one picture at a time.
static SEARCHES: Semaphore = Semaphore::const_new(2);

/// What a picture showed.
#[derive(Debug, Serialize)]
struct Seen {
    code: Option<String>,
}

/// `POST /equipe/camera/codigo`: the barcode in the JPEG of the body. The picture is not kept.
async fn read(State(state): State<AppState>, headers: HeaderMap, picture: Bytes) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // A form of another site cannot send this type, so the request is one of our page's.
    if headers
        .get(header::CONTENT_TYPE)
        .is_none_or(|kind| kind != "image/jpeg")
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Ok(turn) = SEARCHES.acquire().await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let read = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        barcode_in(&picture)
    })
    .await;
    match read {
        Ok(Ok(code)) => Json(Seen { code }).into_response(),
        Ok(Err(PictureError::TooLarge)) => StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        Ok(Err(PictureError::Unreadable)) => StatusCode::UNPROCESSABLE_ENTITY.into_response(),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
