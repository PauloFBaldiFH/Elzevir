// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a file, which is its History (docs/specs/circulation/offline.md, items 30
//! and 31).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::offline::{
    LineState, LinesAsked, OfflineFileId, OfflineFileView, OfflineLineView,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    I18n, OfflineDoneRow, OfflineFilePage, PastImportProgress, url_encode,
};
use serde::Deserialize;

use super::{
    Desks, LINES, MAX_PAGE, applying, beside, counted, failed, notice, opened, stored_moment, with,
    within,
};
use crate::active_branch::{institution_branches, within_reach};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page of `file`.
pub(super) fn address(file: OfflineFileId) -> String {
    format!("/equipe/circulacao/offline/arquivos/{}", file.0)
}

/// The file `number`, for who works at its branch.
async fn of_reach(
    state: &AppState,
    session: &ActiveSession,
    desks: &Desks,
    number: i64,
) -> Result<OfflineFileView, Response> {
    let read = with(desks, move |port| port.offline_file(OfflineFileId(number)));
    let file = match read.await {
        Ok(Some(file)) => file,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => return Err(failed(&error)),
    };
    within_reach(state, session, file.branch, Permission::OfflineOperations).await?;
    Ok(file)
}

/// The page of the lines.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct PageQuery {
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/offline/arquivos/{file}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let file = match of_reach(&state, &session, &desks, number).await {
        Ok(file) => file,
        Err(response) => return response,
    };
    // Asked before the lines: one that ends in between shows as going on once more.
    let going_on = desks.applying.has(file.branch);
    let asked = query.pagina.unwrap_or(1).clamp(1, MAX_PAGE);
    let id = file.id;
    let read = with(&desks, move |port| {
        let Some(file) = port.offline_file(id)? else {
            return Ok(None);
        };
        let total = usize::try_from(file.new).unwrap_or(usize::MAX);
        let page = within(asked, total, LINES);
        let (lines, total) = port.offline_lines(LinesAsked {
            branch: None,
            file: Some(id),
            states: LineState::ALL,
            offset: (page - 1) * LINES,
            most: LINES,
        })?;
        Ok(Some((file, page, lines, total)))
    });
    let (file, page, lines, total) = match read.await {
        Ok(Some(read)) => read,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let names = institution_branches(&state).await;
    let url = address(id);
    let pages = Links {
        items: crate::item_status::marks_items(&state, &session),
        patrons: crate::patrons::sees_patrons(&session),
    };
    let left = file.count(LineState::Received);
    let count = |count: u64| usize::try_from(count).unwrap_or(usize::MAX);
    render(&OfflineFilePage {
        t,
        csrf: &session.csrf,
        title: t.get_with("offline-file-title", "number", &id.0.to_string()),
        notice: notice(&state, &headers, &session, &url),
        from: vec![
            super::sent(t, &file),
            t.get_with(
                "offline-preview-branch",
                "branch",
                names.get(&file.branch.0).map_or("", String::as_str),
            ),
        ],
        counts: counts(t, &file),
        progress: (left > 0 && going_on).then(|| PastImportProgress {
            done: count(file.new.saturating_sub(left)),
            of: count(file.new),
        }),
        stopped: (left > 0 && !going_on).then(|| counted(t, "offline-stopped", left)),
        total: counted(
            t,
            "offline-file-lines",
            u64::try_from(total).unwrap_or(u64::MAX),
        ),
        rows: lines.iter().map(|line| row(t, line, pages)).collect(),
        turn: beside(page, total, LINES, |page| format!("{url}?pagina={page}")),
        url,
    })
}

/// How many lines the file brought, and what became of them.
fn counts(t: &I18n, file: &OfflineFileView) -> Vec<String> {
    let mut said = vec![counted(t, "offline-file-read", file.read + file.unread)];
    let known = file.read.saturating_sub(file.new);
    for (key, count) in [
        ("offline-file-new", file.new),
        ("offline-file-known", known),
        ("offline-file-unread", file.unread),
    ] {
        if count > 0 {
            said.push(counted(t, key, count));
        }
    }
    said.extend(
        [
            LineState::Applied,
            LineState::Known,
            LineState::Waiting,
            LineState::Discarded,
        ]
        .into_iter()
        .map(|state| (state, file.count(state)))
        .filter(|(_, count)| *count > 0)
        .map(|(state, count)| counted(t, &format!("offline-count-{}", state.as_str()), count)),
    );
    said
}

/// Which pages the operator may open from a line.
#[derive(Clone, Copy)]
pub(super) struct Links {
    pub(super) items: bool,
    pub(super) patrons: bool,
}

impl Links {
    /// The page of the Item with this barcode.
    pub(super) fn item(self, barcode: &str) -> Option<String> {
        (self.items && !barcode.is_empty())
            .then(|| format!("/equipe/circulacao/exemplar?codigo={}", url_encode(barcode)))
    }
}

/// Why the line is where it is.
pub(super) fn details(t: &I18n, line: &OfflineLineView) -> Vec<String> {
    let mut said = match line.state {
        LineState::Waiting => super::waits(t, line),
        _ => line
            .passed
            .iter()
            .map(|rule| t.get(&format!("offline-passed-{}", rule.as_str())))
            .collect(),
    };
    if !line.reason.is_empty() {
        said.push(line.reason.clone());
    }
    if let (Some(when), Some(who), LineState::Discarded) =
        (&line.settled_at, &line.settled_by, line.state)
    {
        let when = stored_moment(t, when);
        said.push(t.get_texts("offline-closed-who", &[("when", &when), ("who", who)]));
    }
    said
}

fn row(t: &I18n, line: &OfflineLineView, links: Links) -> OfflineDoneRow {
    OfflineDoneRow {
        href: (line.state == LineState::Waiting).then(|| super::line::address(line.id)),
        when: crate::patrons::moment_text(t, line.made_at),
        act: super::act(t, line),
        what: super::what(t, line),
        item_url: links.item(&line.barcode).filter(|_| line.item.is_some()),
        patron_url: (line.patron)
            .filter(|_| links.patrons)
            .map(crate::after_post::record_page),
        state: t.get(&format!("offline-state-{}", line.state.as_str())),
        details: details(t, line),
    }
}

/// The button "Go on".
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct GoOn {
    csrf: String,
}

/// `POST /equipe/circulacao/offline/arquivos/{file}`: goes on with what nobody looked at.
pub(super) async fn go_on(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(form): Form<GoOn>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match of_reach(&state, &session, &desks, number).await {
        Ok(file) => {
            applying::start(&state, &desks, session.identity.id, file.branch).await;
            Redirect::to(&address(file.id)).into_response()
        }
        Err(response) => response,
    }
}
