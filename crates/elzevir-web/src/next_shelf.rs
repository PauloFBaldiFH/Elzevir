// SPDX-License-Identifier: GPL-3.0-or-later
//! The next shelf (docs/specs/opac/next-shelf.md): the titles that stand beside an Item, on
//! a page of the OPAC, and the library's choice of offering it and of how far a shelf goes.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::catalog::ItemView;
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::next_shelf::{
    EACH_SIDE, NextShelf, PublicShelves, ShelfAround, ShelfPart, StandingItem,
};
use elzevir_app::search::{SearchHit, SearchScope};
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_web_templates::{I18n, NextShelfView, OpacShelf, ShelfStand};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::home_carousel::drawn_covers;
use crate::security::tokens_match;
use crate::{AppState, opac_rules, render};

/// The address of the choice's form.
const CHOICE: &str = "/equipe/admin/visibilidade/estante";

/// The page and the form of its choice.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/record/{id}/shelf", get(page))
        .route(CHOICE, post(change))
}

impl AppState {
    /// Connects the shelves the public walks along (docs/specs/opac/next-shelf.md).
    #[must_use]
    pub fn with_public_shelves(self, shelves: Arc<dyn PublicShelves>) -> Self {
        self.inner.shelves.get_or_init(|| shelves);
        self
    }
}

/// The choice as it is now; `None` while the OPAC does not offer the next shelf. It reads
/// the database, so it is called where blocking is allowed.
fn extent(state: &AppState) -> Option<NextShelf> {
    let settings = state.catalog_settings.as_ref()?.catalog_settings().ok()?;
    settings
        .next_shelf
        .has(ShelfPart::Shown)
        .then_some(settings.next_shelf)
}

/// Whether the OPAC offers the next shelf.
pub(crate) fn offered(state: &AppState) -> bool {
    state.inner.shelves.get().is_some() && extent(state).is_some()
}

/// Where the shelf of `item`, of record `record`, is: an Item that stands on one.
pub(crate) fn address(record: InstanceId, item: &ItemView) -> Option<String> {
    let stands = item.status.lost == 0
        && item.status.withdrawn == 0
        && item
            .call_number
            .as_deref()
            .is_some_and(|number| !number.trim().is_empty());
    stands.then(|| at(record, item.id))
}

fn at(record: InstanceId, item: ItemId) -> String {
    format!("/record/{}/shelf?item={}", record.0, item.0)
}

/// Query string of the page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    item: String,
}

/// The shelf as read for the page: its titles in order, each with its Item, and the
/// record in the middle.
struct Read {
    around: ShelfAround,
    extent: NextShelf,
    hits: BTreeMap<InstanceId, SearchHit>,
    covers: BTreeMap<InstanceId, elzevir_app::covers::ShownCover>,
    codes: elzevir_app::catalog::CodeLists,
}

/// Reads the shelf of `item`, which is of `record`; `Ok(None)` when there is no such place
/// for the public.
fn read(state: &AppState, record: InstanceId, item: ItemId) -> Result<Option<Read>, ()> {
    let (Some(shelves), Some(extent)) = (state.inner.shelves.get(), extent(state)) else {
        return Ok(None);
    };
    let profiles = state
        .catalog_settings
        .as_ref()
        .and_then(|store| store.profiles().ok());
    let library = profiles
        .iter()
        .flat_map(BTreeMap::values)
        .map(|profile| ShelfScheme::from_code(&profile.scheme))
        .find(|scheme| *scheme != ShelfScheme::Other)
        .unwrap_or(ShelfScheme::Dewey);
    let Some(mut around) = shelves
        .around(item, extent, library, crate::patrons::today(state))
        .map_err(drop)?
    else {
        return Ok(None);
    };
    if around.here.instance != record {
        return Ok(None);
    }
    let asked: Vec<InstanceId> = std::iter::once(&around.here)
        .chain(&around.before)
        .chain(&around.after)
        .map(|one| one.instance)
        .collect();
    let opac = &state.inner.opac;
    let found = opac
        .index
        .among(&asked, SearchScope::Public, None, 0, asked.len())
        .map_err(drop)?;
    let hits: BTreeMap<InstanceId, SearchHit> = found
        .hits
        .into_iter()
        .map(|hit| (hit.instance, hit))
        .collect();
    if !hits.contains_key(&record) {
        return Ok(None);
    }
    // A title the public does not see leaves its place to the next one.
    around.before.retain(|one| hits.contains_key(&one.instance));
    around.after.retain(|one| hits.contains_key(&one.instance));
    around
        .before
        .drain(..around.before.len().saturating_sub(EACH_SIDE));
    around.after.truncate(EACH_SIDE);
    let covers = state
        .covers
        .as_ref()
        .and_then(|covers| covers.main_covers(&asked).ok())
        .unwrap_or_default();
    Ok(Some(Read {
        around,
        extent,
        hits,
        covers,
        codes: opac.catalog.codes().map_err(drop)?,
    }))
}

