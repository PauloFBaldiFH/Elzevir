// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a search as a list (docs/specs/catalog/items-as-a-list.md): the same
//! address as the listing of titles, with one line for each Item.

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::catalog::CodeLists;
use elzevir_app::item_list::{ListKind, ListRefusal, MAX_LIST};
use elzevir_app::items_found::{
    FoundItem, ItemOrder, ItemsAsked, ItemsFound, SHELF_ORDER_LIMIT, batch_of, items_of,
};
use elzevir_app::quality_rules::QualityRules;
use elzevir_app::search::{Facet, FacetCounts, SearchScope};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{
    FacetStrip, FoundItemLine, I18n, ItemColumn, StaffItemsFound, url_encode,
};

use crate::catalog::CatalogParams;
use crate::facets::{self, ACQUIRED_FROM_PARAM, ACQUIRED_TO_PARAM, Asked, STAFF_ITEMS};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// How many Items a page has (item 9).
const PAGE: usize = 50;
const BATCH: &str = "/equipe/acervo/exemplares/lote";
/// Where the call numbers of the list are checked (call-number.md, section 42).
pub(crate) const AUDIT: &str = "/equipe/acervo/exemplares/conferencia";
const ORDER_PARAM: &str = "ordem";
const WAY_PARAM: &str = "sentido";
const PAGE_PARAM: &str = "pagina";
const FORMAT_PARAM: &str = "formato";
/// Says to the item batches that the address is a whole search (item 11).
const SEARCH_PARAM: &str = "busca";

/// The columns of the file (item 12).
const FILE_COLUMNS: [&str; 11] = [
    "items-column-barcode",
    "items-column-inventory",
    "items-found-title",
    "items-column-call-number",
    "items-column-home-branch",
    "items-column-location",
    "items-column-collection",
    "facet-item-status",
    "items-found-acquired",
    "items-column-price",
    "items-found-replacement-price",
];

/// The columns, each with its message key and the order it gives, if any.
const COLUMNS: [(&str, Option<ItemOrder>); 8] = [
    ("items-column-barcode", Some(ItemOrder::Barcode)),
    ("items-column-inventory", Some(ItemOrder::Accession)),
    ("items-found-title", Some(ItemOrder::Title)),
    ("items-column-call-number", Some(ItemOrder::Shelf)),
    ("items-found-place", None),
    ("facet-item-status", None),
    ("items-found-acquired", Some(ItemOrder::Acquired)),
    ("items-column-price", Some(ItemOrder::Price)),
];

/// The page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/exemplares", get(list))
        .route(
            "/equipe/acervo/exemplares/conferencia",
            get(crate::items::whole),
        )
}

/// Whether the operator sees the list of Items (item 2).
pub(crate) fn lists_items(state: &AppState, session: &ActiveSession) -> bool {
    state.items_found.is_some() && session.identity.can(Permission::Cataloguing)
}

/// The order and the page asked for.
#[derive(Clone, Copy)]
struct View {
    order: ItemOrder,
    descending: bool,
    page: usize,
}

impl View {
    fn from_pairs(pairs: &[(String, String)]) -> Self {
        let last = |name: &str| {
            let pair = pairs.iter().rev().find(|(key, _)| key == name);
            pair.map(|(_, value)| value.as_str())
        };
        Self {
            order: last(ORDER_PARAM)
                .and_then(ItemOrder::from_name)
                .unwrap_or_default(),
            descending: last(WAY_PARAM) == Some("desc"),
            page: last(PAGE_PARAM)
                .and_then(|page| page.parse().ok())
                .unwrap_or(1)
                .max(1),
        }
    }

    /// The order as the address says it, nothing for the usual one.
    fn suffix(self) -> String {
        let mut text = String::new();
        if self.order != ItemOrder::default() {
            text = format!("&{ORDER_PARAM}={}", self.order.name());
        }
        if self.descending {
            text = format!("{text}&{WAY_PARAM}=desc");
        }
        text
    }
}

