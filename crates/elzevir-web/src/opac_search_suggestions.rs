// SPDX-License-Identifier: GPL-3.0-or-later
//! What the OPAC's search field suggests while someone types
//! (docs/specs/interface/bar-suggestions.md, items 12 to 15; evolution roadmap item W4-20):
//! titles, agents and controlled subjects, and only what a search by the same visitor
//! would find (docs/specs/catalog/opac-visibility.md).

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::search::{Facet, Filter, SearchHit, SearchQuery, SearchScope};
use elzevir_web_templates::{BarSuggestion, BarSuggestions, I18n, url_encode};
use serde::Deserialize;

use crate::bar_suggestions::{searchable, titles};
use crate::icons::{agent_icon, subject_icon};
use crate::{AppState, render};

/// Agents, and subjects, suggested (item 13).
const AUTHORITIES: usize = 3;

/// Authorities read to fill them: those the visitor would find nothing by are passed over.
const CANDIDATES: usize = 12;

/// The search of the OPAC: its results, the count of its panel and its suggestions.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/search", get(crate::opac::search))
        .route("/search/contagem", get(crate::opac::count))
        .route("/search/sugestoes", get(suggest))
}

/// What the script sends.
#[derive(Deserialize)]
pub(crate) struct Typed {
    /// The scope chosen in the bar, when the OPAC has more than one.
    #[serde(default)]
    escopo: String,
    /// The text in the field.
    #[serde(default)]
    q: String,
}

/// `GET /search/sugestoes?escopo=&q=`: the list under the field, or 204 when there is
/// nothing to suggest. Without a sign-in; a patron the rules do not hold for is suggested
/// what they find.
pub(crate) async fn suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(typed): Query<Typed>,
) -> Response {
    let catalog = matches!(typed.escopo.as_str(), "" | "acervo");
    let Some(text) = searchable(&typed.q).filter(|_| catalog) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let patron = crate::opac_rules::signed_in(&state, &headers);
    let reader = state.clone();
    let slot = state.search_slot().await;
    let found = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let sight = crate::opac_rules::sight_of(&reader, patron);
        entries(&reader, sight.scope(), &text).map(|entries| (entries, sight))
    })
    .await;
    let Ok(Some((entries, sight))) = found else {
        // The search itself still answers (item 9).
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let answer = if entries.is_empty() {
        StatusCode::NO_CONTENT.into_response()
    } else {
        render(&BarSuggestions {
            t: &state.inner.i18n,
            entries,
        })
    };
    crate::opac::kept_by_no_cache(answer, sight)
}

/// The suggestions for `text` among what `scope` sees; `None` when an index cannot be read.
fn entries(state: &AppState, scope: SearchScope, text: &str) -> Option<Vec<BarSuggestion>> {
    let t = &state.inner.i18n;
    let authorities = &state.inner.staff_ports.suggestions;
    let mut entries: Vec<_> = titles(state, text, scope)?.into_iter().map(title).collect();
    let agents = authorities.agents(text, CANDIDATES).ok()?;
    let agents = agents
        .into_iter()
        .map(|found| (agent_icon(found.kind), found.heading));
    entries.extend(findable(state, scope, Facet::Author, agents)?.map(|found| of(t, found)));
    let subjects = authorities.subjects(text, CANDIDATES).ok()?;
    let subjects = subjects
        .into_iter()
        .map(|found| (subject_icon(found.kind), found.heading));
    entries.extend(findable(state, scope, Facet::Subject, subjects)?.map(|found| of(t, found)));
    Some(entries)
}

/// A heading that finds something, with its icon.
type Heading = (&'static str, Facet, String);

/// The first headings of `candidates` that a search in `scope` finds a record by: one that
/// only hidden records carry is not said to exist.
fn findable(
    state: &AppState,
    scope: SearchScope,
    facet: Facet,
    candidates: impl Iterator<Item = (&'static str, String)>,
) -> Option<impl Iterator<Item = Heading>> {
    let index = &state.inner.opac.index;
    let mut kept = Vec::new();
    for (icon, heading) in candidates {
        let filters = [Filter {
            facet,
            value: heading.clone(),
        }];
        let asked = SearchQuery {
            filters: &filters,
            ..SearchQuery::words("")
        };
        if index.search(&asked, scope, 0, 1).ok()?.total > 0 {
            kept.push((icon, facet, heading));
        }
        if kept.len() == AUTHORITIES {
            break;
        }
    }
    Some(kept.into_iter())
}

/// A title, which opens its record.
fn title(hit: SearchHit) -> BarSuggestion {
    let detail: Vec<String> = hit.main_contributor.into_iter().chain(hit.date).collect();
    BarSuggestion {
        icon: "bar-catalog",
        href: format!("/record/{}", hit.instance.0),
        heading: hit.title,
        detail: detail.join(" · "),
    }
}

/// A heading, which opens the search for what carries it. What it is comes in words, for
/// who does not know the icons.
fn of(t: &I18n, (icon, facet, heading): Heading) -> BarSuggestion {
    let filter = url_encode(&format!("{}:{heading}", facet.name()));
    BarSuggestion {
        icon,
        href: format!("/search?f={filter}"),
        heading,
        detail: t.get(&format!("facet-{}", facet.name())),
    }
}