/// The library, the shelving location and the collection the shelf stays within, in words.
fn place(t: &I18n, read: &Read) -> String {
    let here = &read.around.here;
    let mut parts = Vec::new();
    if read.extent.has(ShelfPart::Branch) {
        parts.push(read.codes.branch(here.branch).to_owned());
    }
    if let Some(id) = here
        .location
        .filter(|_| read.extent.has(ShelfPart::Location))
    {
        parts.push(read.codes.location(id).to_owned());
    }
    if let Some(id) = here
        .collection
        .filter(|_| read.extent.has(ShelfPart::Collection))
    {
        parts.push(read.codes.collection(id).to_owned());
    }
    if parts.is_empty() {
        t.get("next-shelf-everywhere")
    } else {
        parts.join(" | ")
    }
}

/// `GET /record/{id}/shelf?item={n}` (items 2 to 7); 404 when the Item is not of the record,
/// or the public does not find it on a shelf.
pub(crate) async fn page(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(params): Query<Params>,
) -> Response {
    let Ok(item) = params.item.parse().map(ItemId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let record = InstanceId(id);
    let worker = state.clone();
    let shelf = match tokio::task::spawn_blocking(move || read(&worker, record, item)).await {
        Ok(Ok(Some(shelf))) => shelf,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Err(())) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let around = &shelf.around;
    let standing: Vec<&StandingItem> = around
        .before
        .iter()
        .chain(std::iter::once(&around.here))
        .chain(&around.after)
        .collect();
    let titles: Vec<SearchHit> = standing
        .iter()
        .filter_map(|one| shelf.hits.get(&one.instance).cloned())
        .collect();
    let stands = drawn_covers(t, &titles, &shelf.covers)
        .into_iter()
        .zip(&standing)
        .map(|(cover, one)| ShelfStand {
            cover,
            number: one.number.clone(),
            here: one.item == around.here.item,
        })
        .collect();
    let to = |one: Option<&StandingItem>| one.map(|one| at(one.instance, one.item));
    render(&OpacShelf {
        t,
        record: id,
        title: shelf
            .hits
            .get(&record)
            .map(|hit| hit.title.clone())
            .unwrap_or_default(),
        number: around.here.number.clone(),
        place: place(t, &shelf),
        stands,
        earlier: to(around.before.first()),
        later: to(around.after.last()),
    })
}

/// The Fluent key of a part of the choice.
pub(crate) const fn part_key(part: ShelfPart) -> &'static str {
    match part {
        ShelfPart::Shown => "next-shelf-part-shown",
        ShelfPart::Branch => "next-shelf-part-branch",
        ShelfPart::Location => "next-shelf-part-location",
        ShelfPart::Collection => "next-shelf-part-collection",
    }
}

/// The value in a few words, as the History says it.
pub(crate) fn value_text(t: &I18n, choice: NextShelf) -> String {
    if !choice.has(ShelfPart::Shown) {
        return t.get("choice-no");
    }
    let within: Vec<String> = [
        (ShelfPart::Branch, "next-shelf-value-branch"),
        (ShelfPart::Location, "next-shelf-value-location"),
        (ShelfPart::Collection, "next-shelf-value-collection"),
    ]
    .into_iter()
    .filter(|(part, _)| choice.has(*part))
    .map(|(_, key)| t.get(key))
    .collect();
    if within.is_empty() {
        t.get("next-shelf-value-everywhere")
    } else {
        t.get_with("next-shelf-value-within", "parts", &within.join(", "))
    }
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(crate) fn view(state: &AppState) -> Option<NextShelfView> {
    let store = state.catalog_settings.as_ref()?;
    state.inner.shelves.get()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(NextShelfView {
        row_version: settings.row_version,
        parts: ShelfPart::ALL
            .into_iter()
            .map(|part| {
                let chosen = settings.next_shelf.has(part);
                (part.name(), t.get(part_key(part)), chosen)
            })
            .collect(),
        last: last_choice(&changes, CatalogChoiceKey::NextShelf)
            .map(|last| crate::bin_period::last_text(t, &last)),
    })
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// The parts ticked, each with a value of its own.
    shown: Option<String>,
    branch: Option<String>,
    location: Option<String>,
    collection: Option<String>,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

impl Fields {
    /// The choice as ticked.
    fn typed(&self) -> NextShelf {
        let ticked = [
            (ShelfPart::Shown, &self.shown),
            (ShelfPart::Branch, &self.branch),
            (ShelfPart::Location, &self.location),
            (ShelfPart::Collection, &self.collection),
        ];
        NextShelf::of(
            ticked
                .into_iter()
                .filter(|(_, tick)| tick.is_some())
                .map(|(part, _)| part),
        )
    }
}

/// `POST /equipe/admin/visibilidade/estante`: saves the choice, or undoes its last change.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match fields.acao.as_str() {
            "salvar" => CatalogChoice::NextShelf(fields.typed()),
            // What the last change replaced: another change since raised the version.
            "desfazer" => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::NextShelf) {
                    Some(last) => last.before,
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        store.change(actor, command).map(|()| true)
    })
    .await;
    match saved {
        Ok(Ok(true)) => {
            Redirect::to(&format!("{}?feito=estante", opac_rules::PAGE)).into_response()
        }
        Ok(Ok(false)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            opac_rules::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
