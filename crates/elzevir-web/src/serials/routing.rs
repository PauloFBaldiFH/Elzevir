// SPDX-License-Identifier: GPL-3.0-or-later
//! A subscription's routing list page (docs/specs/serials/routing-lists.md, items 7 to
//! 10): the patrons who read its issues in order, the note, and the forms that change
//! them. The page shows patron data, so it lives on its own route and asks for the
//! routing permission; addresses carry counts only, never a name or card number.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::card_batches::{CardList, CardListRefusal, MAX_LINES};
use elzevir_app::routing_lists::{
    RoutingChange, RoutingList, RoutingListCommand, RoutingListOutput, RoutingListRefusal,
    RoutingLists, RoutingListsError, typed_moves,
};
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, Notice, RoutingRow, StaffRoutingList};
use serde::Deserialize;

use super::subscription_page::{Read, read};
use super::subscriptions::{LIST, open};
use crate::circulation::{ok, refused};
use crate::patron_sight::Elsewhere;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The `feito` value after "Save".
const SAVED: &str = "salva";
/// The `feito` value after "Remove".
const REMOVED: &str = "removido";
/// The `feito` value after "Delete the list".
const DELETED: &str = "apagada";
/// The `feito` value after adding patrons.
const ADDED: &str = "adicionados";

/// The routing list page's route and its slip's (items 8 and 12).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/periodicos/assinaturas/{id}/circulacao",
            get(page).post(change),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/circulacao/guia",
            get(super::routing_slip::slip).post(super::routing_slip::print_with_holds),
        )
}

