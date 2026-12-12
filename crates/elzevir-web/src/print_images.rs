// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of library images, a tab of labels and cards, and the address their
//! files are served at (docs/specs/circulation/patron-cards.md, items 7 to 10).
//!
//! The forms are multipart, since they carry the file; a stored image's form may leave
//! the file empty to keep the one it has.

use std::sync::Arc;

use axum::Router;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::print_settings::{
    FieldProblem, ImageCommand, ImageFile, ImageFileProblem, LibraryImageId, LibraryImageType,
    MAX_IMAGE_BYTES, MAX_LIBRARY_IMAGES, PrintSettings, PrintSettingsCommand, PrintSettingsOutput,
    PrintSettingsRefusal, RowState, StoredImage,
};
use elzevir_web_templates::{
    I18n, ImageFacts, ImageForm, ImageRow, Notice, StaffPrintImage, StaffPrintImages,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::print_adjustments::{open, submit, tabs};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The list of library images.
pub(crate) const LIST: &str = "/equipe/etiquetas/imagens";

/// Most bytes of a form: the file and the fields around it.
const MAX_IMAGE_UPLOAD: usize = MAX_IMAGE_BYTES + 64 * 1024;

/// A file may change under the same address, so a browser asks again each time.
const REVALIDATE: &str = "private, no-cache";

/// The pages of library images (item 10).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route(
            "/equipe/etiquetas/imagens/nova",
            get(new)
                .post(add)
                .layer(DefaultBodyLimit::max(MAX_IMAGE_UPLOAD)),
        )
        .route(
            "/equipe/etiquetas/imagens/{id}",
            get(show)
                .post(change)
                .layer(DefaultBodyLimit::max(MAX_IMAGE_UPLOAD)),
        )
        .route("/equipe/etiquetas/imagens/{id}/arquivo", get(file))
}

fn page_of(id: LibraryImageId) -> String {
    format!("{LIST}/{}", id.0)
}

fn file_of(id: LibraryImageId) -> String {
    format!("{LIST}/{}/arquivo", id.0)
}

fn kind_text(t: &I18n, kind: LibraryImageType) -> String {
    t.get(match kind {
        LibraryImageType::Png => "library-images-kind-png",
        LibraryImageType::Jpeg => "library-images-kind-jpeg",
    })
}

/// Kilobytes, rounded up, so a small file never reads as none.
fn kilobytes(bytes: u32) -> u64 {
    u64::from(bytes).div_ceil(1024)
}

fn row(t: &I18n, image: &StoredImage) -> ImageRow {
    ImageRow {
        url: page_of(image.id),
        file: file_of(image.id),
        name: image.name.clone(),
        kind: kind_text(t, image.kind),
        pixels: t.get_numbers(
            "library-images-pixels",
            &[
                ("width", u64::from(image.width)),
                ("height", u64::from(image.height)),
            ],
        ),
        size: t.get_numbers(
            "library-images-kilobytes",
            &[("kilobytes", kilobytes(image.bytes))],
        ),
        retired: image.state == RowState::Retired,
        uses: image.designs.to_string(),
    }
}

/// How many card designs place the image, as the form shows it.
fn uses_text(t: &I18n, designs: u32) -> String {
    t.get_numbers("library-images-used-by", &[("designs", u64::from(designs))])
}

fn facts(t: &I18n, image: &StoredImage) -> ImageFacts {
    ImageFacts {
        file: file_of(image.id),
        summary: t.get_texts(
            "library-images-summary",
            &[
                ("kind", &kind_text(t, image.kind)),
                ("width", &image.width.to_string()),
                ("height", &image.height.to_string()),
                ("kilobytes", &kilobytes(image.bytes).to_string()),
            ],
        ),
        retired: image.state == RowState::Retired,
        uses: uses_text(t, image.designs),
    }
}

/// Query string of the list: the name of the image just deleted.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    apagado: Option<String>,
}

/// `GET /equipe/etiquetas/imagens` (item 10).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || settings.images()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("print-settings-deleted", "name", &name))])
        .unwrap_or_default();
    let count = t.get_numbers(
        "library-images-count",
        &[
            ("count", u64::try_from(stored.len()).unwrap_or(u64::MAX)),
            (
                "most",
                u64::try_from(MAX_LIBRARY_IMAGES).unwrap_or(u64::MAX),
            ),
        ],
    );
    render(&StaffPrintImages {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        rows: stored.iter().map(|image| row(t, image)).collect(),
        count,
    })
}

/// What a form sent.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    name: String,
    action: Option<String>,
    /// The file's bytes, read up to one past the limit; empty when none was chosen.
    file: Vec<u8>,
    /// The body ended past the route's limit: the file is too big.
    too_big: bool,
}

