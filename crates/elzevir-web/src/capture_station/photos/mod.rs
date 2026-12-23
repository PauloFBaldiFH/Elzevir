// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded photographic intake in the new family block.

use super::{AppState, CaptureApprovalError, SESSION_COOKIE, cookie, failed};
use crate::session::capture::Evidence;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, State, multipart::Field},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use elzevir_app::capture_lookup::CaptureCatalog;
use elzevir_app::staff::StaffId;
use elzevir_domain::capture::{CaptureFields, GapRequest, StatedText};
use futures_util::future::BoxFuture;
use std::{
    sync::{Arc, OnceLock, PoisonError, RwLock},
    time::Duration,
};
use tokio::sync::Semaphore;

pub(super) mod edition;
mod lookup;
mod preview;
pub(super) mod subjects;

const PHOTO: usize = 2 * 1024 * 1024;
const TOTAL: usize = 2 * PHOTO;
type ResultFields<T = CaptureFields> = Result<T, CaptureApprovalError>;
type Suggestion<T = CaptureFields> = ResultFields<Option<T>>;
type Suggest =
    dyn Fn(StaffId, GapRequest) -> BoxFuture<'static, Suggestion<Evidence>> + Send + Sync;
type Reader =
    dyn Fn(StaffId, Vec<Vec<u8>>) -> BoxFuture<'static, ResultFields<Evidence>> + Send + Sync;

/// The headings that some photographs suggest, in the language with this tag.
type Subjects = dyn Fn(StaffId, Vec<Vec<u8>>, String) -> BoxFuture<'static, ResultFields<Vec<String>>>
    + Send
    + Sync;

pub(crate) struct Photos {
    institution: [u8; 16],
    slot: Arc<Semaphore>,
    catalog: Option<Arc<dyn CaptureCatalog + Send + Sync>>,
    matches: Option<Arc<dyn elzevir_app::capture_matches::CaptureMatches + Send + Sync>>,
    read: Box<Reader>,
    suggest: Option<Box<Suggest>>,
    subjects: OnceLock<Box<Subjects>>,
}

/// The photographic reader in service. Replacing it takes effect on the next request,
/// without a restart; a reading in progress ends with the reader it started with.
#[derive(Clone, Default)]
pub struct PhotoStation(Arc<RwLock<Option<Arc<Photos>>>>);

impl PhotoStation {
    pub(crate) fn reader(&self) -> Option<Arc<Photos>> {
        // Only a whole value is ever stored, so a poisoned lock still holds a good one.
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn put(&self, photos: Option<Photos>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = photos.map(Arc::new);
    }

    /// Whether a reader is in service.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.reader().is_some()
    }

    /// Lets the reader in service also suggest subject headings from photographs. The
    /// reader gets the language of the headings, checks them and commits both ends of the
    /// exchange to the audit. It leaves with the station that it was given to.
    pub fn read_subjects<R>(
        &self,
        reader: impl Fn(StaffId, Vec<Vec<u8>>, String) -> R + Send + Sync + 'static,
    ) where
        R: Future<Output = ResultFields<Vec<String>>> + Send + 'static,
    {
        if let Some(photos) = self.reader() {
            photos.subjects.get_or_init(|| {
                Box::new(move |actor, images, language| Box::pin(reader(actor, images, language)))
            });
        }
    }

    /// Closes the station. Cataloging by hand is not affected.
    pub fn close(&self) {
        self.put(None);
    }
}

impl AppState {
    /// The station of this institution, to open or close it while the server runs.
    #[must_use]
    pub fn photo_station(&self) -> PhotoStation {
        self.photos.clone()
    }

    /// Enable photographic capture with this institution's authorized reader.
    /// The reader decodes and sanitizes images and returns validated fields only.
    #[must_use]
    pub fn with_capture_photos<F, R>(self, institution: [u8; 16], reader: F) -> Self
    where
        F: Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        R: Future<Output = ResultFields> + Send + 'static,
    {
        self.photos
            .put(Some(Photos::new(institution, None, reader)));
        self
    }

    /// Enable photo intake and ISBN checks with the same institution's catalog.
    /// The reader has the same validation duties as in [`Self::with_capture_photos`].
    #[must_use]
    pub fn with_capture_photo_lookup<F, R>(
        self,
        institution: [u8; 16],
        catalog: Arc<dyn CaptureCatalog + Send + Sync>,
        reader: F,
    ) -> Self
    where
        F: Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
        R: Future<Output = ResultFields> + Send + 'static,
    {
        self.photos
            .put(Some(Photos::new(institution, Some(catalog), reader)));
        self
    }
}

