// SPDX-License-Identifier: GPL-3.0-or-later
//! A search of the OPAC as an RSS feed, for whoever follows it
//! (docs/specs/opac/search-feed.md).

use std::sync::Arc;

use askama::Template;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::opac::{OpacError, OpacScope};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::repository::DiscoveryReader;
use elzevir_app::search::{SearchQuery, Sort};
use elzevir_web_templates::{FeedItem, SearchFeed};

use crate::AppState;
use crate::catalog::request_origin;
use crate::facets;
use crate::opac::SearchParams;

/// How many titles a feed has, as a new Koha (`numSearchRSSResults`).
const FEED_TITLES: usize = 50;

/// How long a program may keep a feed before it asks again, in seconds.
const FEED_KEPT: &str = "private, max-age=900";

/// The address of the feeds.
pub(crate) const ADDRESS: &str = "/search/rss";

/// Their route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(ADDRESS, get(feed))
}

/// A title of a feed: what the index keeps of it.
struct Found {
    id: i64,
    title: String,
    about: String,
}

/// `GET /search/rss?…`: the titles the search of `/search?…` finds, the last catalogued
/// first, always as a visitor who is not signed in sees them (items 1 to 6).
async fn feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(origin) = request_origin(&state, &headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let ports = state.inner.opac.clone();
    let repository = (state.modules.repository()).map(|access| Arc::clone(&access.port));
    let worker = state.clone();
    let slot = state.search_slot().await;
    let read = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let mut codes = ports.catalog.codes()?;
        let looks_at = worker.inner.i18n.portal().place_looks_at;
        let params =
            SearchParams::from_pairs(&pairs, repository.is_some()).placed(&codes, looks_at, None);
        let reader = (repository.as_deref()).map(|port| port as &dyn DiscoveryReader);
        let query = SearchQuery {
            sort: Some(Sort::Newest),
            ..params.query()
        };
        let sight = OpacSight::Public.scope();
        let mut hits = ports.index.search(&query, sight, 0, FEED_TITLES)?.hits;
        // The index may lag a withdrawal: the database decides, as on the page.
        if let Some(reader) = reader.filter(|_| params.scope == OpacScope::Repository) {
            let ids: Vec<_> = hits.iter().map(|hit| hit.instance).collect();
            let live = reader.published_deposits(&ids)?;
            hits.retain(|hit| live.contains_key(&hit.instance));
        }
        codes.digital_collections =
            facets::digital_collection_names(reader, None, &params.filters)?;
        let asked = params.asked();
        let chosen = facets::chips(asked, asked.filters, &worker.inner.i18n, &codes);
        let what: Vec<String> = Some(asked.query.trim().to_owned())
            .into_iter()
            .chain(chosen.into_iter().map(|chip| chip.label))
            .filter(|words| !words.is_empty())
            .collect();
        let found: Vec<Found> = hits
            .into_iter()
            .map(|hit| Found {
                id: hit.instance.0,
                title: hit.title,
                about: [hit.main_contributor, hit.date]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
            })
            .collect();
        Ok::<_, OpacError>((found, what.join(" · "), asked.url()))
    })
    .await;
    let Ok(Ok((found, what, search))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let library = t.site_name();
    let title = if what.is_empty() {
        t.get_with("opac-feed-new-titles", "name", &library)
    } else {
        format!("{library}: {what}")
    };
    let document = SearchFeed {
        title: readable(&title),
        description: t.get("opac-feed-description"),
        language: t.language().tag(),
        this: format!("{origin}{}", SearchFeed::address_of(&search)),
        search: format!("{origin}{search}"),
        items: found
            .into_iter()
            .map(|found| FeedItem {
                title: readable(&found.title),
                about: readable(&found.about),
                address: format!("{origin}/record/{}", found.id),
            })
            .collect(),
    };
    let Ok(text) = document.render() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut answer = text.into_response();
    let kept = answer.headers_mut();
    kept.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/rss+xml; charset=utf-8"),
    );
    kept.insert(header::CACHE_CONTROL, HeaderValue::from_static(FEED_KEPT));
    answer
}

/// `text` without the control characters that XML does not take.
fn readable(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_do_not_reach_the_document() {
        assert_eq!(readable("Contos\u{8}\u{1f} de\u{ffff} lá"), "Contos de lá");
    }
}
