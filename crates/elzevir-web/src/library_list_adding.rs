// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding to the library's lists from the staff catalog (docs/specs/opac/lists.md,
//! item 10): an Instance from its card, or every Instance of the families selected in
//! the listing, or that a report lists, joins an existing list or a new one.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Json};
use elzevir_app::batch::{instances_of, selection};
use elzevir_app::record_lists::{
    LibraryListChange, LibraryListLine, LibraryListOutput, LibraryLists, LibraryListsError, ListId,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListRefusal, ListSort};
use elzevir_web_templates::{LibraryListChoice, LibraryListOption, StaffLibraryListAdding};
use serde::Deserialize;
use serde_json::json;

use crate::editing::CSRF_HEADER;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where a report sends the numbers of its Instances (item 10).
pub(crate) const CHOSEN: &str = "/equipe/listas/titulos";

/// The operator with the library lists permission and the store, for a script's request:
/// a status code instead of a redirect.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn LibraryLists>), StatusCode> {
    let session = current_session(state, headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let lists = state.library_lists.clone().ok_or(StatusCode::NOT_FOUND)?;
    if !session.identity.can(Permission::PublicLists) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok((session, lists))
}

/// Reads the library's lists, in name order.
async fn lines(lists: Arc<dyn LibraryLists>) -> Option<Vec<LibraryListLine>> {
    tokio::task::spawn_blocking(move || lists.library_lists())
        .await
        .ok()?
        .ok()
}

/// The lists as a form offers them.
fn options(lines: Vec<LibraryListLine>) -> Vec<LibraryListOption> {
    (lines.into_iter())
        .map(|line| LibraryListOption {
            id: line.id.0,
            name: line.name,
        })
        .collect()
}

/// `GET /equipe/listas/escolha`: the adding dialog with the library's lists (item 10).
pub(crate) async fn choice(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let lists = match opened(&state, &headers) {
        Ok((_, lists)) => lists,
        Err(status) => return status.into_response(),
    };
    let Some(lines) = lines(lists).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    render(&LibraryListChoice {
        t: &state.inner.i18n,
        lists: options(lines),
    })
}

/// What the adding dialog sends: the list, or a new list's name, and either the selected
/// families or one Instance.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct JoinBody {
    /// The list joined; none creates a list named `name`.
    #[serde(default)]
    list: Option<i64>,
    #[serde(default)]
    name: String,
    /// The selected families, as the listing names them.
    #[serde(default)]
    heads: Vec<String>,
    /// The Instance of a card.
    #[serde(default)]
    instance: Option<i64>,
}

/// An answer the dialog shows, with the list's page when it was saved.
fn answer(status: StatusCode, message: &str, url: Option<&str>) -> Response {
    (status, Json(json!({ "message": message, "url": url }))).into_response()
}

