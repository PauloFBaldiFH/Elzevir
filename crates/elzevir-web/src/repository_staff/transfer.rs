// SPDX-License-Identifier: GPL-3.0-or-later
use super::{AppState, Failure, MAX_FILE, authorized, bad, csrf, error, id, r, redirect, work};
use axum::{
    body::Bytes,
    extract::{Multipart, Path, Query, State, multipart::MultipartError},
    http::{HeaderMap, Method, StatusCode},
    response::Response,
};
use serde::Deserialize;
use std::{
    future::Future,
    io::{self, Read},
    time::Duration,
};
use tokio::sync::mpsc;

/// Waits for a piece of a form, but not for ever.
pub(crate) async fn part<T>(
    read: impl Future<Output = Result<T, MultipartError>>,
) -> Result<T, Failure> {
    tokio::time::timeout(Duration::from_secs(90), read)
        .await
        .map_err(|_| Failure(StatusCode::REQUEST_TIMEOUT, "upload_timeout"))?
        .map_err(|e| Failure(e.status(), "invalid_multipart"))
}

/// The short text `name`, which must be the next field of the form.
pub(crate) async fn parameter(form: &mut Multipart, name: &str) -> Result<String, Failure> {
    let mut field = part(form.next_field()).await?.ok_or_else(bad)?;
    if field.name() != Some(name) || field.file_name().is_some() {
        return Err(bad());
    }
    let mut value = Vec::new();
    while let Some(chunk) = part(field.chunk()).await? {
        if value.len() + chunk.len() > 128 {
            return Err(bad());
        }
        value.extend_from_slice(&chunk);
    }
    String::from_utf8(value).map_err(|_| bad())
}

/// A piece of a file on its way to who reads it. Only a complete multipart closing boundary
/// may be translated to EOF for the object store.
pub(crate) enum Packet {
    /// The next bytes.
    Data(Bytes),
    /// The file arrived whole.
    End,
}
/// The file, as a blocking reader.
pub(crate) struct UploadReader {
    receiver: mpsc::Receiver<Packet>,
    pending: Bytes,
    finished: bool,
}
impl UploadReader {
    /// Reads what `receiver` brings.
    pub(crate) const fn new(receiver: mpsc::Receiver<Packet>) -> Self {
        Self {
            receiver,
            pending: Bytes::new(),
            finished: false,
        }
    }
}
impl Read for UploadReader {
    fn read(&mut self, dest: &mut [u8]) -> io::Result<usize> {
        if self.finished || dest.is_empty() {
            return Ok(0);
        }
        while self.pending.is_empty() {
            match self.receiver.blocking_recv() {
                Some(Packet::Data(bytes)) => self.pending = bytes,
                Some(Packet::End) => {
                    self.finished = true;
                    return Ok(0);
                }
                None => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        }
        let count = dest.len().min(self.pending.len());
        dest.get_mut(..count)
            .ok_or(io::ErrorKind::InvalidInput)?
            .copy_from_slice(&self.pending.split_to(count));
        Ok(count)
    }
}

pub(super) async fn upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((deposit, file)): Path<(String, String)>,
    mut form: Multipart,
) -> Result<Response, Failure> {
    let (desk, actor, token) = authorized(&state, &headers)?;
    let deposit = r::DepositId(id(&deposit)?);
    let file = r::FileId(id(&file)?);
    let Ok(permit) = desk.upload.try_acquire_owned() else {
        discard(&mut form).await;
        return Err(error(r::RepositoryError::UploadBusy));
    };
    csrf(&token, &parameter(&mut form, "csrf").await?)?;
    let operation = r::OperationId(id(&parameter(&mut form, "operation").await?)?);
    let expected = parameter(&mut form, "expected")
        .await?
        .parse::<u64>()
        .map_err(|_| bad())?;
    let field = part(form.next_field()).await?.ok_or_else(bad)?;
    if field.name() != Some("file") {
        return Err(bad());
    }
    let name = field
        .file_name()
        .and_then(|s| s.rsplit(['/', '\\']).next())
        .filter(|s| !s.is_empty() && s.len() <= 255 && !s.chars().any(char::is_control))
        .ok_or_else(bad)?;
    let upload = r::Upload {
        deposit,
        file,
        operation,
        expected_current_seq: (expected != 0).then_some(expected),
        display_name: name.to_owned(),
        media_type: field
            .content_type()
            .unwrap_or("application/octet-stream")
            .to_owned(),
    };
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        desk.port
            .upload(actor, upload, &mut UploadReader::new(receiver))
    });
    let forwarded = forward(field, &sender, MAX_FILE).await;
    let completed = match forwarded {
        Ok(true) => match part(form.next_field()).await {
            Ok(None) => {
                drop(sender.send(Packet::End).await);
                Ok(())
            }
            Ok(Some(_)) => Err(bad()),
            Err(error) => Err(error),
        },
        other => other.map(drop),
    };
    drop(sender);
    let result = worker
        .await
        .map_err(|_| error(r::RepositoryError::Unavailable))?;
    completed?;
    result.map_err(error)?;
    Ok(redirect(deposit))
}

