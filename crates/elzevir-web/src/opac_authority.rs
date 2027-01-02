// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a name or a subject in the OPAC (docs/specs/catalog/authorities.md, items
//! 125 to 132).

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::authority_public::PublicAuthority;
use elzevir_app::authority_relatives::Relative;
use elzevir_app::authority_search::AuthorityClass;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::opac::{self, OpacError, OpacScope, OpacSearch, Refined, ResultsPage};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::search::{Facet, Filter, SearchQuery};
use elzevir_domain::catalog::{AgentId, SubjectId, SubjectKind};
use elzevir_domain::search_order::Sort;
use elzevir_web_templates::{
    AuthorityTitle, AuthorityTitles, HeadingAround, I18n, OpacAuthority, PlaceLine, url_encode,
};

use crate::facets::{FILTER_PARAM, OPAC_SEARCH, SORT_PARAM};
use crate::patron_login::no_store;
use crate::{AppState, render};

/// How many headings of each relation the page names at most (item 129).
const AROUND_SHOWN: usize = 10;

/// The pages of the names and of the subjects.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/author/{id}", get(author))
        .route("/subject/{id}", get(subject))
}

/// Where the page of `authority` is.
pub(crate) fn address(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(AgentId(id)) => format!("/author/{id}"),
        LinkedAuthority::Subject(SubjectId(id)) => format!("/subject/{id}"),
    }
}

/// `GET /author/{id}` (item 125).
async fn author(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let id = id
        .parse()
        .ok()
        .map(|id| LinkedAuthority::Agent(AgentId(id)));
    page(&state, &headers, id).await
}

/// `GET /subject/{id}` (item 125).
async fn subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let id = (id.parse().ok()).map(|id| LinkedAuthority::Subject(SubjectId(id)));
    page(&state, &headers, id).await
}

/// What was read for a page.
enum Found {
    /// The authority, the lists of its titles and the headings around it.
    Page(Box<(PublicAuthority, Vec<Titles>, Vec<Around>)>),
    /// A merge left this one in its place (item 126).
    Merged(LinkedAuthority),
    /// None with titles for who asks.
    Missing,
}

/// A list of titles, by the filter that finds them.
struct Titles {
    name_key: &'static str,
    filter: Filter,
    found: ResultsPage,
}

/// The headings of one relation, with how many titles each has.
type Around = (&'static str, Vec<(Relative, usize)>);

async fn page(state: &AppState, headers: &HeaderMap, asked: Option<LinkedAuthority>) -> Response {
    let Some(asked) = asked else {
        return crate::opac::not_found(state);
    };
    let viewer = crate::opac_rules::viewer(state, headers);
    let worker = state.clone();
    let slot = state.search_slot().await;
    let found = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        read(&worker, asked, crate::opac_rules::sight_of(&worker, viewer))
    })
    .await;
    match found {
        // What shows is the library's choice of now, and the rules may hold less for who
        // asks: kept by no cache (item 128).
        Ok(Ok(Found::Page(read))) => no_store(shown(&state.inner.i18n, *read)),
        Ok(Ok(Found::Merged(kept))) => {
            let moved = StatusCode::MOVED_PERMANENTLY.into_response();
            no_store(crate::opac::merged(&address(kept), moved))
        }
        Ok(Ok(Found::Missing)) => no_store(crate::opac::not_found(state)),
        _ => crate::opac::unavailable(),
    }
}

/// Reads the page of `asked` as `sight` shows the catalog.
fn read(state: &AppState, asked: LinkedAuthority, sight: OpacSight) -> Result<Found, OpacError> {
    let authorities = &*state.inner.staff_ports.authorities;
    let Some(authority) = authorities.public_authority(asked)? else {
        let kept = authorities.merged_into(asked)?;
        return Ok(kept.map_or(Found::Missing, Found::Merged));
    };
    let mut titles = Vec::new();
    for (name_key, facet) in lists(authority.kind) {
        let filter = Filter {
            facet: *facet,
            value: authority.heading.clone(),
        };
        let found = titled(state, &filter, sight)?;
        if found.total > 0 {
            titles.push(Titles {
                name_key,
                filter,
                found,
            });
        }
    }
    if titles.is_empty() {
        return Ok(Found::Missing);
    }
    let around = if state.technical().authority_hierarchy().value {
        around(state, asked, sight)?
    } else {
        Vec::new()
    };
    Ok(Found::Page(Box::new((authority, titles, around))))
}

/// The lists of titles of a class: who may take part in a title has two (item 130).
const fn lists(kind: SubjectKind) -> &'static [(&'static str, Facet)] {
    match kind {
        SubjectKind::GenreForm => &[("opac-authority-of-genre", Facet::Genre)],
        _ if kind.agent().is_some() => &[
            ("opac-authority-by", Facet::Author),
            ("opac-authority-about", Facet::Subject),
        ],
        _ => &[("opac-authority-about", Facet::Subject)],
    }
}

