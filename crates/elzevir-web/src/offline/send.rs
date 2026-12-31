// SPDX-License-Identifier: GPL-3.0-or-later
//! Sending the file of a desk: what it says is shown first, and nothing is written before
//! that is confirmed (docs/specs/circulation/offline.md, item 29).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::offline::{OfflineFileId, SentFile, file_digest};
use elzevir_app::offline_file::{
    Column, FileRefusal, LineFault, MAX_OFFLINE_BYTES, MAX_OFFLINE_LINES, OfflineFile, read,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::offline::{OfflineAct, identified};
use elzevir_web_templates::{I18n, OfflinePreview};
use serde::Deserialize;

use super::{Asked, Desks, PATH, applying, counted, failed, first_page, go, number, opened, with};
use crate::active_branch::{institution_branches, within_reach};
use crate::circulation::{money, now, ok, refused};
use crate::patron_sheet::bytes;
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page of the preview.
const PREVIEW: &str = "/equipe/circulacao/offline/conferir";
/// How long a file read waits for its confirmation.
const KEPT: Duration = Duration::from_mins(30);
/// How many files read the server keeps at once.
const MOST_KEPT: usize = 8;
/// Lines that could not be read shown in the preview; the page says how many there are.
const MOST_UNREAD: usize = 200;

/// A file read, waiting for its confirmation.
struct Preview {
    token: String,
    /// Who sent it: nobody else confirms it.
    staff: StaffId,
    at: Instant,
    branch: BranchId,
    digest: String,
    file: OfflineFile,
    /// The file it became, once confirmed: a second click goes to the same one.
    received: tokio::sync::Mutex<Option<OfflineFileId>>,
}

/// The files read and not confirmed yet, only in memory: they name patrons.
#[derive(Clone, Default)]
pub(super) struct Previews(Arc<Mutex<VecDeque<Arc<Preview>>>>);

impl Previews {
    fn keep(&self, preview: Preview) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|kept| preview.at.duration_since(kept.at) < KEPT);
        while all.len() >= MOST_KEPT {
            all.pop_front();
        }
        all.push_back(Arc::new(preview));
    }

    fn find(&self, staff: StaffId, token: &str, now: Instant) -> Option<Arc<Preview>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|kept| now.duration_since(kept.at) < KEPT);
        all.iter()
            .find(|kept| kept.staff == staff && tokens_match(&kept.token, token))
            .cloned()
    }
}

/// What the form sent: its text fields, and the file.
async fn sent(form: &mut Multipart) -> Option<(BTreeMap<String, String>, Vec<u8>)> {
    let mut texts = BTreeMap::new();
    let mut file = None;
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name()?.to_owned();
        if name == "arquivo" {
            // One byte past the limit lets the reader refuse a file too big.
            file = Some(bytes(field, MAX_OFFLINE_BYTES + 1).await?);
        } else {
            texts.insert(name, String::from_utf8(bytes(field, 1024).await?).ok()?);
        }
    }
    Some((texts, file?))
}