/// The most a busy refusal reads from the request before it answers.
const DISCARD_LIMIT: usize = 64 * 1024;

/// Reads and drops a short request body so that the busy refusal reaches the client.
///
/// Answering before the body arrives makes the server close the connection with
/// unread bytes, and the reset that follows makes Windows clients lose the answer.
/// A short form is consumed whole; a large upload is still cut at the limit.
async fn discard(form: &mut Multipart) {
    let drain = async {
        let mut total = 0usize;
        while let Ok(Some(mut field)) = form.next_field().await {
            while let Ok(Some(chunk)) = field.chunk().await {
                total = total.saturating_add(chunk.len());
                if total > DISCARD_LIMIT {
                    return;
                }
            }
        }
    };
    // A stalled sender only delays its own refusal, so the elapsed timeout is
    // not an error: the refusal is sent either way.
    drop(tokio::time::timeout(Duration::from_secs(2), drain).await);
}

/// Sends the bytes of `field` on, up to `most`. False means that who reads them stopped,
/// with an error of its own to tell.
pub(crate) async fn forward(
    mut field: axum::extract::multipart::Field<'_>,
    sender: &mpsc::Sender<Packet>,
    most: usize,
) -> Result<bool, Failure> {
    let mut total = 0usize;
    while let Some(chunk) = part(field.chunk()).await? {
        total = total
            .checked_add(chunk.len())
            .filter(|size| *size <= most)
            .ok_or_else(|| error(r::RepositoryError::TooLarge))?;
        if sender.send(Packet::Data(chunk)).await.is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}

#[derive(Deserialize)]
pub(super) struct Revision {
    seq: u64,
    /// `1` shows a PDF or an image inline, for the "Digital files" card's viewer
    /// (deposit.md, stage 5, item 16); anything else is saved as a file.
    #[serde(default)]
    view: u8,
}

pub(super) async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((deposit, file)): Path<(String, String)>,
    Query(revision): Query<Revision>,
    method: Method,
) -> Result<Response, Failure> {
    let delivery = if revision.view == 1 {
        crate::delivery::Delivery::View
    } else {
        crate::delivery::Delivery::Attachment
    };
    let (desk, actor, _) = authorized(&state, &headers)?;
    if revision.seq == 0 {
        return Err(bad());
    }
    let version = r::VersionRef {
        deposit: r::DepositId(id(&deposit)?),
        file: r::FileId(id(&file)?),
        seq: revision.seq,
    };
    let range = headers.get(axum::http::header::RANGE);
    if let Some(range) = crate::delivery::player_range(delivery, range) {
        let (desk, asked) = (desk.clone(), method.clone());
        let starts = range.trim().starts_with("bytes=0-");
        let answer = work(move || match desk.port.play(actor, version, starts) {
            Ok(playing) => crate::delivery::play(playing, &desk.plays, &asked, &range)
                .map(Some)
                .map_err(|_| r::RepositoryError::Unavailable),
            // Not a recording, or not there: the download below says which.
            Err(r::RepositoryError::NotVisible) => Ok(None),
            Err(refused) => Err(refused),
        });
        if let Some(answer) = answer.await? {
            return Ok(answer);
        }
    }
    let permit = desk
        .reads
        .try_acquire_owned()
        .map_err(|_| error(r::RepositoryError::Unavailable))?;
    let (download, permit) =
        work(move || desk.port.download(actor, version).map(|d| (d, permit))).await?;
    Ok(crate::delivery::respond(
        download, permit, &method, delivery, range,
    ))
}
