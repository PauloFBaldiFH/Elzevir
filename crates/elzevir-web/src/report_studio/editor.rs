// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the block editor: opens a saved report as blocks and saves the blocks as its
//! next revision (docs/specs/operations/reports.md, "Page of the block editor").

use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::reports::definition::{self, Definition, MAX_TEXT};
use elzevir_app::reports::institution::ReportRefusal;
use elzevir_app::reports::studio::{self, Draft, PreviewError};
use elzevir_app::reports::{ReportError, ReportReader};
use elzevir_app::staff::{Permission, StaffAccount, StaffId};
use elzevir_web_templates::{I18n, ReportEditor};
use serde::Deserialize;

use super::questions;
use super::{Input, access, institution};
use crate::security::tokens_match;
use crate::{AppState, render};

/// Room for a definition well over its limit, so that the page can say it is too long.
const MAX_FORM: usize = 256 * 1024;
/// Characters of a name, revisions of a report, and reports of a person: the library's limits.
pub(super) const MAX_NAME: usize = 100;
const MAX_REVISIONS: i64 = 100;
const MAX_REPORTS: usize = 100;

const STUDIO: &str = "/equipe/relatorios/estudio";

/// Where a report that is not saved yet is built.
pub(super) const BLANK: &str = "/equipe/relatorios/estudio/montar";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(BLANK, get(blank).post(create))
        .route(
            "/equipe/relatorios/estudio/{id}/montar",
            get(open).post(change),
        )
        .layer(DefaultBodyLimit::max(MAX_FORM))
        .route(
            questions::TRY,
            axum::routing::post(questions::run_unsaved)
                .layer(DefaultBodyLimit::max(questions::MAX_FORM)),
        )
        .route(
            questions::LIST,
            axum::routing::post(questions::open_number)
                .layer(DefaultBodyLimit::max(questions::MAX_FORM)),
        )
}

/// The report in version 2 of the format, as the blocks have it. Nothing for a query in SQL and
/// for a report of version 1 that tests what a list comes to, which has no block yet and stays
/// in the form.
pub(super) fn in_blocks(t: &I18n, mode: &str, body: &str) -> Option<String> {
    if mode != "blocks" {
        return None;
    }
    if Definition::read(body).is_ok() {
        return Some(body.to_owned());
    }
    let old: studio::Definition = serde_json::from_str(body).ok()?;
    let words = |named| Some(t.get(questions::word(named)));
    let new = serde_json::to_string(&definition::convert(&old, &words).ok()?).ok()?;
    (!new.contains("\"measured\":") && Definition::read(&new).is_ok()).then_some(new)
}

/// Where the blocks of a saved report are.
pub(super) fn address(id: i64) -> String {
    format!("{STUDIO}/{id}/montar")
}

/// Where the form of a saved report with no blocks is. Without the mark, the address of a report
/// that can run leads to its page.
pub(super) fn form_address(id: i64) -> String {
    format!("{STUDIO}?id={id}&form=true")
}

#[derive(Deserialize)]
struct Opening {
    /// An earlier revision to start from. Saving still follows the latest one.
    revision: Option<i64>,
    /// Whether the person comes from saving it.
    #[serde(default)]
    saved: bool,
}

#[derive(Deserialize)]
struct Blocks {
    csrf: String,
    /// The latest revision when the page was opened; 0 for a new report.
    revision: i64,
    name: String,
    definition: String,
    /// A newer revision the person saw and saves over.
    over: Option<i64>,
    /// Whether the blocks come from elsewhere, for the person to check before anything is
    /// saved.
    #[serde(default)]
    check: bool,
}

/// What the page shows.
#[derive(Default)]
pub(super) struct Shown {
    /// 0 for a new report.
    id: i64,
    revision: i64,
    /// The earlier revision the blocks come from.
    source: Option<i64>,
    name: String,
    definition: String,
    /// The title and the revision the blocks were copied from.
    copied: Option<(String, i64)>,
    /// Whether the blocks are not those of the library.
    changed: bool,
    saved: bool,
    refusal: Option<String>,
    /// The revision that came in between, when that is the refusal.
    newer: Option<i64>,
}

impl Shown {
    /// A report that is not from this page, when it has blocks: a template, a copy, a file.
    pub(super) fn unsaved(t: &I18n, input: &Input, copied: Option<(String, i64)>) -> Option<Self> {
        Some(Self {
            id: input.id,
            revision: input.revision,
            source: input.source_revision,
            name: input.name.clone(),
            definition: in_blocks(t, &input.mode, &input.definition)?,
            copied,
            changed: input.id != 0,
            ..Self::default()
        })
    }

