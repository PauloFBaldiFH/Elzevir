// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the library's lists (docs/specs/opac/lists.md, item 9): the lists,
//! one list with its entries, and the forms that change them.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::listing::{CatalogListing, ScanCode};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::record_lists::{
    LibraryList, LibraryListChange, LibraryListCommand, LibraryListOutput, LibraryLists,
    LibraryListsError, ListEntry, ListId, list_mark,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListSort};
use elzevir_web_templates::{
    I18n, LibraryListEntryRow, LibraryListRow, ListSortChoice, Notice, StaffLibraryList,
    StaffLibraryLists,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Where the lists are.
const LISTS: &str = "/equipe/listas";

/// Entries on one staff page of a list.
const PAGE_SIZE: usize = 50;

/// The most barcodes one form adds (item 9).
const MAX_BARCODES: usize = 500;

/// The signed-in operator with the library lists permission and the store, or the answer
/// that ends the request (items 8 and 9).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn LibraryLists>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(lists) = state.library_lists.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::PublicLists) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::PublicLists])));
    }
    Ok((session, lists))
}

/// The staff pages of the library's lists (item 9).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LISTS, get(lists).post(create))
        .route(
            "/equipe/listas/escolha",
            get(crate::library_list_adding::choice),
        )
        .route(
            "/equipe/listas/juntar",
            post(crate::library_list_adding::join),
        )
        .route(
            crate::library_list_adding::CHOSEN,
            post(crate::library_list_adding::chosen),
        )
        .route("/equipe/listas/{id}", get(show).post(change))
        .route("/equipe/listas/{id}/apagar", post(delete))
}

/// Whether the operator may keep the library's lists, for the drawer.
pub(crate) fn keeps_library_lists(state: &AppState, session: &ActiveSession) -> bool {
    state.library_lists.is_some() && session.identity.can(Permission::PublicLists)
}

/// The staff page of list `id`.
pub(crate) fn page_of(id: ListId) -> String {
    format!("{LISTS}/{}", id.0)
}

/// The Fluent key naming `sort`.
const fn sort_key(sort: ListSort) -> &'static str {
    match sort {
        ListSort::Title => "list-sort-title",
        ListSort::Author => "list-sort-author",
        ListSort::PublicationDate => "list-sort-date",
        ListSort::CallNumber => "list-sort-call-number",
        ListSort::DateAdded => "list-sort-added",
    }
}

/// The sorts as a form offers them, `chosen` selected.
pub(crate) fn sort_choices(t: &I18n, chosen: ListSort) -> Vec<ListSortChoice> {
    ListSort::ALL
        .into_iter()
        .map(|sort| ListSortChoice {
            code: sort.code(),
            label: t.get(sort_key(sort)),
            chosen: sort == chosen,
        })
        .collect()
}

/// How many titles, in words.
pub(crate) fn titles(t: &I18n, count: usize) -> String {
    t.get_numbers(
        "library-list-title-count",
        &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
    )
}

/// Sends `change` as the operator, at the server's clock, and then shows or hides the
/// OPAC bar's "Lists" as a list is published or not (item 12).
pub(crate) async fn send(
    state: &AppState,
    lists: Arc<dyn LibraryLists>,
    session: &ActiveSession,
    change: LibraryListChange,
) -> Result<LibraryListOutput, LibraryListsError> {
    let actor = session.identity.id;
    let command = LibraryListCommand {
        change,
        at: Timestamp::now(),
    };
    let inner = Arc::clone(&state.inner);
    tokio::task::spawn_blocking(move || {
        let done = lists.change_library_list(actor, command);
        // Lists that cannot be read keep the bar as it was until the next change.
        if done.is_ok()
            && let Ok(shown) = elzevir_app::opac_lists::any_published(&*lists)
        {
            inner.i18n.set_public_lists(shown);
        }
        done
    })
    .await
    .unwrap_or_else(|error| Err(LibraryListsError::Unavailable(error.to_string())))
}

/// Query string of the lists page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListsParams {
    #[serde(default)]
    apagada: Option<String>,
}