/// The text of a short field, or `None` past [`MAX_TOKEN_FIELD`] or when it is not UTF-8.
async fn text(field: axum::extract::multipart::Field<'_>) -> Option<String> {
    String::from_utf8(bytes(field, MAX_TOKEN_FIELD).await?).ok()
}

/// Reads the form; `None` for a body that is not one of these forms. A file one byte past
/// the limit is kept so [`ImageFile::read`] refuses it; a body past the route's limit ends
/// the reading, keeping the fields read before it.
async fn posted(form: &mut Multipart) -> Option<Posted> {
    let mut posted = Posted::default();
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => {
                posted.too_big = true;
                break;
            }
        };
        match field.name() {
            Some("csrf") => posted.csrf = text(field).await?,
            Some("row_version") => posted.row_version = Some(text(field).await?.parse().ok()?),
            Some("name") => posted.name = text(field).await?,
            Some("action") => posted.action = Some(text(field).await?),
            Some("file") => {
                let Some(read) = bytes(field, MAX_IMAGE_BYTES + 1).await else {
                    posted.too_big = true;
                    break;
                };
                posted.file = read;
            }
            _ => {}
        }
    }
    Some(posted)
}

/// What a refusal marks on the form.
#[derive(Debug, Default)]
struct Marks {
    name: Option<String>,
    file: Option<String>,
    notice: Option<String>,
}

impl Marks {
    fn of_file(t: &I18n, problem: ImageFileProblem) -> Self {
        let text = match problem {
            ImageFileProblem::TooManyPixels { width, height } => t.get_numbers(
                problem.message_key(),
                &[("width", u64::from(width)), ("height", u64::from(height))],
            ),
            _ => t.get(problem.message_key()),
        };
        Self {
            file: Some(text),
            notice: Some(t.get("print-settings-error-invalid")),
            ..Self::default()
        }
    }

    fn of_refusal(t: &I18n, refusal: &PrintSettingsRefusal) -> Self {
        match refusal {
            PrintSettingsRefusal::Invalid(problems) => Self {
                name: problems
                    .iter()
                    .find(|problem| {
                        matches!(
                            problem,
                            FieldProblem::NameMissing | FieldProblem::NameTooLong
                        )
                    })
                    .map(|problem| t.get(problem.message_key())),
                notice: Some(t.get("print-settings-error-invalid")),
                ..Self::default()
            },
            PrintSettingsRefusal::NameTaken => Self {
                name: Some(t.get(refusal.message_key())),
                notice: Some(t.get("print-settings-error-invalid")),
                ..Self::default()
            },
            PrintSettingsRefusal::ImageInUse { designs } => Self {
                notice: Some(t.get_numbers(
                    refusal.message_key(),
                    &[("designs", u64::try_from(*designs).unwrap_or(u64::MAX))],
                )),
                ..Self::default()
            },
            _ => Self {
                notice: Some(t.get(refusal.message_key())),
                ..Self::default()
            },
        }
    }
}

/// The page of one image; 422 when it shows a refusal.
fn image_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    notices: Vec<Notice>,
    form: ImageForm,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPrintImage {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices,
        title,
        form,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The form with `name` typed, the stored image's facts, and what `marks` says.
fn form(
    t: &I18n,
    action: String,
    name: String,
    stored: Option<&StoredImage>,
    marks: Marks,
    confirm_delete: bool,
) -> ImageForm {
    ImageForm {
        action,
        row_version: stored.map(|stored| stored.row_version),
        name,
        name_error: marks.name,
        file_error: marks.file,
        stored: stored.map(|stored| facts(t, stored)),
        confirm_delete,
    }
}

/// The form again with the name typed and what `marks` says, after a refusal (item 8).
fn refused_page(
    t: &I18n,
    session: &ActiveSession,
    title: String,
    action: String,
    name: String,
    stored: Option<&StoredImage>,
    marks: Marks,
) -> Response {
    let notices = marks.notice.clone().map(refused).into_iter().collect();
    let form = form(t, action, name, stored, marks, false);
    image_page(t, session, title, notices, form)
}

/// `GET /equipe/etiquetas/imagens/nova` (item 10).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let form = form(
        t,
        format!("{LIST}/nova"),
        String::new(),
        None,
        Marks::default(),
        false,
    );
    image_page(t, &session, t.get("library-images-new"), Vec::new(), form)
}

/// The stored image, or the answer that ends the request.
async fn read(
    settings: Arc<dyn PrintSettings>,
    id: LibraryImageId,
) -> Result<StoredImage, Box<Response>> {
    match tokio::task::spawn_blocking(move || settings.image(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Query string of one image's page: set after a save.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    salvo: Option<String>,
}

/// `GET /equipe/etiquetas/imagens/{id}` (item 10).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ShowParams>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = LibraryImageId(id);
    let stored = match read(settings, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("print-settings-saved"))])
        .unwrap_or_default();
    let form = form(
        t,
        page_of(id),
        stored.name.clone(),
        Some(&stored),
        Marks::default(),
        false,
    );
    image_page(t, &session, stored.name.clone(), notices, form)
}