/// The Instances `body` names: every Instance of the selected families, family by family
/// in listing order, or the card's one; `None` when it names neither.
async fn instances(state: &AppState, body: &JoinBody) -> Result<Vec<InstanceId>, StatusCode> {
    let heads = selection(body.heads.iter().map(String::as_str));
    if heads.is_empty() {
        return body
            .instance
            .map(|id| vec![InstanceId(id)])
            .ok_or(StatusCode::BAD_REQUEST);
    }
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    match tokio::task::spawn_blocking(move || instances_of(&*listing, &heads)).await {
        Ok(Ok(instances)) => Ok(instances),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// The command that adds `instances` to `list`, or to a new list called `name`.
fn adding(
    list: Option<i64>,
    name: &str,
    instances: Vec<InstanceId>,
) -> Result<LibraryListChange, ListRefusal> {
    Ok(match list {
        Some(list) => LibraryListChange::Add {
            list: ListId(list),
            instances,
        },
        None => LibraryListChange::Create {
            name: ListName::parse(name)?,
            sort: ListSort::default(),
            instances,
        },
    })
}

/// `POST /equipe/listas/juntar`: an Instance, or the selected families, added to a
/// library list or to a new one, which stays unpublished (items 10 and 11).
pub(crate) async fn join(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<JoinBody>,
) -> Response {
    let (session, lists) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(status) => return status.into_response(),
    };
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !tokens_match(&session.csrf, token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let instances = match instances(&state, &body).await {
        Ok(instances) => instances,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let change = match adding(body.list, &body.name, instances) {
        Ok(change) => change,
        Err(refusal) => {
            let message = t.get(refusal.message_key());
            return answer(StatusCode::UNPROCESSABLE_ENTITY, &message, None);
        }
    };
    match crate::library_lists::send(&state, Arc::clone(&lists), &session, change).await {
        Ok(LibraryListOutput::Saved(list)) => saved(&state, lists, list).await,
        Err(LibraryListsError::Refused(refusal)) => answer(
            StatusCode::UNPROCESSABLE_ENTITY,
            &t.get(refusal.message_key()),
            None,
        ),
        Ok(LibraryListOutput::Deleted(_))
        | Err(LibraryListsError::Busy | LibraryListsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The answer to a saved list: its name and how many titles it holds now.
async fn saved(state: &AppState, lists: Arc<dyn LibraryLists>, list: ListId) -> Response {
    let line = lines(lists)
        .await
        .and_then(|lines| lines.into_iter().find(|line| line.id == list));
    let t = &state.inner.i18n;
    let message = line.map_or_else(
        || t.get("library-list-saved"),
        |line| {
            t.get_count_and_texts(
                "library-list-join-done",
                ("count", u64::from(line.entries)),
                &[("name", &line.name)],
            )
        },
    );
    answer(
        StatusCode::OK,
        &message,
        Some(&crate::library_lists::page_of(list)),
    )
}

/// What a report sends, and what the page sends back with a list chosen.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Chosen {
    #[serde(default)]
    csrf: String,
    /// The numbers of the Instances, separated by spaces.
    #[serde(default)]
    instances: String,
    /// A list's number, or `new` for one called `name`; nothing while none was chosen.
    #[serde(default)]
    list: String,
    #[serde(default)]
    name: String,
}

/// `POST /equipe/listas/titulos`: the Instances a report lists, with the lists to choose
/// from; with one chosen, adds them and opens it (items 10 and 11).
pub(crate) async fn chosen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Chosen>,
) -> Response {
    let (session, lists) = match crate::library_lists::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let instances: Result<Vec<_>, _> = (posted.instances.split_whitespace())
        .map(|one| one.parse().map(InstanceId))
        .collect();
    let list = match posted.list.as_str() {
        "" | "new" => Ok(None),
        list => list.parse().map(Some),
    };
    let (Ok(instances), Ok(list)) = (instances, list) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if instances.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let t = &state.inner.i18n;
    let count = crate::library_lists::titles(t, instances.len());
    let refusal = if posted.list.is_empty() {
        None
    } else {
        match adding(list, &posted.name, instances) {
            Err(refusal) => Some(refusal.message_key()),
            Ok(change) => {
                match crate::library_lists::send(&state, Arc::clone(&lists), &session, change).await
                {
                    Ok(LibraryListOutput::Saved(list)) => {
                        let page = crate::library_lists::page_of(list);
                        return Redirect::to(&format!("{page}?salvo=1")).into_response();
                    }
                    Err(LibraryListsError::Refused(refusal)) => Some(refusal.message_key()),
                    Ok(LibraryListOutput::Deleted(_))
                    | Err(LibraryListsError::Busy | LibraryListsError::Unavailable(_)) => {
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                }
            }
        }
    };
    let Some(lines) = lines(lists).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let status = if refusal.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let page = StaffLibraryListAdding {
        t,
        csrf: &session.csrf,
        action: CHOSEN,
        instances: posted.instances,
        count,
        lists: options(lines),
        chosen: list,
        name: posted.name,
        refusal: refusal.map(|key| t.get(key)),
    };
    (status, render(&page)).into_response()
}