/// The routing list page of subscription `id` (item 8).
pub(super) fn routing_url(id: SubscriptionId) -> String {
    format!("{LIST}/{}/circulacao", id.0)
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The subscription page's link: "Routing list (N)", or "Create routing list" when no one
/// is on it, while the setting is on and for staff who may keep lists (item 8).
pub(super) async fn subscription_link(
    state: &AppState,
    session: &ActiveSession,
    id: SubscriptionId,
) -> Option<(String, String)> {
    if !state.technical().routing_lists().value || !session.identity.can(Permission::RoutingLists) {
        return None;
    }
    let lists = Arc::clone(state.routing_lists.as_ref()?);
    // An unreadable list leaves the page without the link.
    let list = tokio::task::spawn_blocking(move || lists.routing_list(id))
        .await
        .ok()?
        .ok()?;
    let t = &state.inner.i18n;
    let label = if list.patrons.is_empty() {
        t.get("subscription-routing-create")
    } else {
        t.get_numbers(
            "subscription-routing-list",
            &[("count", number(list.patrons.len()))],
        )
    };
    Some((routing_url(id), label))
}

/// The link to the routing list the arrived issue goes round, for the same staff, when
/// someone is on it (receiving.md, item 41).
pub(super) async fn kept_list(
    state: &AppState,
    session: &ActiveSession,
    id: SubscriptionId,
) -> Option<(String, String)> {
    let link = subscription_link(state, session, id).await?;
    let none = state.inner.i18n.get("subscription-routing-create");
    (link.1 != none).then_some(link)
}

/// Whether the operator may open a subscription's routing list, as `opened` checks it:
/// the subscriptions' test, the setting on, the lists connected and their permission.
pub(crate) fn keeps_routing_lists(state: &AppState, session: &ActiveSession) -> bool {
    super::subscriptions::sees_subscriptions(state, session)
        && state.technical().routing_lists().value
        && state.routing_lists.is_some()
        && session.identity.can(Permission::RoutingLists)
}

/// The signed-in staff member who may keep routing lists, the subscription and the port,
/// or the answer that ends the request (items 6 and 7).
pub(super) async fn opened(
    state: &AppState,
    headers: &HeaderMap,
    id: &str,
) -> Result<(ActiveSession, Read, Arc<dyn RoutingLists>), Box<Response>> {
    let (session, ports) = open(state, headers)?;
    // Turned off, the lists are kept but their pages are not there (item 7).
    let (true, Some(lists)) = (
        state.technical().routing_lists().value,
        state.routing_lists.clone(),
    ) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::RoutingLists) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::RoutingLists])));
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    match read(state, ports, id).await {
        Ok(Some(found)) => Ok((session, found, lists)),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(()) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// The list of `subscription`, or the answer when it cannot be read.
async fn list_of(
    lists: &Arc<dyn RoutingLists>,
    subscription: SubscriptionId,
) -> Result<RoutingList, Box<Response>> {
    let lists = Arc::clone(lists);
    match tokio::task::spawn_blocking(move || lists.routing_list(subscription)).await {
        Ok(Ok(list)) => Ok(list),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// What the page shows besides the list as stored.
#[derive(Default)]
struct Shown {
    notices: Vec<Notice>,
    /// The note as typed, when a refusal keeps it.
    note: Option<String>,
    /// The card numbers that found no patron, kept in the box.
    cards: String,
    confirm_delete: bool,
}

/// The page, with `shown`; a refusal among the notices answers 422.
async fn page_with(
    state: &AppState,
    session: &ActiveSession,
    found: &Read,
    lists: &Arc<dyn RoutingLists>,
    shown: Shown,
) -> Response {
    let id = found.line.subscription.id;
    let list = match list_of(lists, id).await {
        Ok(list) => list,
        Err(response) => return *response,
    };
    let named = list.patrons.iter().map(|patron| patron.patron).collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let status = if shown.notices.iter().any(|notice| notice.refused) {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let rows = list
        .patrons
        .iter()
        .zip(1..)
        .map(|(patron, position)| RoutingRow {
            patron: patron.patron.0,
            position,
            name: elsewhere.words(patron.patron).map_or_else(
                || {
                    format!("{} {}", patron.given_names, patron.surname)
                        .trim()
                        .to_owned()
                },
                str::to_owned,
            ),
            card: elsewhere.card(patron.patron, patron.card.clone()),
            home_branch: patron.home_branch.clone(),
        })
        .collect();
    let body = render(&StaffRoutingList {
        t,
        csrf: &session.csrf,
        heading: t.get_with("routing-list-title", "title", &found.line.title),
        back: format!("{LIST}/{}", id.0),
        action: routing_url(id),
        row_version: list.row_version,
        notices: shown.notices,
        rows,
        note: shown.note.or(list.note).unwrap_or_default(),
        cards: shown.cards,
        confirm_delete: shown.confirm_delete,
        slip: (
            super::routing_slip::slip_url(&routing_url(id)),
            super::routing_slip::slip_choices(state, found).await,
        ),
        holds: state.technical().routing_adds_holds().value,
    });
    (status, body).into_response()
}

/// The page with why a change elsewhere was refused: the slip's holds (item 15).
pub(super) async fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    found: &Read,
    lists: &Arc<dyn RoutingLists>,
    refusal: RoutingListRefusal,
) -> Response {
    let shown = Shown {
        notices: vec![refused(state.inner.i18n.get(refusal.message_key()))],
        ..Shown::default()
    };
    page_with(state, session, found, lists, shown).await
}

/// What the page's address says the last change did.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    feito: Option<String>,
    /// How many patrons joined.
    n: Option<usize>,
    /// How many were on the list already.
    ja: Option<usize>,
}

/// What the last change did, in words.
fn done_notices(t: &I18n, params: &PageParams) -> Vec<Notice> {
    let key = match params.feito.as_deref() {
        Some(SAVED) => "routing-list-saved",
        Some(REMOVED) => "routing-list-removed",
        Some(DELETED) => "routing-list-deleted",
        Some(ADDED) => {
            return added_notices(t, params.n.unwrap_or(0), params.ja.unwrap_or(0), 0);
        }
        _ => return Vec::new(),
    };
    vec![ok(t.get(key))]
}

/// "3 patrons were added", with those already there and the numbers that found no one.
fn added_notices(t: &I18n, joined: usize, already: usize, not_found: usize) -> Vec<Notice> {
    let mut notices = vec![ok(
        t.get_numbers("routing-list-added", &[("count", number(joined))])
    )];
    if already > 0 {
        notices.push(ok(
            t.get_numbers("routing-list-already", &[("count", number(already))])
        ));
    }
    if not_found > 0 {
        notices.push(refused(t.get_numbers(
            "routing-list-not-found",
            &[("count", number(not_found))],
        )));
    }
    notices
}

/// `GET /equipe/periodicos/assinaturas/{id}/circulacao` (items 8 and 9).
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, found, lists) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let shown = Shown {
        notices: done_notices(&state.inner.i18n, &params),
        ..Shown::default()
    };
    page_with(&state, &session, &found, &lists, shown).await
}