/// `GET /equipe/acervo/exemplares`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let session = match crate::inventory::session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let Some(items) = state.items_found.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let params = CatalogParams::from_pairs(&pairs, state.has_repository());
    let view = View::from_pairs(&pairs);
    let is_file = pairs
        .iter()
        .any(|(name, value)| name == FORMAT_PARAM && value == "csv");
    let part = if is_file {
        (0, usize::MAX)
    } else {
        ((view.page - 1).saturating_mul(PAGE), PAGE)
    };
    let reading = state.clone();
    let slot = state.search_slot().await;
    let read = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let index = &*reading.inner.opac.index;
        let params = params.narrowed(&reading).ok()?;
        let query = params.asked();
        let order = (view.order, view.descending);
        let mut found = items_of(index, &*items, &query, order, part).ok()?;
        let today = crate::patrons::today(&reading);
        for item in &mut found.items {
            item.view.stand_on(today);
        }
        let counts = index.facets(&query, SearchScope::Staff).ok()?;
        let codes = reading.inner.opac.catalog.codes().ok()?;
        let rules = crate::incomplete::in_force(&reading);
        Some((params, found, counts, codes, rules))
    });
    let Ok(Some((params, found, counts, codes, rules))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    if is_file {
        return file(t, &codes, &found);
    }
    let mut page = shown(t, &params, view, &found, (counts, &codes, &rules));
    page.labels = crate::label_batches::keeps_batches(&state, &session);
    render(&page)
}

/// Every Item of the list as a file (item 12).
fn file(t: &I18n, codes: &CodeLists, found: &ItemsFound) -> Response {
    let rows: Vec<Vec<String>> = found
        .items
        .iter()
        .map(|item| {
            let view = &item.view;
            let shown = line(t, codes, item);
            let place = |name: Option<&str>| name.unwrap_or_default().to_owned();
            vec![
                shown.barcode,
                shown.accession,
                shown.title,
                shown.call_number,
                codes.branch(view.home_branch).to_owned(),
                place(view.location.map(|id| codes.location(id))),
                place(view.collection.map(|id| codes.collection(id))),
                shown.status,
                shown.acquired,
                shown.price,
                item.replacement_price
                    .map(|price| crate::circulation::money(t, price))
                    .unwrap_or_default(),
            ]
        })
        .collect();
    crate::csv_file::csv_file(
        t,
        "exemplares.csv",
        &FILE_COLUMNS.map(|key| t.get(key)),
        &rows,
    )
}

/// The Items an address of the item batches names, as the text of its box: the ones
/// picked (`item`), or every one of a search (`busca=1` with the search). `None` when it
/// names none (items 10 and 11).
pub(crate) async fn batch(
    state: &AppState,
    pairs: Vec<(String, String)>,
) -> Option<Result<(ListKind, String), BatchUnread>> {
    let items = state.items_found.clone()?;
    let picked: Vec<ItemId> = pairs
        .iter()
        .filter(|(name, _)| name == "item")
        .filter_map(|(_, value)| value.parse().ok().map(ItemId))
        .collect();
    let whole = pairs
        .iter()
        .any(|(name, value)| name == SEARCH_PARAM && value == "1");
    if picked.is_empty() && !whole {
        return None;
    }
    let reading = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let view = View::from_pairs(&pairs);
        // A longer list is refused by its total, so no more than this is read.
        let part = (0, MAX_LIST);
        if picked.is_empty() {
            // A filter the database decides holds here too, or the batch would be wider
            // than the list it was asked from.
            let params = CatalogParams::from_pairs(&pairs, reading.has_repository())
                .narrowed(&reading)
                .ok()?;
            let index = &*reading.inner.opac.index;
            let order = (view.order, view.descending);
            items_of(index, &*items, &params.asked(), order, part).ok()
        } else {
            let asked = ItemsAsked {
                items: Some(picked),
                order: view.order,
                descending: view.descending,
                ..ItemsAsked::default()
            };
            items.items_found(&asked, part.0, part.1).ok()
        }
    });
    let Ok(Some(found)) = read.await else {
        return Some(Err(BatchUnread::Unavailable));
    };
    Some(batch_of(&found).map_err(BatchUnread::Refused))
}

/// Why the Items of an address do not fill the box.
pub(crate) enum BatchUnread {
    /// The list was refused.
    Refused(ListRefusal),
    /// The index or the catalog could not be read.
    Unavailable,
}