    pub(super) fn answer(&self, status: StatusCode, t: &I18n, csrf: &str) -> Response {
        let number = |key, n: i64| t.get_texts(key, &[("revision", &n.to_string())]);
        let action = if self.id == 0 {
            BLANK.to_owned()
        } else {
            address(self.id)
        };
        let page = ReportEditor {
            t,
            csrf,
            action: &action,
            id: (self.id != 0).then_some(self.id),
            revision: self.revision,
            name: &self.name,
            definition: &self.definition,
            source: self.source.map(|n| number("studio-editor-source", n)),
            copied: (self.copied.as_ref()).map(|(name, n)| {
                let places = [("name", name.as_str()), ("revision", &n.to_string())];
                t.get_texts("studio-editor-copied", &places)
            }),
            unsaved: self.changed || self.refusal.is_some(),
            saved: (self.saved).then(|| number("studio-editor-saved", self.revision)),
            refusal: self.refusal.as_deref(),
            newer: self.newer,
        };
        (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
    }
}

/// An empty board.
async fn blank(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match access(&state, &headers).await {
        Ok((session, _)) => {
            Shown::default().answer(StatusCode::OK, &state.inner.i18n, &session.csrf)
        }
        Err(response) => *response,
    }
}

/// The blocks of a report of one's own.
async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(opening): Query<Opening>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let revision = opening.revision;
    let found =
        tokio::task::spawn_blocking(move || reader.history(account.id, id, revision, false));
    let history = match found.await {
        Ok(Ok(Some(history))) => history,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Some(latest) = history.revisions.first().map(|last| last.number) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let draft = history.selected;
    let Some(definition) = in_blocks(&state.inner.i18n, &draft.mode, &draft.body) else {
        return Redirect::to(&form_address(id)).into_response();
    };
    let shown = Shown {
        id,
        revision: latest,
        source: (draft.revision < latest).then_some(draft.revision),
        name: draft.name,
        definition,
        saved: opening.saved && draft.revision == latest,
        ..Shown::default()
    };
    shown.answer(StatusCode::OK, &state.inner.i18n, &session.csrf)
}

/// Saves a new report.
async fn create(
    state: State<AppState>,
    headers: HeaderMap,
    Form(blocks): Form<Blocks>,
) -> Response {
    save(state, headers, 0, blocks).await
}

/// Saves the next revision of a report.
async fn change(
    state: State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(blocks): Form<Blocks>,
) -> Response {
    save(state, headers, id, blocks).await
}

async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    id: i64,
    blocks: Blocks,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &blocks.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if (id == 0) != (blocks.revision == 0) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let draft = Draft {
        id,
        revision: blocks.over.unwrap_or(blocks.revision),
        name: blocks.name.trim().to_owned(),
        mode: "blocks".into(),
        body: blocks.definition,
    };
    if blocks.check && id == 0 {
        let t = &state.inner.i18n;
        let refusal = mistake(&draft);
        let status = refusal.as_ref().map_or(StatusCode::OK, Refusal::status);
        let shown = Shown {
            name: draft.name,
            definition: draft.body,
            changed: true,
            refusal: refusal.map(|one| one.text(t)),
            ..Shown::default()
        };
        return shown.answer(status, t, &session.csrf);
    }
    let sent = draft.clone();
    let refusal = match keep(reader, &account, draft).await {
        Ok(id) => {
            return Redirect::to(&format!("{}?saved=true", address(id))).into_response();
        }
        Err(Refusal::Gone) => return StatusCode::NOT_FOUND.into_response(),
        Err(Refusal::Unavailable) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(refusal) => refusal,
    };
    let t = &state.inner.i18n;
    let shown = Shown {
        id,
        revision: sent.revision,
        name: sent.name,
        definition: sent.body,
        refusal: Some(refusal.text(t)),
        newer: match refusal {
            Refusal::Newer(revision) => Some(revision),
            _ => None,
        },
        ..Shown::default()
    };
    shown.answer(refusal.status(), t, &session.csrf)
}

