// SPDX-License-Identifier: GPL-3.0-or-later
//! Items taken to another place for some days: the form that takes them, those that are
//! away, and those to put back (docs/specs/catalog/temporary-places.md, items 8 to 11).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, CodeLists};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_list::{
    ItemList, ListKind, ListLine, ListRefusal, MAX_LIST, MAX_LIST_BYTES, may_change_lists,
};
use elzevir_app::items::GridItem;
use elzevir_app::staff::Permission;
use elzevir_app::temporary_places::{
    ListedPlace, PLACES_PAGE_SIZE, PlaceReturn, PlacesAsked, PlacesPage, PlacesWanted, TakenItems,
    TemporaryPlaceCommand, TemporaryPlaceOutcome, TemporaryPlaceRefusal, TemporaryPlaceResult,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, SublocationId};
use elzevir_web_templates::{
    I18n, NotTaken, Notice, TakeBranch, TakeForm, TakenBackPage, TakenConfirm, TakenGroup,
    TakenItemsPage, TakenList, TakenRow, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::ok;
use crate::courses::{around, counted, days, lasting};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const TAKE: &str = "/equipe/acervo/exemplares/levar";
const BACK: &str = "/equipe/acervo/exemplares/guardar";
/// Largest body: the list of barcodes or the numbers of its places, and the other fields.
const MAX_BODY: usize = MAX_LIST_BYTES + 64 * 1024;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/exemplares/levar",
            get(form).post(take).layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/levar/lista",
            post(with_list).layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/levar/mudar",
            post(change).layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/guardar",
            get(to_put_back).post(put_back),
        )
}

/// Whether the account takes Items elsewhere: it changes their location (item 7). Which
/// fields an account with only some of them has is asked when a page opens.
async fn opened(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let lacks = || Box::new(crate::refusal::lacks(&[Permission::Cataloguing]));
    if !may_change_lists(&session.identity.permissions) {
        return Err(lacks());
    }
    match crate::item_batch_change::fields_for(state, &session).await {
        Ok(_) if session.identity.can(Permission::Cataloguing) => Ok(session),
        Ok(fields) if fields.allows("location") => Ok(session),
        Ok(_) => Err(lacks()),
        Err(status) => Err(Box::new(status.into_response())),
    }
}

/// What the address of a list asks for.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Asked {
    /// The number of a branch, `todas`, or nothing for the active one.
    biblioteca: String,
    /// A location and a reason, as [`group_value`] writes them.
    motivo: String,
    pagina: Option<usize>,
    /// A barcode to start the form with.
    codigo: String,
    /// The record whose Items the form starts with.
    instancia: Option<i64>,
}

fn group_value(location: SublocationId, reason: &str) -> String {
    format!("{}:{reason}", location.0)
}

fn group_of(value: &str) -> Option<(SublocationId, String)> {
    let (location, reason) = value.split_once(':')?;
    Some((SublocationId(location.parse().ok()?), reason.to_owned()))
}

/// The list asked for, and the branches to choose from.
async fn wanted(
    state: &AppState,
    session: &ActiveSession,
    (which, asked): (PlacesAsked, &Asked),
) -> (PlacesWanted, TakenList) {
    let mut branches = crate::active_branch::branches(state, session).await;
    let all = asked.biblioteca == "todas" || branches.is_empty();
    let typed = asked.biblioteca.parse().ok();
    let at = typed
        .filter(|typed| branches.iter().any(|one| one.id == *typed))
        .or_else(|| {
            let active = branches.iter().find(|one| one.selected);
            active.or(branches.first()).map(|one| one.id)
        })
        .filter(|_| !all);
    for one in &mut branches {
        one.selected = Some(one.id) == at;
    }
    let wanted = PlacesWanted {
        asked: which,
        today: today(state),
        branch: at.map(BranchId),
        of: group_of(&asked.motivo),
    };
    let list = TakenList {
        branches,
        all,
        branch: at.map_or_else(|| "todas".to_owned(), |at| at.to_string()),
        group: if wanted.of.is_some() {
            asked.motivo.clone()
        } else {
            String::new()
        },
        page: asked.pagina.unwrap_or(1).max(1),
        ..TakenList::default()
    };
    (wanted, list)
}

