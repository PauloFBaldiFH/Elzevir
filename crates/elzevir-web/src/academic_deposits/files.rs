// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of a work: they arrive as a stream, never whole in memory (item 17).

use std::sync::Arc;

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse as _, Redirect, Response};
use elzevir_app::repository as r;
use elzevir_app::submissions::{
    FileRefusal, OpenedFile, SendRules, SentRole, SentUpload, SubmissionAction, SubmissionError,
    SubmissionFileId, SubmissionId,
};
use tokio::sync::mpsc;

use super::sending::Said;
use super::{Author, address, author, explained, failed, form, rules, with};
use crate::AppState;
use crate::circulation::refused;
use crate::patrons::now;
use crate::repository_staff::Failure;
use crate::repository_staff::transfer::{Packet, UploadReader, forward, parameter, part};
use crate::security::tokens_match;

/// Why a file did not get in.
enum Stopped {
    /// The request is no form of the page, or stopped coming.
    Broken(StatusCode),
    /// Something to tell the author.
    Why(SubmissionError),
}

impl From<Failure> for Stopped {
    fn from(failure: Failure) -> Self {
        Self::Broken(failure.0)
    }
}

impl From<SubmissionError> for Stopped {
    fn from(error: SubmissionError) -> Self {
        Self::Why(error)
    }
}

/// `POST /conta/trabalhos/{work}/arquivos`.
pub(super) async fn attach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let id = SubmissionId(number);
    // Who may not attach is answered before a byte of the file is kept.
    let author = match author(&state, &headers, &address(id)).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    let rules = match rules(&state).await {
        Ok(rules) => rules,
        Err(response) => return *response,
    };
    let Ok(mut sent) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let error = match receive(&state, (&author, id), &rules, &mut sent).await {
        Ok(()) => {
            return Redirect::to(&format!("{}?aviso=arquivo", address(id))).into_response();
        }
        Err(Stopped::Broken(status)) => return status.into_response(),
        Err(Stopped::Why(error)) => error,
    };
    match explained(&state.inner.i18n, &error) {
        Ok(why) => match author.work(id).await {
            Ok(work) => form::work_page(&state, &author, &work, Some(refused(why))).await,
            Err(response) => *response,
        },
        Err(response) => *response,
    }
}

/// Reads the form of a file, which has the token, then what it is, then the file, and keeps
/// it.
async fn receive(
    state: &AppState,
    (author, id): (&Author, SubmissionId),
    rules: &SendRules,
    sent: &mut Multipart,
) -> Result<(), Stopped> {
    if !tokens_match(&author.session.csrf, &parameter(sent, "csrf").await?) {
        return Err(Stopped::Broken(StatusCode::FORBIDDEN));
    }
    let role = match &*parameter(sent, "role").await? {
        "main" => SentRole::Main,
        "supplement" => SentRole::Supplement,
        _ => return Err(Stopped::Broken(StatusCode::BAD_REQUEST)),
    };
    let field = part(sent.next_field())
        .await?
        .filter(|field| field.name() == Some("file"))
        .ok_or(Stopped::Broken(StatusCode::BAD_REQUEST))?;
    let name = field.file_name().unwrap_or_default().to_owned();
    if name.is_empty() {
        return Err(SubmissionError::from(FileRefusal::Empty).into());
    }
    let Ok(permit) = Arc::clone(&author.works.uploads).try_acquire_owned() else {
        return Err(SubmissionError::Kept(r::RepositoryError::UploadBusy).into());
    };
    let (sender, receiver) = mpsc::channel(1);
    let (port, patron, moment) = (Arc::clone(&author.works.port), author.id(), now(state));
    let most = usize::try_from(rules.file_megabytes)
        .unwrap_or(usize::MAX)
        .saturating_mul(1024 * 1024);
    let rules = rules.clone();
    let megabytes = rules.file_megabytes;
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let upload = SentUpload {
            role,
            name: &name,
            source: &mut UploadReader::new(receiver),
        };
        port.attach(patron, id, upload, &rules, &moment)
    });
    let arrived = match forward(field, &sender, most).await {
        Ok(true) => match part(sent.next_field()).await {
            Ok(None) => {
                drop(sender.send(Packet::End).await);
                Ok(())
            }
            Ok(Some(_)) => Err(Stopped::Broken(StatusCode::BAD_REQUEST)),
            Err(failure) => Err(failure.into()),
        },
        // Who reads stopped, and says why below.
        Ok(false) => Ok(()),
        Err(failure) if failure.0 == StatusCode::PAYLOAD_TOO_LARGE => {
            Err(SubmissionError::from(FileRefusal::TooLarge(megabytes)).into())
        }
        Err(failure) => Err(failure.into()),
    };
    drop(sender);
    let kept = worker
        .await
        .map_err(|error| SubmissionError::Unavailable(error.to_string()))?;
    arrived?;
    kept.map_err(Stopped::Why)
}

/// `GET /conta/trabalhos/{work}/arquivos/{file}`: the file, to save.
pub(super) async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((number, file)): Path<(i64, i64)>,
    method: Method,
) -> Response {
    let id = SubmissionId(number);
    let author = match author(&state, &headers, &address(id)).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    let Ok(permit) = Arc::clone(&author.works.uploads).try_acquire_owned() else {
        return failed();
    };
    let patron = author.id();
    let file = SubmissionFileId(file);
    let (file, reader) = match with(&author.works, move |port| port.open(patron, id, file)).await {
        Ok(found) => found,
        Err(error) => {
            return match explained(&state.inner.i18n, &error) {
                Ok(why) => match author.work(id).await {
                    Ok(work) => form::work_page(&state, &author, &work, Some(refused(why))).await,
                    Err(response) => *response,
                },
                Err(response) => *response,
            };
        }
    };
    save(
        (file, reader),
        permit,
        &method,
        headers.get(axum::http::header::RANGE),
    )
}

/// The answer with a file of a work, to save and never to open in the browser.
pub(super) fn save(
    (file, reader): OpenedFile,
    permit: tokio::sync::OwnedSemaphorePermit,
    method: &Method,
    range: Option<&axum::http::HeaderValue>,
) -> Response {
    let download = r::Download {
        // No version of a deposit: the answer names the file and nothing else.
        version: r::VersionRef {
            deposit: r::DepositId(0),
            file: r::FileId(0),
            seq: 0,
        },
        name: file.name,
        media_type: file.media_type,
        bytes: file.object.bytes,
        reader,
    };
    crate::patron_login::no_store(crate::delivery::respond(
        download,
        permit,
        method,
        crate::delivery::Delivery::Attachment,
        range,
    ))
}

/// `POST /conta/trabalhos/{work}/arquivos/{file}`: takes the file off.
pub(super) async fn detach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((number, file)): Path<(i64, i64)>,
    Form(said): Form<Said>,
) -> Response {
    let id = SubmissionId(number);
    let author = match author(&state, &headers, &address(id)).await {
        Ok(author) => author,
        Err(response) => return *response,
    };
    if !tokens_match(&author.session.csrf, said.csrf()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let action = SubmissionAction::Detach {
        id,
        file: SubmissionFileId(file),
    };
    match author.act(&state, action).await {
        Ok(_) => Redirect::to(&format!("{}?aviso=sem-arquivo", address(id))).into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(why) => match author.work(id).await {
                Ok(work) => form::work_page(&state, &author, &work, Some(refused(why))).await,
                Err(response) => *response,
            },
            Err(response) => *response,
        },
    }
}