impl Photos {
    fn new<R, T: Into<Evidence>>(
        institution: [u8; 16],
        catalog: Option<Arc<dyn CaptureCatalog + Send + Sync>>,
        reader: impl Fn(StaffId, Vec<Vec<u8>>) -> R + Send + Sync + 'static,
    ) -> Self
    where
        R: Future<Output = ResultFields<T>> + Send + 'static,
    {
        Self {
            catalog,
            institution,
            slot: Arc::new(Semaphore::new(1)),
            matches: None,
            suggest: None,
            subjects: OnceLock::new(),
            read: Box::new(move |actor, images| {
                let result = reader(actor, images);
                Box::pin(async move { result.await.map(Into::into) })
            }),
        }
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/captura/fotos", get(current).post(upload))
        .route("/equipe/acervo/captura/fotos/{id}/descartar", post(discard))
        .route(
            "/equipe/acervo/captura/fotos/{id}/isbn/{position}",
            post(lookup::check),
        )
        .layer(DefaultBodyLimit::max(TOTAL + 65536))
        .route(
            "/equipe/acervo/captura/fotos/{page}/comparar",
            post(edition::compare).layer(DefaultBodyLimit::max(256)),
        )
        .route(
            "/equipe/acervo/captura/fotos/{key}/sugerir",
            post(edition::suggest).layer(DefaultBodyLimit::max(0)),
        )
        .route(
            "/equipe/acervo/captura/fotos/{key}/previa",
            post(preview::prepare).layer(DefaultBodyLimit::max(16 * 1024)),
        )
        .merge(subjects::routes())
}

/// One JPEG of a form, out of what `remaining` bytes the batch still has.
async fn photo(field: &mut Field<'_>, remaining: &mut usize) -> Result<Vec<u8>, StatusCode> {
    let mut image = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(|error| error.status())? {
        if chunk.len() > (*remaining).min(PHOTO - image.len()) {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        *remaining -= chunk.len();
        image.extend_from_slice(&chunk);
    }
    if image.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(image)
    } else {
        Err(StatusCode::UNPROCESSABLE_ENTITY)
    }
}

async fn batch(mut form: Multipart) -> Result<Vec<Vec<u8>>, StatusCode> {
    let mut images = Vec::new();
    let mut remaining = TOTAL;
    while let Some(mut field) = form.next_field().await.map_err(|error| error.status())? {
        if field.name() != Some("photo") || field.file_name().is_none() {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        if images.len() == 3 {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        images.push(photo(&mut field, &mut remaining).await?);
    }
    if images.is_empty() {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(images)
}

fn access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Arc<Photos>, String, crate::session::ActiveSession), StatusCode> {
    let photos = state.photos.reader().ok_or(StatusCode::NOT_FOUND)?;
    let active = crate::editing::authorize(state, headers)?;
    let session = cookie(headers, SESSION_COOKIE).ok_or(StatusCode::UNAUTHORIZED)?;
    Ok((photos, session, active))
}

async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Multipart,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let _slot = photos
        .slot
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let images = tokio::time::timeout(Duration::from_secs(30), batch(form))
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)??;
    let result = state
        .inner
        .sessions
        .read_evidence(&session, &active.csrf, photos.institution, || {
            (photos.read)(active.identity.id, images)
        })
        .await;
    match result {
        Ok(id) => Ok(display(
            &state,
            &session,
            &active.csrf,
            photos.institution,
            id,
        )),
        Err(e) => Ok(failed(&state.inner.i18n, &e)),
    }
}

async fn current(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    if photos.matches.is_some() {
        match state
            .inner
            .sessions
            .pending_preview(&session, &active.csrf, photos.institution)
        {
            Ok(Some(key)) => return Ok(preview::ready(key)),
            Ok(None) => (),
            Err(e) => return Ok(failed(&state.inner.i18n, &e)),
        }
    }
    match state
        .inner
        .sessions
        .current_reading(&session, &active.csrf, photos.institution)
    {
        Ok(Some(id)) => Ok(display(
            &state,
            &session,
            &active.csrf,
            photos.institution,
            id,
        )),
        Ok(None) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(e) => Ok(failed(&state.inner.i18n, &e)),
    }
}

fn display(
    state: &AppState,
    session: &str,
    csrf: &str,
    institution: [u8; 16],
    id: [u8; 16],
) -> Response {
    let t = &state.inner.i18n;
    let fields = match state
        .inner
        .sessions
        .capture_reading(session, csrf, institution, id)
    {
        Ok(fields) => fields,
        Err(e) => return failed(t, &e),
    };
    let stated = |text| fields.observed(text);
    Json(serde_json::json!({
        "id": format!("{:032x}", u128::from_be_bytes(id)),
        "title": fields.work_title,
        "authors": contributors(t, &fields),
        "isbns": fields.isbns,
        "edition": stated(StatedText::Edition),
        "place": stated(StatedText::Place),
        "publisher": stated(StatedText::Publisher),
        "date": stated(StatedText::Date),
        "extent": stated(StatedText::Extent),
        "series": stated(StatedText::Series),
        "languages": crate::concepts::language_names(t, &fields.languages),
        "lookup": state.photos.reader().is_some_and(|p| p.catalog.is_some()),
    }))
    .into_response()
}

fn contributors(t: &elzevir_web_templates::I18n, fields: &CaptureFields) -> Vec<String> {
    fields
        .contributions
        .iter()
        .map(|(kind, name)| format!("{name} ({})", t.get(crate::record_fields::agent_key(*kind))))
        .collect()
}

async fn discard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, StatusCode> {
    let (photos, session, active) = access(&state, &headers)?;
    let id = super::parse_id(&id)?;
    match state
        .inner
        .sessions
        .discard_reading(&session, &active.csrf, photos.institution, id)
    {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(e) => Ok(failed(&state.inner.i18n, &e)),
    }
}