/// `POST /equipe/circulacao/offline`: reads the file, and goes to its preview.
pub(super) async fn check(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Some((texts, input)) = sent(&mut form).await else {
        return refuse(&state, &session, &desks, &FileRefusal::TooLarge).await;
    };
    let text = |name: &str| texts.get(name).map_or("", String::as_str);
    if !tokens_match(&session.csrf, text("csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(branch) = text("biblioteca").parse().map(BranchId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if let Err(response) =
        within_reach(&state, &session, branch, Permission::OfflineOperations).await
    {
        return response;
    }
    let (words, form) = (super::words::sheet_words(), state.inner.i18n.forms().date);
    let work = tokio::task::spawn_blocking(move || {
        read(&input, &words, form).map(|file| (file, file_digest(&input)))
    });
    let (file, digest) = match work.await {
        Ok(Ok(read)) => read,
        Ok(Err(refusal)) => return refuse(&state, &session, &desks, &refusal).await,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok(token) = random_token() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let address = format!("{PREVIEW}?envio={token}");
    desks.previews.keep(Preview {
        token,
        staff: session.identity.id,
        at: Instant::now(),
        branch,
        digest,
        file,
        received: tokio::sync::Mutex::new(None),
    });
    Redirect::to(&address).into_response()
}

/// The first page again, saying why the file was refused.
async fn refuse(
    state: &AppState,
    session: &ActiveSession,
    desks: &Desks,
    refusal: &FileRefusal,
) -> Response {
    let said = refused(why(&state.inner.i18n, refusal));
    first_page(state, session, desks, &Asked::default(), Some(said)).await
}

fn column(t: &I18n, column: Column) -> String {
    t.get(super::words::heading_key(column))
}

fn why(t: &I18n, refusal: &FileRefusal) -> String {
    match refusal {
        FileRefusal::TooLarge => counted(
            t,
            "offline-refused-too-large",
            number(MAX_OFFLINE_BYTES / 1024 / 1024),
        ),
        FileRefusal::TooManyLines => {
            counted(t, "offline-refused-too-many", number(MAX_OFFLINE_LINES))
        }
        FileRefusal::Empty => t.get("offline-refused-empty"),
        FileRefusal::OtherVersion { found } => {
            t.get_with("offline-refused-version", "version", found)
        }
        FileRefusal::NoColumn { missing } => {
            t.get_with("offline-refused-no-column", "column", &column(t, *missing))
        }
        FileRefusal::TwoColumns { column: twice } => {
            t.get_with("offline-refused-two-columns", "column", &column(t, *twice))
        }
        FileRefusal::Unreadable { line: Some(line) } => {
            t.get_numbers("offline-refused-unreadable-line", &[("line", *line)])
        }
        FileRefusal::SheetTooLarge => t.get("offline-refused-sheet-size"),
        FileRefusal::Unreadable { line: None } => t.get("offline-refused-unreadable"),
    }
}

fn fault(t: &I18n, fault: LineFault) -> String {
    t.get(match fault {
        LineFault::Time => "offline-fault-time",
        LineFault::Act => "offline-fault-act",
        LineFault::Card => "offline-fault-card",
        LineFault::Barcode => "offline-fault-barcode",
        LineFault::Amount => "offline-fault-amount",
        LineFault::Cut => "offline-fault-cut",
    })
}

/// What the file says, a line for each count.
fn counts(t: &I18n, file: &OfflineFile) -> Vec<String> {
    let (mut checkouts, mut returns, mut payments, mut sum) = (0_u64, 0_u64, 0_u64, 0_i64);
    for line in &file.lines {
        match &line.act {
            OfflineAct::Checkout { .. } => checkouts += 1,
            OfflineAct::Return { .. } => returns += 1,
            OfflineAct::Payment { amount, .. } => {
                payments += 1;
                sum = sum.saturating_add(amount.0);
            }
        }
    }
    let mut said = vec![
        counted(t, "offline-read-checkouts", checkouts),
        counted(t, "offline-read-returns", returns),
        t.get_numbers_and_texts(
            "offline-read-payments",
            &[("count", payments)],
            &[("sum", &money(t, Money(sum)))],
        ),
    ];
    let moments = || file.lines.iter().map(|line| line.at);
    if let (Some(first), Some(last)) = (moments().min(), moments().max()) {
        let written = |at| crate::patrons::moment_text(t, at);
        said.push(t.get_texts(
            "offline-read-moments",
            &[("first", &written(first)), ("last", &written(last))],
        ));
    }
    said
}

/// Which file read the address or the form names.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Which {
    csrf: String,
    envio: String,
}

/// The way back when the file read is no longer kept.
fn gone(state: &AppState, headers: &HeaderMap, session: &ActiveSession) -> Response {
    let said = refused(state.inner.i18n.get("offline-preview-gone"));
    go(state, (headers, session), PATH, vec![said])
}

/// `GET /equipe/circulacao/offline/conferir?envio=`.
pub(super) async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(which): Query<Which>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let found = (desks.previews).find(session.identity.id, &which.envio, Instant::now());
    let Some(kept) = found else {
        return gone(&state, &headers, &session);
    };
    let t = &state.inner.i18n;
    let names = institution_branches(&state).await;
    let unread = kept.file.unread.len();
    let shown = unread.min(MOST_UNREAD);
    render(&OfflinePreview {
        t,
        csrf: &session.csrf,
        token: &kept.token,
        branch: t.get_with(
            "offline-preview-branch",
            "branch",
            names.get(&kept.branch.0).map_or("", String::as_str),
        ),
        counts: counts(t, &kept.file),
        confirms: !kept.file.lines.is_empty(),
        unread_status: (unread > 0).then(|| {
            t.get_numbers(
                "offline-unread-total",
                &[("count", number(unread)), ("shown", number(shown))],
            )
        }),
        unread: (kept.file.unread)
            .iter()
            .take(shown)
            .map(|line| (line.number, fault(t, line.fault)))
            .collect(),
    })
}

/// `POST /equipe/circulacao/offline/conferir`: receives the file and applies it.
pub(super) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(which): Form<Which>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &which.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let Some(kept) = desks.previews.find(actor, &which.envio, Instant::now()) else {
        return gone(&state, &headers, &session);
    };
    // The reach may have changed since the file was read; the writer asks it too.
    if let Err(response) =
        within_reach(&state, &session, kept.branch, Permission::OfflineOperations).await
    {
        return response;
    }
    // A second click waits here, and then goes to the file the first one made.
    let mut received = kept.received.lock().await;
    if let Some(file) = *received {
        return Redirect::to(&super::file::address(file)).into_response();
    }
    let (copy, at) = (Arc::clone(&kept), now(&state));
    let work = with(&desks, move |port| {
        let file = SentFile {
            branch: copy.branch,
            digest: copy.digest.clone(),
            read: copy.file.lines.len(),
            unread: copy.file.unread.len(),
            lines: identified(copy.branch, copy.file.lines.clone()),
            at,
        };
        port.receive(actor, file)
    });
    let done = match work.await {
        Ok(done) => done,
        Err(error) => return failed(&error),
    };
    *received = Some(done.file);
    drop(received);
    applying::start(&state, &desks, actor, kept.branch).await;
    let t = &state.inner.i18n;
    let said = done.sent_before.map(|before| {
        ok(t.get_with(
            "offline-sent-before",
            "when",
            &super::stored_moment(t, &before),
        ))
    });
    let address = super::file::address(done.file);
    go(
        &state,
        (&headers, &session),
        &address,
        said.into_iter().collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(token: &str, at: Instant) -> Preview {
        Preview {
            token: token.to_owned(),
            staff: StaffId(1),
            at,
            branch: BranchId(1),
            digest: String::new(),
            file: OfflineFile::default(),
            received: tokio::sync::Mutex::new(None),
        }
    }

    /// Item 29: only who sent it, for 30 minutes, and the last 8 files.
    #[test]
    fn a_file_read_is_kept_for_who_sent_it_and_for_a_while() {
        let start = Instant::now();
        let after = |minutes| start + Duration::from_mins(minutes);
        let previews = Previews::default();
        previews.keep(preview("a", start));
        assert!(previews.find(StaffId(1), "a", after(29)).is_some());
        assert!(previews.find(StaffId(2), "a", start).is_none());
        assert!(previews.find(StaffId(1), "b", start).is_none());
        assert!(previews.find(StaffId(1), "a", after(30)).is_none());
        for number in 0..=MOST_KEPT {
            previews.keep(preview(&number.to_string(), after(31)));
        }
        assert!(previews.find(StaffId(1), "0", after(31)).is_none());
        assert!(previews.find(StaffId(1), "1", after(31)).is_some());
    }
}
