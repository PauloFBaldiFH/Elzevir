// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's search and record addresses answer with the equivalent Elzevir page, so a
//! library that switches keeps its bookmarks, printed QR codes and links from other sites
//! (docs/specs/catalog/advanced-search.md, items 51 and 52).

use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::koha_addresses::koha_search;
use elzevir_web_templates::url_encode;

use crate::AppState;
use crate::staff::current_session;

/// The routes of Koha's addresses.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/cgi-bin/koha/opac-search.pl", get(opac_search))
        .route("/cgi-bin/koha/opac-detail.pl", get(opac_record))
        .route("/cgi-bin/koha/opac-MARCdetail.pl", get(opac_record))
        .route("/cgi-bin/koha/opac-ISBDdetail.pl", get(opac_record))
        .route("/cgi-bin/koha/catalogue/search.pl", get(staff_search))
        .route("/cgi-bin/koha/catalogue/detail.pl", get(staff_record))
        .route("/cgi-bin/koha/catalogue/MARCdetail.pl", get(staff_record))
        .route("/cgi-bin/koha/catalogue/ISBDdetail.pl", get(staff_record))
}

/// Who follows the address: the public, or a signed-in staff member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Public,
    Staff,
}

/// `GET /cgi-bin/koha/opac-search.pl?…`: `303` to the OPAC's equivalent search (item 51).
async fn opac_search(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    search(&state, &pairs, Side::Public).await
}

/// `GET /cgi-bin/koha/catalogue/search.pl?…`: `303` to the staff listing's equivalent
/// search, for a signed-in staff member (item 52).
async fn staff_search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    search(&state, &pairs, Side::Staff).await
}

/// `GET /cgi-bin/koha/opac-detail.pl?biblionumber=N` (and the MARC and ISBD views): `303`
/// to the record page of the Instance the switch brought, else the not-found page (item 52).
async fn opac_record(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    record(&state, &pairs, Side::Public).await
}

/// `GET /cgi-bin/koha/catalogue/detail.pl?biblionumber=N`: the same towards the staff
/// catalog, for a signed-in staff member (item 52).
async fn staff_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    record(&state, &pairs, Side::Staff).await
}

async fn search(state: &AppState, pairs: &[(String, String)], side: Side) -> Response {
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(places)) = tokio::task::spawn_blocking(move || catalog.koha_places()).await else {
        return crate::opac::unavailable();
    };
    let translated = koha_search(pairs, &places, side == Side::Staff);
    // Koha's feeds, RSS and Atom, go on as Elzevir's (search-feed.md, item 9).
    let followed = pairs
        .iter()
        .any(|(name, value)| name == "format" && matches!(value.as_str(), "rss" | "rss2" | "atom"));
    let path = match side {
        Side::Public if followed => crate::search_feed::ADDRESS,
        Side::Public => crate::facets::OPAC_SEARCH,
        Side::Staff => crate::facets::STAFF_LISTING,
    };
    let query: Vec<String> = translated
        .pairs()
        .iter()
        .map(|(name, value)| format!("{name}={}", url_encode(value)))
        .collect();
    Redirect::to(&format!("{path}?{}", query.join("&"))).into_response()
}

async fn record(state: &AppState, pairs: &[(String, String)], side: Side) -> Response {
    let biblionumber = pairs
        .iter()
        .find(|(name, _)| name == "biblionumber")
        .and_then(|(_, value)| value.trim().parse::<u64>().ok());
    let Some(biblionumber) = biblionumber else {
        return crate::opac::not_found(state);
    };
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    let found = tokio::task::spawn_blocking(move || catalog.koha_instance(biblionumber)).await;
    match found {
        Ok(Ok(Some(instance))) => Redirect::to(&match side {
            Side::Public => format!("/record/{}", instance.0),
            Side::Staff => format!(
                "{}?q={}&in=record",
                crate::facets::STAFF_LISTING,
                instance.0
            ),
        })
        .into_response(),
        Ok(Ok(None)) => crate::opac::not_found(state),
        _ => crate::opac::unavailable(),
    }
}