fn shown<'a>(
    t: &'a I18n,
    params: &CatalogParams,
    view: View,
    found: &ItemsFound,
    (counts, codes, rules): (FacetCounts, &CodeLists, &QualityRules),
) -> StaffItemsFound<'a> {
    let titles = params.listing();
    let asked = Asked {
        path: STAFF_ITEMS,
        ..titles
    };
    let address = asked.url();
    let suffix = view.suffix();
    let mut strip = facets::item_strip(asked, counts, t, codes);
    crate::incomplete::with_menu(&mut strip, rules, asked, t);
    keep_order(&mut strip, &suffix);
    let day = |name: &str| {
        let pair = asked.kept().into_iter().find(|(key, _)| key == name);
        pair.map(|(_, value)| value).unwrap_or_default()
    };
    let mut kept = asked.kept();
    kept.retain(|(name, _)| name != ACQUIRED_FROM_PARAM && name != ACQUIRED_TO_PARAM);
    if view.order != ItemOrder::default() {
        kept.push((ORDER_PARAM.to_owned(), view.order.name().to_owned()));
    }
    if view.descending {
        kept.push((WAY_PARAM.to_owned(), "desc".to_owned()));
    }
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let pages = found.total.div_ceil(PAGE).max(1);
    let mut status = t.get_numbers("items-found-total", &[("count", number(found.total))]);
    if pages > 1 {
        let of = [("page", number(view.page)), ("pages", number(pages))];
        status = format!("{status} · {}", t.get_numbers("shelf-page", &of));
    }
    let link = |page: usize| format!("{address}{suffix}&{PAGE_PARAM}={page}");
    StaffItemsFound {
        t,
        query: asked.query.to_owned(),
        kept,
        acquired_from: day(ACQUIRED_FROM_PARAM),
        acquired_to: day(ACQUIRED_TO_PARAM),
        titles_url: titles.url(),
        audit_url: Asked {
            path: AUDIT,
            ..titles
        }
        .url(),
        csv_url: format!("{address}{suffix}&{FORMAT_PARAM}=csv"),
        batch_url: (1..=MAX_LIST).contains(&found.total).then(|| {
            let batch = Asked {
                path: BATCH,
                ..titles
            };
            format!("{}{suffix}&{SEARCH_PARAM}=1", batch.url())
        }),
        labels: false,
        search: address.clone(),
        strip,
        status,
        notice: (found.order != view.order).then(|| {
            t.get_numbers(
                "items-found-shelf-limit",
                &[("limit", number(SHELF_ORDER_LIMIT))],
            )
        }),
        columns: COLUMNS
            .into_iter()
            .map(|(key, order)| column(&address, key, order, (found.order, view.descending)))
            .collect(),
        lines: found
            .items
            .iter()
            .map(|item| line(t, codes, item))
            .collect(),
        previous: (view.page > 1).then(|| link((view.page - 1).min(pages))),
        next: (view.page < pages).then(|| link(view.page + 1)),
    }
}

/// Every address of the strip keeps the order of the list (item 7).
fn keep_order(strip: &mut FacetStrip, suffix: &str) {
    let options = strip.menus.iter_mut().flat_map(|menu| &mut menu.options);
    let missing = strip.incomplete.iter_mut();
    let missing = missing.flat_map(|menu| &mut menu.options);
    let added = options
        .filter_map(|option| option.add_url.as_mut())
        .chain(missing.filter_map(|option| option.add_url.as_mut()));
    let removed = strip.active.iter_mut().map(|filter| &mut filter.remove_url);
    for url in added.chain(removed).chain(strip.clear_url.as_mut()) {
        url.push_str(suffix);
    }
}

/// A heading; its link orders by it, or turns the order around when it is the one in
/// force.
fn column(
    address: &str,
    key: &'static str,
    order: Option<ItemOrder>,
    (current, descending): (ItemOrder, bool),
) -> ItemColumn {
    let here = order == Some(current);
    ItemColumn {
        key,
        sorted: here.then_some(if descending {
            "descending"
        } else {
            "ascending"
        }),
        url: order.map(|order| {
            let view = View {
                order,
                descending: here && !descending,
                page: 1,
            };
            format!("{address}{}", view.suffix())
        }),
    }
}

fn line(t: &I18n, codes: &CodeLists, item: &FoundItem) -> FoundItemLine {
    let view = &item.view;
    let statuses: Vec<String> = view
        .statuses()
        .into_iter()
        .map(|status| facets::label(Facet::ItemStatus, status, t, codes))
        .collect();
    let place = [
        Some(codes.branch(view.home_branch)),
        view.location.map(|id| codes.location(id)),
        view.collection.map(|id| codes.collection(id)),
    ];
    FoundItemLine {
        item: view.id.0,
        url: match view.barcode.as_deref() {
            Some(barcode) => format!("{}?q={}", facets::STAFF_LISTING, url_encode(barcode)),
            None => format!("{}?at={}", facets::STAFF_LISTING, item.family.name()),
        },
        barcode: view.barcode.clone().unwrap_or_default(),
        accession: view.inventory_number.clone().unwrap_or_default(),
        title: item.title.clone(),
        call_number: view.call_number.clone().unwrap_or_default(),
        place: place.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        available: statuses.is_empty(),
        status: if statuses.is_empty() {
            t.get("facet-available-now")
        } else {
            statuses.join(", ")
        },
        acquired: view.acquired_on.clone().unwrap_or_default(),
        price: item
            .price
            .map(|price| crate::circulation::money(t, price))
            .unwrap_or_default(),
    }
}
