// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a merge of authorities from the notice, the History and its page, in words
//! (docs/specs/catalog/authority-merge.md, items 60 and 61).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{
    AuthoritiesApart, AuthorityUnmergeRefusal, KeptAuthorityMerge, UndoAuthorityMerge,
};
use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::cords::Block;
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::history::HistoryReader;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{I18n, UndoPage};

use crate::block_deletion::count;
use crate::undoing::{self, Outcome};
use crate::{AppState, render};

/// The page that undoes `undo`.
pub(crate) fn address(undo: UndoAuthorityMerge) -> String {
    let removed = match undo.removed {
        LinkedAuthority::Agent(agent) => Block::Agent(agent),
        LinkedAuthority::Subject(subject) => Block::Subject(subject),
    };
    format!("{}/{}", undoing::address(undo.merge), removed.name())
}

/// The merge a command has just made, to be offered undone.
pub(crate) const fn made(output: &CatalogOutput) -> Option<UndoAuthorityMerge> {
    match output {
        CatalogOutput::AuthoritiesMerged { entry, removed, .. } => Some(UndoAuthorityMerge {
            merge: *entry,
            removed: *removed,
        }),
        _ => None,
    }
}

fn named(merge: i64, removed: &str) -> Option<UndoAuthorityMerge> {
    let removed = match Block::from_name(removed)? {
        Block::Agent(agent) => LinkedAuthority::Agent(agent),
        Block::Subject(subject) => LinkedAuthority::Subject(subject),
        _ => return None,
    };
    Some(UndoAuthorityMerge { merge, removed })
}

/// `GET /equipe/acervo/desfazer/{save}/{removed}`: what would go back.
pub(crate) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((merge, removed)): Path<(i64, String)>,
) -> Response {
    let session = match undoing::admitted(&state, &headers) {
        Ok(session) => session,
        Err(answer) => return *answer,
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let Some(undo) = named(merge, &removed) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let history = Arc::clone(&state.inner.staff_ports.history);
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, CatalogReadError>((history.authority_merge(undo)?, history.save(merge)?))
    })
    .await;
    let t = &state.inner.i18n;
    let (kept, entry) = match read {
        Ok(Ok((kept, Some(entry)))) => (kept, entry),
        Ok(Ok((_, None))) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    render(&UndoPage {
        t,
        hint: t.get("undo-authority-hint"),
        csrf: &session.csrf,
        endpoint: address(undo),
        about: undoing::about(t, &entry),
        more: None,
        kept: kept.map_or_else(Vec::new, |merge| goes_back(t, &merge)),
    })
}

fn goes_back(t: &I18n, merge: &KeptAuthorityMerge) -> Vec<String> {
    vec![
        t.get_texts(
            "undo-authority-back",
            &[("removed", &merge.removed.1), ("kept", &merge.kept.1)],
        ),
        t.get_numbers("undo-authority-works", &[("count", count(merge.works))]),
    ]
}

/// `POST /equipe/acervo/desfazer/{save}/{removed}`: `catalog.undo_authority_merge`.
pub(crate) async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((merge, removed)): Path<(i64, String)>,
    body: Bytes,
) -> Response {
    let Some(undo) = named(merge, &removed) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    undoing::undoing(&state, &headers, &body, move |t, ports, session| {
        if !session.identity.can(Permission::Cataloguing) {
            return Err(StatusCode::FORBIDDEN);
        }
        run(t, ports.editor, ports.history, session.identity.id, undo)
    })
    .await
}

fn run(
    t: &I18n,
    editor: &dyn CatalogEditor,
    history: &dyn HistoryReader,
    actor: StaffId,
    undo: UndoAuthorityMerge,
) -> Result<Outcome, StatusCode> {
    let merge = history
        .authority_merge(undo)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match editor.apply(actor, Edit::UndoAuthorityMerge(undo)) {
        Ok(CatalogOutput::AuthoritiesApart(apart)) => Ok(undone(t, merge.as_ref(), &apart)),
        Ok(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
        Err(EditFailed::Refused(CatalogRefusal::AuthorityUnmerge(refusal))) => {
            Ok(refused(t, &refusal))
        }
        Err(EditFailed::Refused(_)) => Err(StatusCode::CONFLICT),
        Err(EditFailed::Busy | EditFailed::Unavailable(_)) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn undone(t: &I18n, merge: Option<&KeptAuthorityMerge>, apart: &AuthoritiesApart) -> Outcome {
    let heading = merge.map_or("", |merge| merge.removed.1.as_str());
    let mut lines = vec![t.get_numbers(
        "undo-authority-named",
        &[("count", count(apart.works.len()))],
    )];
    if apart.left > 0 {
        lines.push(t.get_numbers("undo-authority-left", &[("count", count(apart.left))]));
    }
    Outcome {
        done: true,
        said: t.get_with("undo-authority-done", "heading", heading),
        lines,
        ..Outcome::default()
    }
}

fn refused(t: &I18n, refusal: &AuthorityUnmergeRefusal) -> Outcome {
    let (said, lines) = match refusal {
        AuthorityUnmergeRefusal::Unknown => ("undo-authority-nothing", Vec::new()),
        AuthorityUnmergeRefusal::KeptMerged(into) => (
            "undo-merge-refused",
            vec![t.get_with("undo-authority-kept-merged", "heading", into)],
        ),
        AuthorityUnmergeRefusal::Later(removed) => (
            "undo-merge-refused",
            vec![t.get_with("undo-authority-later", "heading", removed)],
        ),
        AuthorityUnmergeRefusal::HeadingTaken { heading, other } => (
            "undo-merge-refused",
            vec![undoing::heading_taken(t, heading, *other)],
        ),
    };
    Outcome {
        said: t.get(said),
        lines,
        ..Outcome::default()
    }
}