/// The file sent, read and checked off the async threads, since decoding a large image
/// takes a while; `None` when no file was chosen and `required` is false.
async fn sent_file(
    posted: &mut Posted,
    required: bool,
) -> Result<Option<ImageFile>, ImageFileProblem> {
    if posted.too_big {
        return Err(ImageFileProblem::TooBig);
    }
    if posted.file.is_empty() && !required {
        return Ok(None);
    }
    let file = std::mem::take(&mut posted.file);
    match tokio::task::spawn_blocking(move || ImageFile::read(file)).await {
        Ok(read) => read.map(Some),
        // A reading task that panicked is a file that could not be read.
        Err(_) => Err(ImageFileProblem::NotAnImage),
    }
}

/// `POST /equipe/etiquetas/imagens/nova` (items 8 and 10).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut body) = body else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(mut posted) = posted(&mut body).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let title = t.get("library-images-new");
    let action = format!("{LIST}/nova");
    let file = sent_file(&mut posted, true)
        .await
        .and_then(|file| file.ok_or(ImageFileProblem::Missing));
    let file = match file {
        Ok(file) => file,
        Err(problem) => {
            let marks = Marks::of_file(t, problem);
            return refused_page(t, &session, title, action, posted.name, None, marks);
        }
    };
    let command = PrintSettingsCommand::Image(ImageCommand::Add {
        name: posted.name.clone(),
        file,
    });
    match submit(&session, settings, command).await {
        Ok(Ok(PrintSettingsOutput::ImageSaved { id, .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Err(refusal)) => {
            let marks = Marks::of_refusal(t, &refusal);
            refused_page(t, &session, title, action, posted.name, None, marks)
        }
        // A save never answers anything else.
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/imagens/{id}`: saves, retires, brings back or deletes (item 9).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut body) = body else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some(mut posted) = posted(&mut body).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = LibraryImageId(id);
    let stored = match read(Arc::clone(&settings), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let title = stored.name.clone();
    let saving = matches!(posted.action.as_deref(), None | Some("save"));
    let command = match posted.action.as_deref().unwrap_or("save") {
        "save" => match sent_file(&mut posted, false).await {
            Ok(file) => ImageCommand::Edit {
                id,
                row_version,
                name: posted.name.clone(),
                file,
            },
            Err(problem) => {
                let marks = Marks::of_file(t, problem);
                return refused_page(
                    t,
                    &session,
                    title,
                    page_of(id),
                    posted.name,
                    Some(&stored),
                    marks,
                );
            }
        },
        "retire" | "restore" => ImageCommand::SetState {
            id,
            row_version,
            state: if posted.action.as_deref() == Some("retire") {
                RowState::Retired
            } else {
                RowState::InUse
            },
        },
        "delete" => {
            // The first click only asks for the second (labels.md, item 22).
            let form = form(
                t,
                page_of(id),
                stored.name.clone(),
                Some(&stored),
                Marks::default(),
                true,
            );
            return image_page(t, &session, title, Vec::new(), form);
        }
        "delete-confirmed" => ImageCommand::Delete { id, row_version },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match submit(&session, settings, PrintSettingsCommand::Image(command)).await {
        Ok(Ok(PrintSettingsOutput::ImageSaved { .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Ok(PrintSettingsOutput::ImageDeleted(_))) => {
            let query =
                serde_urlencoded::to_string([("apagado", title.as_str())]).unwrap_or_default();
            Redirect::to(&format!("{LIST}?{query}")).into_response()
        }
        Ok(Err(refusal)) => {
            let marks = Marks::of_refusal(t, &refusal);
            // A refused state change or delete shows the stored name, not what was typed.
            let name = if saving {
                posted.name
            } else {
                stored.name.clone()
            };
            refused_page(t, &session, title, page_of(id), name, Some(&stored), marks)
        }
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// `GET /equipe/etiquetas/imagens/{id}/arquivo`: the file as uploaded, with its own type,
/// to staff with the Labels and cards permission only (item 10).
async fn file(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (_, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = LibraryImageId(id);
    match tokio::task::spawn_blocking(move || settings.image_file(id)).await {
        Ok(Ok(Some(served))) => (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(served.kind.media_type()),
                ),
                (
                    header::X_CONTENT_TYPE_OPTIONS,
                    HeaderValue::from_static("nosniff"),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static(REVALIDATE)),
            ],
            served.bytes,
        )
            .into_response(),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