/// `GET /equipe/listas` (item 9).
pub(crate) async fn lists(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListsParams>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = params
        .apagada
        .map(|name| vec![ok(t.get_with("library-list-deleted", "name", &name))])
        .unwrap_or_default();
    lists_page(
        &state,
        &session,
        lists,
        notices,
        String::new(),
        ListSort::Title,
    )
    .await
}

/// The page of lists with `notices` and the new list's form as typed.
async fn lists_page(
    state: &AppState,
    session: &ActiveSession,
    lists: Arc<dyn LibraryLists>,
    notices: Vec<Notice>,
    name: String,
    sort: ListSort,
) -> Response {
    let Ok(Ok(lines)) = tokio::task::spawn_blocking(move || lists.library_lists()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let rows = lines
        .into_iter()
        .map(|line| LibraryListRow {
            href: page_of(line.id),
            name: line.name,
            published: line.published,
            sort: t.get(sort_key(line.sort)),
            entries: titles(t, usize::try_from(line.entries).unwrap_or(usize::MAX)),
        })
        .collect();
    render(&StaffLibraryLists {
        t,
        csrf: &session.csrf,
        notices,
        rows,
        name,
        sorts: sort_choices(t, sort),
    })
}

/// The form of a new list.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct NewList {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sort: String,
}