/// The list, read and in words.
async fn listed(
    state: &AppState,
    session: &ActiveSession,
    asked: (PlacesAsked, &Asked),
) -> Result<TakenList, Box<Response>> {
    let (wanted, mut list) = wanted(state, session, asked).await;
    let offset = (list.page - 1).saturating_mul(PLACES_PAGE_SIZE);
    let items = Arc::clone(&state.inner.staff_ports.items);
    let asking = wanted.clone();
    let read = tokio::task::spawn_blocking(move || items.temporary_places(&asking, offset)).await;
    let Ok(Ok(found)) = read else {
        return Err(Box::new(unavailable()));
    };
    let t = &state.inner.i18n;
    let (url, total) = match asked.0 {
        PlacesAsked::Away => (TAKE, "taken-total"),
        PlacesAsked::ToPutBack => (BACK, "taken-back-total"),
    };
    list.total = counted(t, total, found.total);
    list.every = (found.total > found.items.len()).then(|| counted(t, "taken-every", found.total));
    list.groups = groups(t, &found, wanted.of.as_ref());
    list.rows = found.items.iter().map(|one| row(t, one)).collect();
    let (previous, next) = around((list.page, PLACES_PAGE_SIZE, found.total), |page| {
        format!(
            "{url}?biblioteca={}&motivo={}&pagina={page}",
            list.branch,
            url_encode(&list.group)
        )
    });
    (list.previous, list.next) = (previous, next);
    Ok(list)
}

fn groups(t: &I18n, found: &PlacesPage, of: Option<&(SublocationId, String)>) -> Vec<TakenGroup> {
    let group = |one: &elzevir_app::temporary_places::PlaceGroup| TakenGroup {
        value: group_value(one.location, &one.reason),
        label: t.get_texts(
            "taken-group-label",
            &[
                ("place", &one.at),
                ("reason", &one.reason),
                ("items", &counted(t, "taken-items", one.count)),
            ],
        ),
        selected: of
            .is_some_and(|(location, reason)| *location == one.location && *reason == one.reason),
    };
    found.groups.iter().map(group).collect()
}

fn row(t: &I18n, one: &ListedPlace) -> TakenRow {
    let barcode = one
        .barcode
        .clone()
        .unwrap_or_else(|| one.item.0.to_string());
    TakenRow {
        id: one.place.id.0,
        item: one.item.0,
        href: format!("/equipe/acervo/instancia/{}", one.instance.0),
        barcode,
        title: one.title.clone(),
        call_number: one.call_number.clone().unwrap_or_default(),
        branch: one.branch.clone(),
        at: one.at.clone(),
        goes: one.goes.clone().unwrap_or_else(|| t.get("taken-no-place")),
        reason: one.place.reason.clone(),
        days: lasting(t, one.place.days),
        on_loan: one.on_loan,
    }
}

fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()
}

async fn codes(state: &AppState) -> Result<CodeLists, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.codes()).await {
        Ok(Ok(codes)) => Ok(codes),
        _ => Err(Box::new(unavailable())),
    }
}

/// What the page that takes Items shows besides its list.
#[derive(Default)]
struct Shown {
    notice: Option<Notice>,
    left: Vec<NotTaken>,
    typed: Taking,
    confirm: Option<TakenConfirm>,
}