/// The page's forms as posted: every field by name, since each position box is named by
/// its patron.
struct Posted {
    csrf: String,
    row_version: i64,
    action: String,
    remove: Option<PatronId>,
    note: String,
    cards: String,
    positions: Vec<(PatronId, String)>,
}

impl Posted {
    fn of(fields: Vec<(String, String)>) -> Self {
        let mut posted = Self {
            csrf: String::new(),
            row_version: 0,
            action: String::new(),
            remove: None,
            note: String::new(),
            cards: String::new(),
            positions: Vec::new(),
        };
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "row_version" => posted.row_version = value.trim().parse().unwrap_or(-1),
                "acao" => posted.action = value,
                "remover" => posted.remove = value.trim().parse().ok().map(PatronId),
                "nota" => posted.note = value,
                "cartoes" => posted.cards = value,
                _ => {
                    let patron = name.strip_prefix("posicao-").and_then(|id| id.parse().ok());
                    if let Some(patron) = patron {
                        posted.positions.push((PatronId(patron), value));
                    }
                }
            }
        }
        posted
    }
}

/// `POST /equipe/periodicos/assinaturas/{id}/circulacao`: "Save", "Remove", "Delete the
/// list" (after a confirmation) or adding card numbers (items 2 to 5, 9 and 10).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, found, lists) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = Posted::of(fields);
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let page = Page {
        state: &state,
        session: &session,
        found: &found,
        lists: &lists,
    };
    if let Some(patron) = posted.remove {
        return page
            .send(&posted, RoutingChange::Remove(patron), REMOVED)
            .await;
    }
    match posted.action.as_str() {
        "salvar" => {
            let list = match list_of(&lists, found.line.subscription.id).await {
                Ok(list) => list,
                Err(response) => return *response,
            };
            let order: Vec<PatronId> = list.patrons.iter().map(|it| it.patron).collect();
            let typed: Vec<(PatronId, &str)> = posted
                .positions
                .iter()
                .map(|(patron, text)| (*patron, text.as_str()))
                .collect();
            let save = RoutingChange::Save {
                moves: typed_moves(&order, &typed),
                note: posted.note.clone(),
            };
            page.send(&posted, save, SAVED).await
        }
        "apagar" => {
            let shown = Shown {
                confirm_delete: true,
                ..Shown::default()
            };
            page_with(&state, &session, &found, &lists, shown).await
        }
        "apagar-sim" => page.send(&posted, RoutingChange::Delete, DELETED).await,
        "adicionar" => page.add(&posted).await,
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// The request a change answers.
struct Page<'a> {
    state: &'a AppState,
    session: &'a ActiveSession,
    found: &'a Read,
    lists: &'a Arc<dyn RoutingLists>,
}

