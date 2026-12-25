// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting the Works or the Instances a report lists, each as a deletion of its own, after a
//! preview of them all (docs/specs/catalog/record-bin.md, item 34a).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::batch::MAX_SELECTION;
use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::staff::Permission;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    EmptiedAnswer, EmptiedQuestion, I18n, RecordDeletionPage, RecordsDeletedPage,
};
use serde::Deserialize;

use crate::block_deletion::count;
use crate::family_deletion::{Selection, delete_each, kept, read, several};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where a report sends the numbers of its records.
pub(crate) const CHOSEN: &str = "/equipe/acervo/registros/exclusao";

/// Where the preview is confirmed.
const CONFIRM: &str = "/equipe/acervo/registros/exclusao/confirmar";

/// Largest body: the versions of every block under a whole selection.
const MAX_BODY: usize = 4 * 1024 * 1024;

/// What the pages say of a record that is not as the preview read it.
const CHANGED: &str = "delete-records-changed";

/// The preview and the deletion.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(CHOSEN, post(preview))
        .route(CONFIRM, post(delete).layer(DefaultBodyLimit::max(MAX_BODY)))
}

/// What a report sends: numbers separated by spaces, of Instances or of Works.
#[derive(Debug, Default, Deserialize)]
struct Chosen {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    instances: String,
    #[serde(default)]
    works: String,
}

impl Chosen {
    /// The records, each once; `None` for a number that is not one, for none, for too many,
    /// and for both kinds at once, which the question of item 26 could not cover.
    fn blocks(&self) -> Option<Vec<EntityRef>> {
        let (entity, numbers) = match (self.instances.trim(), self.works.trim()) {
            (numbers, "") => (EntityKind::Instance, numbers),
            ("", numbers) => (EntityKind::Work, numbers),
            _ => return None,
        };
        let mut blocks: Vec<EntityRef> = Vec::new();
        for number in numbers.split_whitespace() {
            let id = number.parse().ok()?;
            let block = EntityRef { entity, id };
            if !blocks.contains(&block) {
                blocks.push(block);
            }
            if blocks.len() > MAX_SELECTION {
                return None;
            }
        }
        (!blocks.is_empty()).then_some(blocks)
    }
}

/// What the preview sends back.
#[derive(Debug, Deserialize)]
struct Confirmed {
    csrf: String,
    /// The deletions, as JSON.
    records: String,
    /// What becomes of the blocks left empty above; nothing when it was not answered.
    #[serde(default)]
    emptied: Option<EmptiedAbove>,
}

/// The person who may delete records, with the token of the page, or the answer that ends the
/// request (item 29).
fn open(
    state: &AppState,
    headers: &HeaderMap,
    token: &str,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !session.identity.can(Permission::DeleteRecords) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::DeleteRecords,
        ])));
    }
    if !tokens_match(&session.csrf, token) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(session)
}

/// `POST /equipe/acervo/registros/exclusao`: what goes and what stays. Nothing is deleted.
async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Chosen>,
) -> Response {
    let session = match open(&state, &headers, &posted.csrf) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let Some(blocks) = posted.blocks() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let may_items = session.identity.can(Permission::DeleteItems);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || read(&*catalog, &blocks, may_items, true)).await;
    let Ok(Ok(selection)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match page(&state.inner.i18n, &session.csrf, &selection) {
        Ok(page) => render(&page),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn page<'a>(
    t: &'a I18n,
    csrf: &'a str,
    selection: &Selection,
) -> Result<RecordDeletionPage<'a>, serde_json::Error> {
    let deletions: Vec<BlockDeletion> = (selection.going.iter())
        .map(|preview| BlockDeletion {
            block: preview.block,
            read: preview.read.clone(),
            with_items: preview.items > 0,
            emptied: None,
        })
        .collect();
    Ok(RecordDeletionPage {
        t,
        csrf,
        action: CONFIRM,
        records: serde_json::to_string(&deletions)?,
        gone: several(t, "delete-records-gone", selection.gone.len()),
        going: selection.going_lines(t),
        also: selection.also_lines(t),
        question: (selection.going.first()).map(|first| question(t, first.block.entity)),
        kept: kept(t, "delete-records-kept", CHANGED, &selection.kept),
        confirm: several(t, "delete-records-confirm", deletions.len()),
    })
}

/// The question of item 26, once for them all. It is always asked: which blocks are left empty
/// is known only as the others of the selection go.
fn question(t: &I18n, of: EntityKind) -> EmptiedQuestion {
    let (legend, answers): (_, &[_]) = if of == EntityKind::Work {
        (
            "delete-records-hub-question",
            &[
                ("Stay", "delete-records-hub-stays"),
                ("Hub", "delete-records-hub-goes"),
            ],
        )
    } else {
        (
            "delete-records-work-question",
            &[
                ("Stay", "delete-records-work-stays"),
                ("Work", "delete-records-work-goes"),
                ("Hub", "delete-records-work-and-hub-go"),
            ],
        )
    };
    EmptiedQuestion {
        legend: t.get(legend),
        answers: (answers.iter())
            .map(|(value, key)| EmptiedAnswer {
                value,
                label: t.get(key),
                disabled: false,
            })
            .collect(),
        why: None,
    }
}

/// `POST /equipe/acervo/registros/exclusao/confirmar`: one `catalog.delete_block` for each
/// record, and what became of them.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Confirmed>,
) -> Response {
    let session = match open(&state, &headers, &posted.csrf) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let (Ok(mut deletions), Some(emptied)) = (
        serde_json::from_str::<Vec<BlockDeletion>>(&posted.records),
        posted.emptied,
    ) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if deletions.is_empty() || deletions.len() > MAX_SELECTION {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if deletions.iter().any(|one| one.with_items) && !session.identity.can(Permission::DeleteItems)
    {
        return crate::refusal::lacks(&[Permission::DeleteItems]);
    }
    for deletion in &mut deletions {
        deletion.emptied = Some(emptied);
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || delete_each(&*editor, &*catalog, actor, deletions))
            .await;
    let Ok(outcome) = outcome else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    render(&RecordsDeletedPage {
        t,
        heading: t.get_numbers("delete-records-done", &[("count", count(outcome.deleted))]),
        lines: outcome.lines(t, "delete-records-left"),
        kept: kept(t, "delete-records-stayed", CHANGED, &outcome.kept),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_of_one_kind_each_once_and_not_too_many() {
        let of = |instances: &str, works: &str| {
            Chosen {
                instances: instances.to_owned(),
                works: works.to_owned(),
                ..Chosen::default()
            }
            .blocks()
            .map(|blocks| {
                blocks
                    .iter()
                    .map(|one| (one.entity, one.id))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            of("3 1 3", ""),
            Some(vec![(EntityKind::Instance, 3), (EntityKind::Instance, 1)])
        );
        assert_eq!(of("", "7"), Some(vec![(EntityKind::Work, 7)]));
        for (instances, works) in [("", ""), ("1", "2"), ("x", ""), ("1 2x", "")] {
            assert_eq!(of(instances, works), None, "{instances:?} {works:?}");
        }
        let many = |n: usize| {
            (1..=n)
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert!(of(&many(MAX_SELECTION), "").is_some());
        assert!(of(&many(MAX_SELECTION + 1), "").is_none());
    }
}
