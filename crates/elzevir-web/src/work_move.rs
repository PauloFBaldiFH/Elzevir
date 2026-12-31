// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving a Work to another Hub or out of its own (docs/specs/catalog/moving.md, items 41 to
//! 43).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::editing::Edit;
use elzevir_app::listing::FamilyHead;
use elzevir_app::work_move::{EmptiedHub, LeftHub, MovingWork, WorkMove};
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::{
    I18n, MoveChoice, MoveEmptiedHub, MoveHubTo, MoveHubView, WorkMoveDialog,
};
use serde::Deserialize;

use crate::bin_pages::title_of;
use crate::block_deletion::number_text;
use crate::editing::{apply, authorize, family_page};
use crate::item_move::{Destination, MAX_QUERY_CHARS};
use crate::new_record::refused;
use crate::record_merging::{choices, chosen};
use crate::{AppState, move_search, render};

/// The destination that takes the Work out of its Hub.
const NO_HUB: &str = "bf:Hub/none";

/// The address of the move.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(
        "/equipe/acervo/obra/{id}/mover",
        get(dialog).post(move_work),
    )
}

/// The move command, as the dialog sends it.
#[derive(Debug, Deserialize)]
struct MoveBody {
    /// The Work's version when the dialog read it.
    version: i64,
    /// The destination Hub; null takes the Work out of its own.
    to: Option<i64>,
    /// What becomes of the emptied Hub; absent when the dialog did not ask.
    #[serde(default)]
    emptied: Option<EmptiedHub>,
}

/// Where the Work would go.
enum Goes {
    Out,
    To(EntityRef, String),
}

/// What the dialog reads before it is drawn.
struct Read {
    work: MovingWork,
    to: Option<Goes>,
    choices: Vec<MoveChoice>,
    problem: Option<&'static str>,
}

const fn hub(id: HubId) -> EntityRef {
    EntityRef {
        entity: EntityKind::Hub,
        id: id.0,
    }
}

/// `GET /equipe/acervo/obra/{id}/mover?para=…`: the body of the dialog.
async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(destination): Query<Destination>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let query: String = destination
        .para
        .trim()
        .chars()
        .take(MAX_QUERY_CHARS)
        .collect();
    let (shared, text) = (state.clone(), query.clone());
    let read = tokio::task::spawn_blocking(move || read(&shared, WorkId(id), &text)).await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(read) = read else {
        return (StatusCode::NOT_FOUND, "no such work").into_response();
    };
    render(&view(&state.inner.i18n, read, query))
}

/// The Work and where `query` says it goes; `None` when the Work is gone.
fn read(state: &AppState, work: WorkId, query: &str) -> Result<Option<Read>, CatalogReadError> {
    let catalog = &*state.inner.opac.catalog;
    let Some(work) = catalog.moving_work(work)? else {
        return Ok(None);
    };
    let own = work.from.as_ref().map(|from| from.hub);
    let mut read = Read {
        work,
        to: None,
        choices: Vec::new(),
        problem: None,
    };
    if query == NO_HUB {
        read.problem = own.is_none().then_some("work-move-already-there");
        read.to = Some(Goes::Out);
    } else if !query.is_empty() {
        if let Some(to) = chosen(state, EntityKind::Hub, query)? {
            let title = title_of(catalog, to)?;
            if title.is_empty() {
                read.problem = Some("work-move-not-found");
            } else {
                read.problem = (own.map(hub) == Some(to)).then_some("work-move-already-there");
                read.to = Some(Goes::To(to, title));
            }
        } else {
            // No Hub has the number zero: a Work in none leaves no Hub out of the choices.
            read.choices = choices(state, hub(own.unwrap_or(HubId(0))), query)?;
            if read.choices.is_empty() {
                read.problem = Some(why_none(state, query)?);
            }
        }
    }
    Ok(Some(read))
}

/// Why the words lead to no Hub: they find nothing, or only Works that are in none or in the
/// one the Work is in.
fn why_none(state: &AppState, query: &str) -> Result<&'static str, CatalogReadError> {
    let found = move_search::hits(&*state.inner.opac.index, query)?;
    Ok(if found.is_empty() {
        "work-move-not-found"
    } else {
        "work-move-no-hub"
    })
}

fn view(t: &I18n, read: Read, query: String) -> WorkMoveDialog<'_> {
    let Read {
        work,
        to,
        choices,
        problem,
    } = read;
    let named = |block: EntityRef, title: String| MoveHubView {
        id: block.id,
        title,
        number: number_text(t, block),
    };
    let family = to.as_ref().map(|to| {
        family_page(match to {
            Goes::Out => FamilyHead::Work(work.work),
            Goes::To(to, _) => FamilyHead::Hub(HubId(to.id)),
        })
    });
    WorkMoveDialog {
        t,
        work: work.work.0,
        version: work.version,
        title: work.title,
        agent: work.agent,
        emptied: work
            .from
            .as_ref()
            .filter(|from| from.last && to.is_some() && problem.is_none())
            .map(|from| emptied(t, from)),
        from: work.from.map(|from| named(hub(from.hub), from.title)),
        to: to.map(|to| match to {
            Goes::Out => MoveHubTo::Out,
            Goes::To(to, title) => MoveHubTo::Hub(named(to, title)),
        }),
        family,
        query,
        problem: problem.map(|key| t.get(key)),
        choices,
    }
}

/// The question about the Hub that the move leaves without Works (item 42).
fn emptied(t: &I18n, from: &LeftHub) -> MoveEmptiedHub {
    MoveEmptiedHub {
        question: t.get_with("delete-block-hub-emptied", "title", &from.title),
        kept: from
            .kept_by
            .as_ref()
            .map(|by| t.get_with("delete-block-hub-kept", "title", &by.title)),
    }
}

/// `POST /equipe/acervo/obra/{id}/mover`: `catalog.move_work`.
async fn move_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MoveBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let movement = WorkMove {
        work: WorkId(id),
        version: body.version,
        to: body.to.map(HubId),
        emptied: body.emptied.unwrap_or(EmptiedHub::Keep),
    };
    apply(&state, &session, Edit::MoveWork(movement)).await
}
