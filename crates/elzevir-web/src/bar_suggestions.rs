// SPDX-License-Identifier: GPL-3.0-or-later
//! What the top bar suggests while someone types
//! (docs/specs/interface/bar-suggestions.md; evolution roadmap item W4-20): titles and
//! agents in the Catalog scope, agents and controlled subjects in the Authorities scope,
//! and nothing in any other, where a barcode or a patron's name may be what is typed.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_search::MAX_LOOKUP;
use elzevir_app::field_search::{FieldQuery, FieldTerm, SearchField, Truncation, WordMatch};
use elzevir_app::listing::FamilyHead;
use elzevir_app::search::{Facet, SearchHit, SearchQuery, SearchScope};
use elzevir_app::suggestions::{AgentSuggestion, SubjectSuggestion};
use elzevir_web_templates::{BarSuggestion, BarSuggestions, I18n, url_encode};
use serde::Deserialize;

use crate::icons::{agent_icon, subject_icon};
use crate::staff::current_session;
use crate::{AppState, render};

/// The address the bar's script asks.
pub(crate) const PATH: &str = "/equipe/barra/sugestoes";

/// Fewer characters than this suggest nothing (item 3).
const SHORTEST: usize = 3;

/// Titles suggested in the Catalog scope and in the OPAC (items 2 and 13).
const TITLES: usize = 5;

/// Instances read to fill the titles: those of one Work count once.
const HITS: usize = 20;

/// Agents suggested in the Catalog scope.
const AUTHORS: usize = 3;

/// Agents, and subjects, suggested in the Authorities scope.
const AUTHORITIES: usize = 4;

/// What the script sends.
#[derive(Deserialize)]
pub(crate) struct Typed {
    /// The scope chosen in the bar.
    #[serde(default)]
    escopo: String,
    /// The text in the field.
    #[serde(default)]
    q: String,
}

/// What a scope suggests.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Catalog,
    Authorities,
}

impl Source {
    /// The source of a scope, by its key; `None` for the ones that suggest nothing (item 1).
    fn of(scope: &str) -> Option<Self> {
        match scope {
            "acervo" => Some(Self::Catalog),
            "autoridades" => Some(Self::Authorities),
            _ => None,
        }
    }
}

/// The text to look for; `None` when it is too short or has no letter, as a barcode, a card
/// number and an ISBN (item 3).
pub(crate) fn searchable(typed: &str) -> Option<String> {
    let text: String = typed.trim().chars().take(MAX_LOOKUP).collect();
    (text.chars().count() >= SHORTEST && text.chars().any(char::is_alphabetic)).then_some(text)
}

/// `GET /equipe/barra/sugestoes?escopo=&q=`: the list under the field, or 204 when there is
/// nothing to suggest.
pub(crate) async fn suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(typed): Query<Typed>,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (Some(source), Some(text)) = (Source::of(&typed.escopo), searchable(&typed.q)) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let reader = state.clone();
    let Ok(Some(entries)) =
        tokio::task::spawn_blocking(move || entries(&reader, source, &text)).await
    else {
        // The search itself still answers; only the help while typing is missing (item 9).
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if entries.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    render(&BarSuggestions {
        t: &state.inner.i18n,
        entries,
    })
}

/// The suggestions of `source` for `text`; `None` when an index cannot be read.
fn entries(state: &AppState, source: Source, text: &str) -> Option<Vec<BarSuggestion>> {
    let t = &state.inner.i18n;
    let authorities = &state.inner.staff_ports.suggestions;
    let mut entries = Vec::new();
    if source == Source::Catalog {
        entries.extend(
            titles(state, text, SearchScope::Staff)?
                .into_iter()
                .map(title),
        );
        let agents = authorities.agents(text, AUTHORS).ok()?;
        entries.extend(agents.into_iter().map(|found| agent(t, found)));
    } else {
        let agents = authorities.agents(text, AUTHORITIES).ok()?;
        entries.extend(agents.into_iter().map(|found| agent(t, found)));
        let subjects = authorities.subjects(text, AUTHORITIES).ok()?;
        entries.extend(subjects.into_iter().map(|found| subject(t, found)));
    }
    Some(entries)
}

/// The records `scope` sees with a title in which every word typed starts a word, one per
/// Work.
pub(crate) fn titles(state: &AppState, text: &str, scope: SearchScope) -> Option<Vec<SearchHit>> {
    let index = Arc::clone(&state.inner.opac.index);
    let words = FieldQuery::Term(FieldTerm {
        field: SearchField::Title,
        matching: WordMatch::All,
        text: text.to_owned(),
        // The last word is still being typed, whatever the library chose for the search box.
        truncation: Truncation::Right,
    });
    let asked = SearchQuery {
        rows: Some(&words),
        ..SearchQuery::words("")
    };
    let mut hits = index.search(&asked, scope, 0, HITS).ok()?.hits;
    let mut seen = BTreeSet::new();
    hits.retain(|hit| seen.insert(hit.work.0));
    hits.truncate(TITLES);
    Some(hits)
}

/// A title, which opens its family in the catalog.
fn title(hit: SearchHit) -> BarSuggestion {
    let head = hit.hub.map_or(FamilyHead::Work(hit.work), FamilyHead::Hub);
    let detail: Vec<String> = hit.main_contributor.into_iter().chain(hit.date).collect();
    BarSuggestion {
        icon: "bar-catalog",
        href: crate::editing::family_page(head),
        heading: hit.title,
        detail: detail.join(" · "),
    }
}

/// An agent, which opens the Works that name it.
fn agent(t: &I18n, found: AgentSuggestion) -> BarSuggestion {
    BarSuggestion {
        icon: agent_icon(found.kind),
        href: works_of(Facet::Author, &found.heading),
        heading: found.heading,
        detail: works(t, found.works),
    }
}

/// A subject, which opens the Works about it.
fn subject(t: &I18n, found: SubjectSuggestion) -> BarSuggestion {
    BarSuggestion {
        icon: subject_icon(found.kind),
        href: works_of(Facet::Subject, &found.heading),
        heading: found.heading,
        detail: works(t, found.works),
    }
}

fn works(t: &I18n, count: u64) -> String {
    t.get_numbers("authority-list-works", &[("count", count)])
}

/// The catalog filtered by a heading, as the list of authorities leads to it
/// (docs/specs/catalog/authorities.md, item 38).
fn works_of(facet: Facet, heading: &str) -> String {
    let filter = format!("{}:{heading}", facet.name());
    format!("/equipe/acervo?f={}", url_encode(&filter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_searches_of_the_catalog_suggest() {
        assert!(Source::of("acervo").is_some() && Source::of("autoridades").is_some());
        for scope in [
            "leitores",
            "devolucao",
            "renovacao",
            "repositorios",
            "ir",
            "",
        ] {
            assert!(Source::of(scope).is_none(), "{scope}");
        }
    }

    #[test]
    fn a_code_and_two_letters_are_not_looked_for() {
        for typed in ["", "ca", " ca ", "0001234", "978-85-359-0277-5", "12.345"] {
            assert_eq!(searchable(typed), None, "{typed}");
        }
        assert_eq!(searchable(" águ ").as_deref(), Some("águ"));
        assert_eq!(searchable("1984 or").as_deref(), Some("1984 or"));
        let long = "a".repeat(MAX_LOOKUP + 50);
        assert_eq!(searchable(&long).map(|text| text.len()), Some(MAX_LOOKUP));
    }
}