/// `POST /equipe/listas`: a new list, not yet published (items 9 and 11).
pub(crate) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<NewList>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&posted.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(sort) = ListSort::from_code(&posted.sort) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let refusal = match ListName::parse(&posted.name) {
        Ok(name) => {
            let change = LibraryListChange::Create {
                name,
                sort,
                instances: Vec::new(),
            };
            match send(&state, Arc::clone(&lists), &session, change).await {
                Ok(LibraryListOutput::Saved(list)) => {
                    return Redirect::to(&format!("{}?salvo=1", page_of(list))).into_response();
                }
                Err(LibraryListsError::Refused(refusal)) => t.get(refusal.message_key()),
                Ok(LibraryListOutput::Deleted(_))
                | Err(LibraryListsError::Busy | LibraryListsError::Unavailable(_)) => {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
        Err(refusal) => t.get(refusal.message_key()),
    };
    let mut response = lists_page(
        &state,
        &session,
        lists,
        vec![refused(refusal)],
        posted.name,
        sort,
    )
    .await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of a list's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    salvo: Option<String>,
}

/// Reads list `id`; the answer that ends the request when it is unknown or storage fails.
async fn read(lists: Arc<dyn LibraryLists>, id: ListId) -> Result<LibraryList, Box<Response>> {
    match tokio::task::spawn_blocking(move || lists.library_list(id)).await {
        Ok(Ok(Some(list))) => Ok(list),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `GET /equipe/listas/{id}` (item 9).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let list = match read(lists, ListId(id)).await {
        Ok(list) => list,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("library-list-saved"))])
        .unwrap_or_default();
    let form = ListForm::of(&list);
    list_page(
        &state,
        &session,
        &list,
        params.pagina.unwrap_or(1),
        notices,
        form,
    )
    .await
}

/// What the forms of a list's page show.
struct ListForm {
    name: String,
    sort: ListSort,
    /// The mark of the name and the sort as read.
    read: String,
    barcodes: String,
}

impl ListForm {
    fn of(list: &LibraryList) -> Self {
        Self {
            name: list.name.clone(),
            sort: list.sort,
            read: list_mark(&list.name, list.sort).as_str().to_owned(),
            barcodes: String::new(),
        }
    }
}

/// The rows of `entries`, read from the catalog; a record that cannot be read shows its
/// number only.
async fn entry_rows(state: &AppState, entries: Vec<ListEntry>) -> Vec<LibraryListEntryRow> {
    let catalog: Arc<dyn CatalogReader> = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        entries
            .into_iter()
            .map(|entry| (entry, catalog.instance(entry.instance).ok().flatten()))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    read.into_iter()
        .map(|(entry, instance)| {
            let added = shown(t, entry.added_at.to_zoned(zone.clone()).date());
            let (title, byline, hidden) = instance.map_or_else(
                || (String::new(), String::new(), false),
                |instance| {
                    let byline = instance
                        .contributors
                        .first()
                        .map(|main| main.name.as_str())
                        .into_iter()
                        .chain(instance.date.as_deref())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let hidden = !instance.is_public();
                    (instance.title, byline, hidden)
                },
            );
            LibraryListEntryRow {
                instance: entry.instance.0,
                href: format!("/equipe/acervo/instancia/{}", entry.instance.0),
                title,
                byline,
                hidden,
                added,
            }
        })
        .collect()
}

/// The page of `list` at page `page` (counted from 1).
async fn list_page(
    state: &AppState,
    session: &ActiveSession,
    list: &LibraryList,
    page: usize,
    notices: Vec<Notice>,
    form: ListForm,
) -> Response {
    let pages = list.entries.len().div_ceil(PAGE_SIZE).max(1);
    let page = page.clamp(1, pages);
    let shown_entries = list
        .entries
        .iter()
        .skip((page - 1) * PAGE_SIZE)
        .take(PAGE_SIZE)
        .copied()
        .collect();
    let entries = entry_rows(state, shown_entries).await;
    let t = &state.inner.i18n;
    let action = page_of(list.id);
    let page_link = |number: usize| format!("{action}?pagina={number}");
    let refusal = notices.iter().any(|notice| notice.refused);
    let holding = crate::title_holds::offered(state, session).await.several();
    let mut response = render(&StaffLibraryList {
        holding,
        t,
        csrf: &session.csrf,
        heading: list.name.clone(),
        notices,
        name: form.name,
        sorts: sort_choices(t, form.sort),
        read: form.read,
        published: list.published,
        opac_href: format!("/listas/{}", list.id.0),
        barcodes: form.barcodes,
        entries,
        count: titles(t, list.entries.len()),
        previous: (page > 1).then(|| page_link(page - 1)),
        next: (page < pages).then(|| page_link(page + 1)),
        action,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The Instances of `barcodes` in the order typed, and the barcodes no Item has.
async fn scanned(
    listing: Arc<dyn CatalogListing>,
    barcodes: Vec<String>,
) -> Option<(Vec<InstanceId>, Vec<String>)> {
    tokio::task::spawn_blocking(move || {
        let mut found = Vec::new();
        let mut unknown = Vec::new();
        for barcode in barcodes {
            match listing.scanned(ScanCode::Barcode(&barcode)).ok()? {
                Some(owner) => found.push(owner.instance),
                None => unknown.push(barcode),
            }
        }
        Some((found, unknown))
    })
    .await
    .ok()
    .flatten()
}

/// What a posted form of a list's page asks, once read.
enum Asked {
    /// Name and sort, each sent only when it changed.
    Details {
        name: String,
        sort: ListSort,
        /// The mark of what the form showed; empty when it sent none.
        read: String,
    },
    /// Publish or withdraw.
    Publish(bool),
    /// Add the Items' Instances by barcode.
    Add(String),
    /// Remove these Instances.
    Remove(Vec<InstanceId>),
}

/// Reads the posted pairs; `None` for a form no page sends.
fn asked(pairs: &[(String, String)]) -> Option<Asked> {
    let value = |key: &str| {
        pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    match value("acao")? {
        "dados" => Some(Asked::Details {
            name: value("name")?.to_owned(),
            sort: ListSort::from_code(value("sort")?)?,
            read: value("read").unwrap_or_default().to_owned(),
        }),
        "publicar" => match value("published")? {
            "1" => Some(Asked::Publish(true)),
            "0" => Some(Asked::Publish(false)),
            _ => None,
        },
        "adicionar" => Some(Asked::Add(value("codigos")?.to_owned())),
        "remover" => pairs
            .iter()
            .filter(|(name, _)| name == "registro")
            .map(|(_, value)| value.parse().ok().map(InstanceId))
            .collect::<Option<Vec<_>>>()
            .map(Asked::Remove),
        _ => None,
    }
}

/// The changes `asked` makes to `list`, with what the form shows again and why some
/// cannot be made; `None` when the catalog cannot be read.
async fn planned(
    state: &AppState,
    list: &LibraryList,
    asked: Asked,
    form: &mut ListForm,
    notices: &mut Vec<Notice>,
) -> Option<Vec<LibraryListChange>> {
    let t = &state.inner.i18n;
    let mut changes = Vec::new();
    match asked {
        Asked::Details { name, sort, read } => {
            // The second change is made over the first, so it reads what the first left.
            let mut seen = ReadMark::sent(&read);
            form.read = read;
            if name.trim() != list.name {
                match ListName::parse(&name) {
                    Ok(name) => {
                        let read = seen.take();
                        seen = (read.is_some()).then(|| list_mark(name.as_str(), list.sort));
                        changes.push(LibraryListChange::Rename {
                            list: list.id,
                            name,
                            read,
                        });
                    }
                    Err(refusal) => notices.push(refused(t.get(refusal.message_key()))),
                }
            }
            if sort != list.sort {
                changes.push(LibraryListChange::SetSort {
                    list: list.id,
                    sort,
                    read: seen,
                });
            }
            form.name = name;
            form.sort = sort;
        }
        Asked::Publish(published) => changes.push(LibraryListChange::Publish {
            list: list.id,
            published,
        }),
        Asked::Add(typed) => {
            let barcodes: Vec<String> = typed.split_whitespace().map(str::to_owned).collect();
            if barcodes.len() > MAX_BARCODES {
                notices.push(refused(t.get("library-list-too-many-barcodes")));
                form.barcodes = typed;
            } else {
                let listing = Arc::clone(&state.inner.staff_ports.listing);
                let (found, unknown) = scanned(listing, barcodes).await?;
                if !unknown.is_empty() {
                    notices.push(refused(t.get_with(
                        "library-list-unknown-barcodes",
                        "barcodes",
                        &unknown.join(", "),
                    )));
                    form.barcodes = unknown.join("\n");
                }
                if !found.is_empty() {
                    changes.push(LibraryListChange::Add {
                        list: list.id,
                        instances: found,
                    });
                }
            }
        }
        Asked::Remove(instances) => {
            if !instances.is_empty() {
                changes.push(LibraryListChange::Remove {
                    list: list.id,
                    instances,
                });
            }
        }
    }
    Some(changes)
}

/// `POST /equipe/listas/{id}`: the forms of a list's page (item 9).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let csrf = pairs
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(asked) = asked(&pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let list = match read(Arc::clone(&lists), ListId(id)).await {
        Ok(list) => list,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut form = ListForm::of(&list);
    let mut notices = Vec::new();
    let Some(changes) = planned(&state, &list, asked, &mut form, &mut notices).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if notices.is_empty() || matches!(changes.first(), Some(LibraryListChange::Add { .. })) {
        for change in changes {
            match send(&state, Arc::clone(&lists), &session, change).await {
                Ok(_) => {}
                Err(LibraryListsError::Refused(refusal)) => {
                    notices.push(refused(t.get(refusal.message_key())));
                    break;
                }
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
    }
    if notices.is_empty() {
        return Redirect::to(&format!("{}?salvo=1", page_of(list.id))).into_response();
    }
    let list = match read(lists, list.id).await {
        Ok(list) => list,
        Err(response) => return *response,
    };
    list_page(&state, &session, &list, 1, notices, form).await
}

/// The token of a delete form.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Token {
    #[serde(default)]
    csrf: String,
}

/// `POST /equipe/listas/{id}/apagar`: the list goes; its records stay (item 9).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(token): Form<Token>,
) -> Response {
    let (session, lists) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&token.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let list = match read(Arc::clone(&lists), ListId(id)).await {
        Ok(list) => list,
        Err(response) => return *response,
    };
    match send(
        &state,
        lists,
        &session,
        LibraryListChange::Delete { list: list.id },
    )
    .await
    {
        Ok(LibraryListOutput::Deleted(_)) => {
            let query =
                serde_urlencoded::to_string([("apagada", list.name.as_str())]).unwrap_or_default();
            Redirect::to(&format!("{LISTS}?{query}")).into_response()
        }
        Err(LibraryListsError::Refused(_)) => StatusCode::NOT_FOUND.into_response(),
        Ok(LibraryListOutput::Saved(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