impl Page<'_> {
    /// Sends `change` with the version posted.
    async fn submit(
        &self,
        posted: &Posted,
        change: RoutingChange,
    ) -> Result<Result<RoutingListOutput, RoutingListRefusal>, Response> {
        let lists = Arc::clone(self.lists);
        let actor = self.session.identity.id;
        let command = RoutingListCommand {
            subscription: self.found.line.subscription.id,
            row_version: posted.row_version,
            change,
        };
        match tokio::task::spawn_blocking(move || lists.change_routing_list(actor, command)).await {
            Ok(Ok(output)) => Ok(Ok(output)),
            Ok(Err(RoutingListsError::Refused(RoutingListRefusal::UnknownSubscription(_)))) => {
                Err(StatusCode::NOT_FOUND.into_response())
            }
            Ok(Err(RoutingListsError::Refused(refusal))) => Ok(Err(refusal)),
            Ok(Err(RoutingListsError::Busy)) => {
                Err((StatusCode::SERVICE_UNAVAILABLE, "busy").into_response())
            }
            _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
        }
    }

    /// The page as it is now, with why a change was refused and what was typed.
    async fn refused_page(&self, refusal: RoutingListRefusal, mut shown: Shown) -> Response {
        let t = &self.state.inner.i18n;
        shown.notices.push(refused(t.get(refusal.message_key())));
        page_with(self.state, self.session, self.found, self.lists, shown).await
    }

    /// Sends `change` and goes back to the page saying `done`, or shows why it was
    /// refused, with the note as typed.
    async fn send(&self, posted: &Posted, change: RoutingChange, done: &str) -> Response {
        match self.submit(posted, change).await {
            Ok(Ok(_)) => {
                let id = self.found.line.subscription.id;
                Redirect::to(&format!("{}?feito={done}", routing_url(id))).into_response()
            }
            Ok(Err(refusal)) => {
                let shown = Shown {
                    note: Some(posted.note.clone()),
                    ..Shown::default()
                };
                self.refused_page(refusal, shown).await
            }
            Err(response) => response,
        }
    }

    /// Adds the patrons the card numbers find, in the order typed; the numbers that find
    /// no one stay in the box (item 2).
    async fn add(&self, posted: &Posted) -> Response {
        let t = &self.state.inner.i18n;
        let list = match CardList::read(&posted.cards) {
            Ok(list) => list,
            Err(refusal) => {
                let text = match refusal {
                    CardListRefusal::Empty => t.get("card-batch-error-empty-list"),
                    CardListRefusal::TooManyLines(lines) => t.get_numbers(
                        "card-batch-error-too-many-lines",
                        &[("lines", number(lines)), ("limit", number(MAX_LINES))],
                    ),
                };
                return self.shown(vec![refused(text)], posted.cards.clone()).await;
            }
        };
        let Some(batches) = self.state.card_batches.clone() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let numbers = list.numbers.clone();
        let actor = self.session.identity.id;
        let Ok(Ok(answered)) =
            tokio::task::spawn_blocking(move || batches.patrons_by_card(actor, &numbers)).await
        else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let mut patrons = Vec::new();
        let mut not_found = Vec::new();
        for (number, patron) in list.numbers.iter().zip(answered) {
            match patron {
                Some(patron) => patrons.push(patron),
                None => not_found.push(number.as_str()),
            }
        }
        let kept = not_found.join("\n");
        if patrons.is_empty() {
            return self
                .shown(added_notices(t, 0, 0, not_found.len()), kept)
                .await;
        }
        match self.submit(posted, RoutingChange::Add(patrons)).await {
            Ok(Ok(output)) if not_found.is_empty() => {
                let id = self.found.line.subscription.id;
                let page = format!(
                    "{}?feito={ADDED}&n={}&ja={}",
                    routing_url(id),
                    output.joined,
                    output.already
                );
                Redirect::to(&page).into_response()
            }
            Ok(Ok(output)) => {
                let notices = added_notices(t, output.joined, output.already, not_found.len());
                self.shown(notices, kept).await
            }
            Ok(Err(refusal)) => {
                let shown = Shown {
                    cards: posted.cards.clone(),
                    ..Shown::default()
                };
                self.refused_page(refusal, shown).await
            }
            Err(response) => response,
        }
    }

    /// The page with `notices` and `cards` in the box.
    async fn shown(&self, notices: Vec<Notice>, cards: String) -> Response {
        let shown = Shown {
            notices,
            cards,
            ..Shown::default()
        };
        page_with(self.state, self.session, self.found, self.lists, shown).await
    }
}