/// The page that takes Items.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    (asked, shown): (&Asked, Shown),
) -> Result<Response, Box<Response>> {
    let list = listed(state, session, (PlacesAsked::Away, asked)).await?;
    let codes = codes(state).await?;
    let refused = (shown.notice.as_ref()).is_some_and(|notice| notice.refused);
    let today = today(state).to_string();
    let typed = shown.typed;
    let chosen = typed.localizacao.parse().ok();
    let branches = (list.branches.iter())
        .map(|branch| TakeBranch {
            name: branch.name.clone(),
            locations: (codes.locations.iter())
                .filter(|one| one.branch.0 == branch.id)
                .map(|one| (one.id.0, one.name.clone(), Some(one.id.0) == chosen))
                .collect(),
        })
        .filter(|branch| !branch.locations.is_empty())
        .collect();
    let mut response = render(&TakenItemsPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notice: shown.notice,
        left: shown.left,
        form: TakeForm {
            barcodes: typed.codigos,
            branches,
            reason: typed.motivo,
            first: if typed.primeiro.is_empty() {
                today.clone()
            } else {
                typed.primeiro
            },
            last: typed.ultimo,
            today,
        },
        confirm: shown.confirm,
        list,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    Ok(response)
}

fn answered(made: Result<Response, Box<Response>>) -> Response {
    made.unwrap_or_else(|response| *response)
}

/// What the last operation left to say on `page`.
fn left(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Goes back to the list of `page` and says `text` there.
fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    (page, asked): (&'static str, &Asked),
    text: String,
) -> Response {
    let address = format!(
        "{page}?biblioteca={}&motivo={}&pagina={}",
        url_encode(&asked.biblioteca),
        url_encode(&asked.motivo),
        asked.pagina.unwrap_or(1).max(1)
    );
    let kept = Kept::Notices(vec![ok(text)]);
    after_post::see_other(state, (headers, session), (page, &address), kept)
        .unwrap_or_else(|_| Redirect::to(&address).into_response())
}

/// `GET /equipe/acervo/exemplares/levar`.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let codigos = match asked.instancia {
        Some(instance) => of_record(&state, InstanceId(instance)).await,
        None => asked.codigo.clone(),
    };
    let shown = Shown {
        notice: left(&state, &headers, &session, TAKE),
        typed: Taking {
            codigos,
            ..Taking::default()
        },
        ..Shown::default()
    };
    answered(page(&state, &session, (&asked, shown)).await)
}

/// The barcodes of the Items of a record, one to a line.
async fn of_record(state: &AppState, instance: InstanceId) -> String {
    let items = Arc::clone(&state.inner.staff_ports.items);
    let read = tokio::task::spawn_blocking(move || items.grid_items(instance)).await;
    // A record that is not there any more starts the form empty.
    let rows: Vec<GridItem> = read.ok().and_then(Result::ok).unwrap_or_default();
    let barcodes: Vec<String> = rows
        .into_iter()
        .filter_map(|row| row.fields.barcode)
        .collect();
    barcodes.join("\n")
}

/// The list of the item batches screen, as it sends it.
#[derive(Deserialize)]
struct FromBatch {
    csrf: String,
    list: String,
}

/// `POST /equipe/acervo/exemplares/levar/lista`: the form with the Items of a batch. It
/// changes nothing; the list may be long for an address.
async fn with_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<FromBatch>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let shown = Shown {
        typed: Taking {
            codigos: sent.list,
            ..Taking::default()
        },
        ..Shown::default()
    };
    answered(page(&state, &session, (&Asked::default(), shown)).await)
}

/// The form that takes Items, as typed.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Taking {
    csrf: String,
    codigos: String,
    localizacao: String,
    motivo: String,
    primeiro: String,
    ultimo: String,
}

/// A day typed; `None` where it is none, the error where it cannot be read.
fn day(typed: &str) -> Result<Option<Date>, TemporaryPlaceRefusal> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    typed
        .parse()
        .map(Some)
        .map_err(|_| TemporaryPlaceRefusal::Days)
}

/// What was typed, for the Items `items`.
fn taken_of(typed: &Taking, items: Vec<ItemId>) -> Result<TakenItems, TemporaryPlaceRefusal> {
    Ok(TakenItems {
        items,
        location: (typed.localizacao.parse().ok().map(SublocationId))
            .ok_or(TemporaryPlaceRefusal::UnknownLocation)?,
        reason: typed.motivo.clone(),
        first: day(&typed.primeiro)?.ok_or(TemporaryPlaceRefusal::Days)?,
        last: day(&typed.ultimo)?,
    })
}