/// Saves a new report, or the next revision of one, and gives its number or says why not.
pub(super) async fn keep(
    reader: Arc<dyn ReportReader>,
    account: &StaffAccount,
    draft: Draft,
) -> Result<i64, Refusal> {
    let sql = account.permissions.contains(&Permission::ReportSql);
    let owner = account.id;
    let saved = tokio::task::spawn_blocking(move || {
        if let Some(refusal) = mistake(&draft) {
            return Err(refusal);
        }
        (reader.save_draft(owner, draft.clone())).map_err(|error| match error {
            PreviewError::Told(refusal) if of_all(reader.as_ref(), owner, sql, &draft) => {
                Refusal::Told(refusal)
            }
            PreviewError::Refused | PreviewError::Told(_) => {
                why(reader.as_ref(), owner, sql, &draft).unwrap_or(Refusal::Unavailable)
            }
            PreviewError::Unavailable => Refusal::Unavailable,
        })
    });
    saved.await.unwrap_or(Err(Refusal::Unavailable))
}

/// Why a report was not saved.
pub(super) enum Refusal {
    Name,
    TooLong(usize),
    NotAReport,
    Gone,
    Newer(i64),
    SameName,
    Revisions,
    Reports,
    /// Of the institution, whose reports others save too: who is ahead, for one.
    Told(ReportRefusal),
    Other,
    Unavailable,
}

/// What is wrong with the report itself.
fn mistake(draft: &Draft) -> Option<Refusal> {
    if draft.name.is_empty() || draft.name.chars().count() > MAX_NAME {
        Some(Refusal::Name)
    } else if draft.mode == "sql" {
        // Whether a statement can run is for the library to say, which prepares it.
        None
    } else if draft.body.len() > MAX_TEXT {
        Some(Refusal::TooLong(draft.body.len()))
    } else if Definition::read(&draft.body).is_err() {
        Some(Refusal::NotAReport)
    } else {
        None
    }
}

/// Whether the report is of the institution.
fn of_all(reader: &dyn ReportReader, owner: StaffId, sql: bool, draft: &Draft) -> bool {
    let history = reader.history(owner, draft.id, None, sql);
    matches!(history, Ok(Some(history)) if history.of_institution)
}

/// What in the library kept a sound report from being saved. The library says only that it
/// refused, so this looks at what is there now.
fn why(
    reader: &dyn ReportReader,
    owner: StaffId,
    sql: bool,
    draft: &Draft,
) -> Result<Refusal, ReportError> {
    if draft.id != 0 {
        let Some(head) = reader.draft(owner, draft.id, sql)? else {
            return Ok(Refusal::Gone);
        };
        if head.revision != draft.revision {
            return Ok(Refusal::Newer(head.revision));
        }
        if head.revision >= MAX_REVISIONS {
            return Ok(Refusal::Revisions);
        }
    }
    let library = reader.library(owner, sql)?;
    let same =
        |(id, name, ..): &(i64, String, _, _, _, _, _, _)| *id != draft.id && *name == draft.name;
    Ok(if library.iter().any(same) {
        Refusal::SameName
    } else if draft.id == 0 && library.len() >= MAX_REPORTS {
        Refusal::Reports
    } else {
        Refusal::Other
    })
}

impl Refusal {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Name | Self::TooLong(_) | Self::NotAReport => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Gone => StatusCode::NOT_FOUND,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::CONFLICT,
        }
    }

    pub(super) fn text(&self, t: &I18n) -> String {
        let with = |key, places: &[(&str, usize)]| {
            let written: Vec<_> = (places.iter())
                .map(|(place, n)| (*place, n.to_string()))
                .collect();
            let places: Vec<_> = (written.iter())
                .map(|(place, n)| (*place, n.as_str()))
                .collect();
            t.get_texts(key, &places)
        };
        match self {
            Self::Name => with("studio-editor-refused-name", &[("limit", MAX_NAME)]),
            Self::TooLong(size) => with(
                "studio-editor-refused-long",
                &[("size", *size), ("limit", MAX_TEXT)],
            ),
            Self::NotAReport => t.get("studio-editor-refused-invalid"),
            Self::Newer(n) => t.get_texts(
                "studio-editor-refused-newer",
                &[("revision", &n.to_string())],
            ),
            Self::SameName => t.get("studio-editor-refused-same-name"),
            Self::Revisions => t.get("studio-editor-refused-revisions"),
            Self::Reports => with("studio-editor-refused-reports", &[("limit", MAX_REPORTS)]),
            Self::Told(refusal) => institution::why(t, refusal),
            Self::Gone | Self::Other | Self::Unavailable => t.get("studio-editor-refused-other"),
        }
    }
}