/// The titles `filter` finds for `sight`, those published last first.
fn titled(state: &AppState, filter: &Filter, sight: OpacSight) -> Result<ResultsPage, OpacError> {
    let ports = &state.inner.opac;
    let asked = OpacSearch {
        text: "",
        scope: OpacScope::Catalog,
        collection: None,
        page: 1,
        refined: Refined {
            filters: std::slice::from_ref(filter),
            sort: Some(Sort::Date),
            ..Refined::default()
        },
        sight,
    };
    opac::search(&*ports.index, &*ports.catalog, None, &asked)
}

/// The headings around `authority` that have titles for `sight` (item 129).
fn around(
    state: &AppState,
    authority: LinkedAuthority,
    sight: OpacSight,
) -> Result<Vec<Around>, OpacError> {
    let found = state.inner.staff_ports.authorities.relatives(authority)?;
    let each = [
        ("opac-authority-broader", found.broader),
        ("opac-authority-narrower", found.narrower),
        ("opac-authority-related", found.related),
    ];
    let mut around = Vec::new();
    for (said, all) in each {
        let mut headings = Vec::new();
        for one in all.into_iter().take(AROUND_SHOWN) {
            let filter = Filter {
                facet: match one.authority {
                    LinkedAuthority::Agent(_) => Facet::Author,
                    LinkedAuthority::Subject(_) => Facet::Subject,
                },
                value: one.heading.clone(),
            };
            let query = SearchQuery {
                filters: std::slice::from_ref(&filter),
                ..SearchQuery::words("")
            };
            let index = &*state.inner.opac.index;
            let total = index.search(&query, sight.scope(), 0, 1)?.total;
            if total > 0 {
                headings.push((one, total));
            }
        }
        if !headings.is_empty() {
            around.push((said, headings));
        }
    }
    Ok(around)
}

fn shown(
    t: &I18n,
    (authority, titles, around): (PublicAuthority, Vec<Titles>, Vec<Around>),
) -> Response {
    let count = |total: usize| {
        let count = u64::try_from(total).unwrap_or(u64::MAX);
        t.get_numbers("opac-authority-titles", &[("count", count)])
    };
    let around = around.into_iter().map(|(said, headings)| {
        let headings = headings.into_iter().map(|(one, total)| HeadingAround {
            url: address(one.authority),
            heading: one.heading,
            titles: count(total),
        });
        (said, headings.collect())
    });
    let titles = titles.into_iter().map(|list| AuthorityTitles {
        name_key: list.name_key,
        total: count(list.found.total),
        all: (list.found.has_next).then(|| all_of(&list.filter)),
        rows: list.found.rows.into_iter().map(title).collect(),
    });
    render(&OpacAuthority {
        t,
        heading: &authority.heading,
        icon: crate::icons::subject_icon(authority.kind),
        class_key: authority.kind.agent().map_or_else(
            || crate::record_fields::subject_key(authority.kind),
            crate::record_fields::agent_key,
        ),
        variants: &authority.variants,
        scope: &authority.scope,
        facts: crate::opac_authors::marked(t, &authority.facts),
        around: around.collect(),
        titles: titles.collect(),
    })
}

fn title(row: opac::ResultRow) -> AuthorityTitle {
    let detail = [row.hit.main_contributor, row.hit.date];
    AuthorityTitle {
        id: row.hit.instance.0,
        title: row.hit.title,
        detail: detail.into_iter().flatten().collect::<Vec<_>>().join(", "),
    }
}

/// The search that has every title of `filter`, in the order of the page.
fn all_of(filter: &Filter) -> String {
    let value = url_encode(&format!("{}:{}", filter.facet.name(), filter.value));
    let order = Sort::Date.name();
    format!("{OPAC_SEARCH}?{FILTER_PARAM}={value}&{SORT_PARAM}={order}")
}

/// The page of the one author or subject `filters` ask for, offered above their results
/// (item 125). The search goes on without it when the index of headings cannot be read.
pub(crate) fn of_filter(state: &AppState, filters: &[Filter]) -> Option<PlaceLine> {
    let named = |class: AuthorityClass, facet: Facet| {
        let mut values = filters.iter().filter(|filter| filter.facet == facet);
        let only = values.next().filter(|_| values.next().is_none())?;
        let lookup = state.authority_lookup.as_deref()?;
        let headed = lookup.headed(&[class], &only.value).ok()?;
        Some((only.value.clone(), *headed.first()?))
    };
    let (heading, authority) = named(AuthorityClass::Agent, Facet::Author)
        .or_else(|| named(AuthorityClass::Subject, Facet::Subject))?;
    Some(PlaceLine {
        text: heading,
        url: address(authority),
    })
}