/// The Items of the barcodes typed, and those no Item has.
async fn found(
    state: &AppState,
    barcodes: &str,
) -> Result<Result<(Vec<ItemId>, Vec<String>), ListRefusal>, Box<Response>> {
    let list = match ItemList::read(ListKind::Barcodes, barcodes) {
        Ok(list) => list,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let items = Arc::clone(&state.inner.staff_ports.items);
    let read = tokio::task::spawn_blocking(move || items.listed_items(&list)).await;
    let Ok(Ok(lines)) = read else {
        return Err(Box::new(unavailable()));
    };
    let (mut items, mut missing) = (Vec::new(), Vec::new());
    for line in lines {
        match line {
            ListLine::Found { item, .. } => items.push(item.item),
            ListLine::NotFound(entry) => missing.push(entry),
        }
    }
    Ok(Ok((items, missing)))
}

/// Does `command`, or says why not.
async fn applied(
    state: &AppState,
    session: &ActiveSession,
    command: TemporaryPlaceCommand,
) -> Result<Result<Vec<TemporaryPlaceOutcome>, TemporaryPlaceRefusal>, Box<Response>> {
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || {
        editor.apply(actor, Edit::TemporaryPlace(Box::new(command)))
    })
    .await;
    match done {
        Ok(Ok(CatalogOutput::TemporaryPlaces(outcomes))) => Ok(Ok(outcomes)),
        Ok(Err(EditFailed::Refused(CatalogRefusal::TemporaryPlace(refusal)))) => Ok(Err(refusal)),
        Ok(Ok(_) | Err(EditFailed::Refused(_))) => Err(Box::new(
            (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response(),
        )),
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// `POST /equipe/acervo/exemplares/levar` (item 8).
async fn take(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Taking>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    answered(taking(&state, (&headers, &session), typed).await)
}

async fn taking(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    mut typed: Taking,
) -> Result<Response, Box<Response>> {
    let t = &state.inner.i18n;
    let asked = Asked::default();
    let (items, missing) = match found(state, &typed.codigos).await? {
        Ok(read) => read,
        Err(refusal) => {
            let text = crate::item_batches::refusal_text(t, refusal);
            return again(state, session, (typed, Vec::new()), text).await;
        }
    };
    let unknown = |label: String| NotTaken {
        label,
        why: t.get("taken-left-unknown"),
    };
    let mut left: Vec<NotTaken> = missing.into_iter().map(unknown).collect();
    if items.is_empty() {
        let text = t.get("taken-nothing");
        return again(state, session, (typed, left), text).await;
    }
    let done = match taken_of(&typed, items) {
        Ok(taken) => applied(state, session, TemporaryPlaceCommand::Take(taken)).await?,
        Err(refusal) => Err(refusal),
    };
    let outcomes = match done {
        Ok(outcomes) => outcomes,
        Err(refusal) => {
            let text = refusal_text(t, refusal);
            return again(state, session, (typed, left), text).await;
        }
    };
    let taken = outcomes.iter().filter(|one| one.result.is_done()).count();
    left.extend(outcomes.iter().filter_map(|one| not_taken(t, one)));
    let text = counted(t, "taken-done", taken);
    if left.is_empty() {
        return Ok(go(state, (headers, session), (TAKE, &asked), text));
    }
    // Those that stayed stay in the form, to be seen to and sent again.
    typed.codigos = left
        .iter()
        .map(|one| one.label.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let shown = Shown {
        notice: Some(if taken == 0 {
            crate::circulation::refused(t.get("taken-nothing"))
        } else {
            ok(text)
        }),
        left,
        typed,
        confirm: None,
    };
    page(state, session, (&asked, shown)).await
}

/// The form again, as typed, with why.
async fn again(
    state: &AppState,
    session: &ActiveSession,
    (typed, left): (Taking, Vec<NotTaken>),
    text: String,
) -> Result<Response, Box<Response>> {
    let shown = Shown {
        notice: Some(crate::circulation::refused(text)),
        left,
        typed,
        confirm: None,
    };
    page(state, session, (&Asked::default(), shown)).await
}

/// The words of a refusal of the whole.
fn refusal_text(t: &I18n, refusal: TemporaryPlaceRefusal) -> String {
    match refusal {
        TemporaryPlaceRefusal::List(refusal) => crate::item_batches::refusal_text(t, refusal),
        TemporaryPlaceRefusal::Reason => t.get("taken-refused-reason"),
        TemporaryPlaceRefusal::Days => t.get("taken-refused-days"),
        TemporaryPlaceRefusal::UnknownLocation => t.get("taken-refused-location"),
        TemporaryPlaceRefusal::NotForAccount => t.get("taken-refused-account"),
    }
}

/// Why an Item stayed as it was; `None` for one that changed.
fn not_taken(t: &I18n, one: &TemporaryPlaceOutcome) -> Option<NotTaken> {
    let why = match &one.result {
        TemporaryPlaceResult::Taken
        | TemporaryPlaceResult::Changed
        | TemporaryPlaceResult::Ended
        | TemporaryPlaceResult::PutBack => return None,
        TemporaryPlaceResult::Gone => t.get("taken-left-gone"),
        TemporaryPlaceResult::OutOfReach => t.get("taken-left-reach"),
        TemporaryPlaceResult::OfAnotherBranch => t.get("taken-left-branch"),
        TemporaryPlaceResult::OutOfUse => t.get("taken-left-out-of-use"),
        TemporaryPlaceResult::SamePlace => t.get("taken-left-same"),
        TemporaryPlaceResult::InTheWay {
            location,
            first,
            last,
        } => t.get_texts(
            "taken-left-in-the-way",
            &[("place", location), ("days", &days(t, *first, *last))],
        ),
    };
    Some(NotTaken {
        label: one.label.clone(),
        why,
    })
}

/// The change asked of the Items of the list: name and value, in order.
type Pairs = [(String, String)];

fn value<'a>(pairs: &'a Pairs, name: &str) -> &'a str {
    (pairs.iter().rev())
        .find(|(field, _)| field == name)
        .map_or("", |(_, value)| value.as_str())
}

/// `POST /equipe/acervo/exemplares/levar/mudar`: ends places or changes their last day, once
/// the person said yes to the count (item 10).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, value(&pairs, "csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    answered(changing(&state, (&headers, &session), &pairs).await)
}

async fn changing(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    pairs: &Pairs,
) -> Result<Response, Box<Response>> {
    let t = &state.inner.i18n;
    let asked = Asked {
        biblioteca: value(pairs, "biblioteca").to_owned(),
        motivo: value(pairs, "motivo").to_owned(),
        ..Asked::default()
    };
    let places: Option<Vec<i64>> = if value(pairs, "todos").is_empty() {
        (pairs.iter().filter(|(name, _)| name == "lugar"))
            .map(|(_, id)| id.parse().ok())
            .collect()
    } else {
        Some(every(state, session, &asked).await?)
    };
    let Some(places) = places else {
        return Err(Box::new(StatusCode::BAD_REQUEST.into_response()));
    };
    let say = |notice: Notice| Shown {
        notice: Some(notice),
        ..Shown::default()
    };
    let refuse = |text: String| say(crate::circulation::refused(text));
    if places.is_empty() {
        let shown = refuse(t.get("taken-none-picked"));
        return page(state, session, (&asked, shown)).await;
    }
    if places.len() > MAX_LIST {
        let too_many = ListRefusal::TooMany {
            count: places.len(),
            max: MAX_LIST,
        };
        let shown = refuse(crate::item_batches::refusal_text(t, too_many));
        return page(state, session, (&asked, shown)).await;
    }
    let ends = value(pairs, "acao") != "data";
    let last = match day(value(pairs, "ultimo")) {
        Ok(last) if ends || last.is_none_or(|last| last >= today(state)) => last,
        _ => {
            let shown = refuse(t.get("taken-refused-last"));
            return page(state, session, (&asked, shown)).await;
        }
    };
    if value(pairs, "confirmado").is_empty() {
        let confirm = Some(confirmation(t, places, (ends, last)));
        let shown = Shown {
            confirm,
            ..Shown::default()
        };
        return page(state, session, (&asked, shown)).await;
    }
    let count = places.len();
    let (command, key) = if ends {
        (TemporaryPlaceCommand::End { places }, "taken-ended")
    } else {
        (
            TemporaryPlaceCommand::SetLastDay { places, last },
            "taken-changed",
        )
    };
    let outcomes = match applied(state, session, command).await? {
        Ok(outcomes) => outcomes,
        Err(refusal) => {
            let shown = refuse(refusal_text(t, refusal));
            return page(state, session, (&asked, shown)).await;
        }
    };
    let done = outcomes.iter().filter(|one| one.result.is_done()).count();
    let mut left: Vec<NotTaken> = outcomes
        .iter()
        .filter_map(|one| not_taken(t, one))
        .collect();
    // A place that somebody ended meanwhile, on the day it began, left only its History.
    let gone = count.saturating_sub(outcomes.len());
    if gone > 0 {
        left.push(NotTaken {
            label: counted(t, "taken-items", gone),
            why: t.get("taken-left-gone"),
        });
    }
    let text = counted(t, key, done);
    if left.is_empty() {
        // The reason asked for may have no Item any more.
        let all = Asked {
            motivo: String::new(),
            ..asked
        };
        return Ok(go(state, (headers, session), (TAKE, &all), text));
    }
    let shown = Shown {
        left,
        ..if done == 0 {
            refuse(text)
        } else {
            say(ok(text))
        }
    };
    page(state, session, (&asked, shown)).await
}

/// Every place of the list asked for.
async fn every(
    state: &AppState,
    session: &ActiveSession,
    asked: &Asked,
) -> Result<Vec<i64>, Box<Response>> {
    let (wanted, _) = wanted(state, session, (PlacesAsked::Away, asked)).await;
    let items = Arc::clone(&state.inner.staff_ports.items);
    let read = tokio::task::spawn_blocking(move || items.temporary_place_numbers(&wanted)).await;
    match read {
        Ok(Ok(places)) => Ok(places),
        _ => Err(Box::new(unavailable())),
    }
}

/// The question before the days of `places` change.
fn confirmation(t: &I18n, places: Vec<i64>, (ends, last): (bool, Option<Date>)) -> TakenConfirm {
    let count = counted(t, "taken-items", places.len());
    let (question, button, act) = match (ends, last) {
        (true, _) => (
            t.get_with("taken-confirm-end", "items", &count),
            "taken-end",
            "encerrar",
        ),
        (false, Some(last)) => (
            t.get_texts(
                "taken-confirm-last",
                &[("items", &count), ("date", &shown(t, last))],
            ),
            "taken-last-change",
            "data",
        ),
        (false, None) => (
            t.get_with("taken-confirm-open", "items", &count),
            "taken-last-change",
            "data",
        ),
    };
    TakenConfirm {
        question,
        places,
        act,
        last: last.map(|last| last.to_string()).unwrap_or_default(),
        button: t.get(button),
    }
}

/// `GET /equipe/acervo/exemplares/guardar` (item 11).
async fn to_put_back(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let notice = left(&state, &headers, &session, BACK);
    answered(back_page(&state, &session, (&asked, notice)).await)
}

async fn back_page(
    state: &AppState,
    session: &ActiveSession,
    (asked, notice): (&Asked, Option<Notice>),
) -> Result<Response, Box<Response>> {
    let list = listed(state, session, (PlacesAsked::ToPutBack, asked)).await?;
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&TakenBackPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notice,
        list,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    Ok(response)
}

/// The Item put back: its barcode read, or its line chosen.
#[derive(Debug, Deserialize)]
struct Returned {
    csrf: String,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    exemplar: Option<i64>,
    #[serde(default)]
    biblioteca: String,
    #[serde(default)]
    motivo: String,
    #[serde(default)]
    pagina: Option<usize>,
}

/// `POST /equipe/acervo/exemplares/guardar`.
async fn put_back(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Returned>,
) -> Response {
    let session = match opened(&state, &headers).await {
        Ok(session) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    answered(putting_back(&state, (&headers, &session), sent).await)
}

async fn putting_back(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    sent: Returned,
) -> Result<Response, Box<Response>> {
    let t = &state.inner.i18n;
    let asked = Asked {
        biblioteca: sent.biblioteca,
        motivo: sent.motivo,
        pagina: sent.pagina,
        ..Asked::default()
    };
    let barcode = sent.codigo.trim();
    let item = match sent.exemplar {
        Some(item) => Some(ItemId(item)),
        None => match found(state, barcode).await? {
            Ok((items, _)) => items.first().copied(),
            Err(_) => None,
        },
    };
    let refuse = |text: String| Some(crate::circulation::refused(text));
    let Some(item) = item else {
        let notice = refuse(t.get_with("taken-back-unknown", "barcode", barcode));
        return back_page(state, session, (&asked, notice)).await;
    };
    let text = match applied(state, session, TemporaryPlaceCommand::PutBack(item)).await? {
        Ok(outcomes) => match outcomes.first() {
            Some(one) if one.result.is_done() => {
                let text = t.get_with("taken-back-done", "item", &one.label);
                return Ok(go(state, (headers, session), (BACK, &asked), text));
            }
            Some(one) if one.result == TemporaryPlaceResult::SamePlace => {
                t.get_with("taken-back-nothing", "item", &one.label)
            }
            Some(one) => not_taken(t, one).map_or_else(String::new, |one| one.why),
            None => t.get("taken-left-gone"),
        },
        Err(refusal) => refusal_text(t, refusal),
    };
    back_page(state, session, (&asked, refuse(text))).await
}

/// Where the staff took the Items of a record, and until when (item 12).
pub(crate) fn of_items(state: &AppState, items: &[GridItem], codes: &CodeLists) -> Vec<String> {
    let today = today(state);
    (items.iter())
        .flat_map(|item| of_item(&state.inner.i18n, item, codes, today))
        .collect()
}

/// Where the staff took one Item, and until when.
fn of_item(t: &I18n, item: &GridItem, codes: &CodeLists, today: Date) -> Vec<String> {
    let named = item.fields.barcode.clone();
    let named = named.unwrap_or_else(|| item.id.0.to_string());
    let goes = item.fields.location.map(|own| codes.location(own));
    let goes = goes.map_or_else(|| t.get("taken-no-place"), str::to_owned);
    (item.taken.iter())
        .filter(|place| place.days.last().is_none_or(|last| last >= today))
        .map(|place| {
            t.get_texts(
                "taken-line",
                &[
                    ("item", &named),
                    ("place", codes.location(place.location)),
                    ("reason", &place.reason),
                    ("days", &lasting(t, place.days)),
                    ("goes", &goes),
                ],
            )
        })
        .collect()
}

/// Where an Item just returned goes, for the place the staff took it to (item 11).
pub(crate) fn at_the_desk(t: &I18n, said: &PlaceReturn) -> Notice {
    let goes = said.goes.clone();
    let goes = goes.unwrap_or_else(|| t.get("courses-back-general"));
    let place = if said.went_back { &goes } else { &said.at };
    let texts = [("place", place.as_str()), ("reason", said.reason.as_str())];
    let last = said.last.map(|last| shown(t, last));
    ok(match (said.went_back, last) {
        (true, _) => t.get_texts("checkin-taken-ended", &texts),
        (false, None) => t.get_texts("checkin-taken", &texts),
        (false, Some(last)) => {
            let [place, reason] = texts;
            t.get_texts("checkin-taken-until", &[place, reason, ("date", &last)])
        }
    })
}
