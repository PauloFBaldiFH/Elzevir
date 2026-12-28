// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority component's suggestions (docs/specs/catalog/editing.md, items 33 to 35
//! and 41 to 44): stored agents and subjects by the start of their name, each with what
//! tells it apart from a homonym, the choice to create the typed one, and the search of
//! the typed one in the authority sources (item 51).

use std::sync::Arc;

use askama::Template;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{AuthorityLink, CatalogReadError};
use elzevir_app::staff::Permission;
use elzevir_app::suggestions::{
    AgentSuggestion, SUGGESTION_LIMIT, SubjectSuggestion, link_sources, lookup_prefix,
};
use elzevir_domain::heading_use::HeadingUse;
use elzevir_web_templates::{FormOption, I18n, RelatorList};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::record_form::{
    RELATORS, agent_kind, agent_label_key, agent_name, subject_kind, subject_names,
};
use crate::staff::current_session;

/// The component's routes: the suggestions and the relators (items 33, 41 to 45).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/sugestoes/agentes", get(suggest_agents))
        .route("/equipe/acervo/sugestoes/assuntos", get(suggest_subjects))
        .route("/equipe/acervo/relatores", get(relators))
}

/// Query string of a suggestion lookup.
#[derive(Deserialize)]
pub(crate) struct SuggestParams {
    #[serde(default)]
    q: String,
    /// The row's kind, by its form name: with it, the list ends with the choice to create
    /// the typed name as one (item 44).
    #[serde(default)]
    kind: Option<String>,
}

/// One entry of the list, as the form's row wants it.
#[derive(Serialize, Debug, PartialEq, Eq)]
struct Suggestion {
    /// The stored entity; absent on the entry that creates one.
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<i64>,
    heading: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    thesaurus: Option<String>,
    /// The kinds of a subject's last subdivisions, by their form names (item 48).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    subdivisions: Vec<&'static str>,
    /// The line under the heading, or the whole label of the entry that creates one.
    detail: String,
    /// Whether choosing it creates the typed name (item 44).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    create: bool,
    /// Whether choosing it searches the typed name in the authority sources (item 51).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sources: bool,
}

/// What a stored entry shows besides its heading, before the screen's language is applied.
struct Found {
    id: i64,
    heading: String,
    kind: &'static str,
    kind_key: &'static str,
    thesaurus: Option<String>,
    subdivisions: Vec<&'static str>,
    links: Vec<AuthorityLink>,
    works: u64,
    /// What its record says the heading is for, while the library shows it (authorities.md,
    /// item 84).
    uses: Option<String>,
}

/// `GET /equipe/acervo/sugestoes/agentes?q=&kind=` (items 33 and 41 to 44).
pub(crate) async fn suggest_agents(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SuggestParams>,
) -> Response {
    let create = params
        .kind
        .as_deref()
        .and_then(agent_kind)
        .map(|(kind, key)| (agent_name(kind), key));
    suggest(&state, &headers, params.q, create, |state, prefix| {
        let port = Arc::clone(&state.inner.staff_ports.suggestions);
        let fit = Fit::of(state, |uses| uses.name);
        let agents = port.agents(prefix, fit.lookup())?;
        let id = |agent: &AgentSuggestion| LinkedAuthority::Agent(agent.id);
        Ok(fit
            .kept(state, agents, id)?
            .into_iter()
            .map(|(agent, uses)| Found {
                uses,
                id: agent.id.0,
                heading: agent.heading,
                kind: agent_name(agent.kind),
                kind_key: agent_label_key(agent.kind),
                thesaurus: None,
                subdivisions: Vec::new(),
                links: agent.links,
                works: agent.works,
            })
            .collect())
    })
    .await
}

/// `GET /equipe/acervo/sugestoes/assuntos?q=&kind=`.
pub(crate) async fn suggest_subjects(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SuggestParams>,
) -> Response {
    let create = params
        .kind
        .as_deref()
        .and_then(subject_kind)
        .and_then(subject_names);
    suggest(&state, &headers, params.q, create, |state, prefix| {
        let port = Arc::clone(&state.inner.staff_ports.suggestions);
        let fit = Fit::of(state, |uses| uses.subject);
        let subjects = port.subjects(prefix, fit.lookup())?;
        let id = |subject: &SubjectSuggestion| LinkedAuthority::Subject(subject.id);
        Ok(fit
            .kept(state, subjects, id)?
            .into_iter()
            .filter_map(|(subject, uses)| {
                let (kind, kind_key) = subject_names(subject.kind)?;
                Some(Found {
                    uses,
                    id: subject.id.0,
                    heading: subject.heading,
                    kind,
                    kind_key,
                    thesaurus: subject.thesaurus,
                    subdivisions: subject
                        .subdivisions
                        .iter()
                        .filter_map(|kind| subject_names(*kind).map(|(name, _)| name))
                        .collect(),
                    links: subject.links,
                    works: subject.works,
                })
            })
            .collect())
    })
    .await
}

/// Which suggestions the library offers for one use of a heading (authorities.md, items 82
/// and 84).
struct Fit {
    fits: fn(HeadingUse) -> bool,
    considers: bool,
    shows: bool,
}

impl Fit {
    fn of(state: &AppState, fits: fn(HeadingUse) -> bool) -> Self {
        let technical = state.technical();
        Self {
            fits,
            considers: technical.consider_heading_use().value,
            shows: technical.show_heading_use().value,
        }
    }

    /// How many to look up, so that a list still fills after some are left out.
    const fn lookup(&self) -> usize {
        if self.considers {
            SUGGESTION_LIMIT * 5
        } else {
            SUGGESTION_LIMIT
        }
    }

    /// The suggestions offered, each with what its heading is for. One whose record says no
    /// use is offered.
    fn kept<S>(
        &self,
        state: &AppState,
        found: Vec<S>,
        authority: impl Fn(&S) -> LinkedAuthority,
    ) -> Result<Vec<(S, Option<String>)>, CatalogReadError> {
        let uses = if self.considers || self.shows {
            let named: Vec<LinkedAuthority> = found.iter().map(&authority).collect();
            state.inner.staff_ports.authorities.heading_uses(&named)?
        } else {
            Vec::new()
        };
        let said = |one: &S| {
            let one = authority(one);
            let found = uses.iter().find(|(named, _)| *named == one);
            found.map(|(_, uses)| *uses)
        };
        Ok(found
            .into_iter()
            .map(|one| {
                let uses = said(&one);
                (one, uses)
            })
            .filter(|(_, uses)| !self.considers || uses.is_none_or(self.fits))
            .take(SUGGESTION_LIMIT)
            .map(|(one, uses)| {
                let shown = uses.filter(|_| self.shows);
                (one, shown.map(|uses| uses_text(&state.inner.i18n, uses)))
            })
            .collect())
    }
}

/// "for name, subject", or "for no use".
pub(crate) fn uses_text(t: &I18n, uses: HeadingUse) -> String {
    let each = [
        (uses.name, "heading-use-name"),
        (uses.subject, "heading-use-subject"),
        (uses.series, "heading-use-series"),
    ];
    let named: Vec<String> = each
        .into_iter()
        .filter(|(used, _)| *used)
        .map(|(_, key)| t.get(key))
        .collect();
    if named.is_empty() {
        t.get("heading-use-none")
    } else {
        t.get_with("heading-use-only", "uses", &named.join(", "))
    }
}

type Lookup = fn(&AppState, &str) -> Result<Vec<Found>, CatalogReadError>;

async fn suggest(
    state: &AppState,
    headers: &HeaderMap,
    typed: String,
    create: Option<(&'static str, &'static str)>,
    lookup: Lookup,
) -> Response {
    let Some(session) = current_session(state, headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(prefix) = lookup_prefix(&typed).map(str::to_owned) else {
        return Json(Vec::<Suggestion>::new()).into_response();
    };
    let reader = state.clone();
    let Ok(Ok(found)) = tokio::task::spawn_blocking(move || lookup(&reader, &prefix)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    // Who only chooses what the catalog has is not offered to create one (quality-rules.md,
    // item 39); the write would refuse it.
    let creates = !state.technical().existing_headings_only().value
        || session.identity.can(Permission::CatalogPolicy);
    let mut list = entries(t, typed.trim(), found, create.filter(|_| creates));
    let sources = state
        .authority_sources
        .as_ref()
        .is_some_and(|sources| !sources(session.identity.id).authority_sources().is_empty());
    if let (true, Some((kind, _))) = (sources, create) {
        list.push(Suggestion {
            id: None,
            heading: typed.trim().to_owned(),
            kind,
            thesaurus: None,
            subdivisions: Vec::new(),
            detail: t.get_texts("suggest-sources", &[("name", typed.trim())]),
            create: false,
            sources: true,
        });
    }
    Json(list).into_response()
}

/// The list in the screen's language, with the entry that creates the typed name last
/// unless it is already one of the same kind (item 44).
fn entries(
    t: &I18n,
    typed: &str,
    found: Vec<Found>,
    create: Option<(&'static str, &'static str)>,
) -> Vec<Suggestion> {
    let exact = |kind: &str| {
        found
            .iter()
            .any(|entry| entry.heading == typed && entry.kind == kind)
    };
    let creating = create.filter(|(kind, _)| !exact(kind));
    let mut list: Vec<Suggestion> = found
        .into_iter()
        .map(|entry| Suggestion {
            id: Some(entry.id),
            detail: detail(t, &entry),
            heading: entry.heading,
            kind: entry.kind,
            thesaurus: entry.thesaurus,
            subdivisions: entry.subdivisions,
            create: false,
            sources: false,
        })
        .collect();
    if let Some((kind, kind_key)) = creating {
        list.push(Suggestion {
            id: None,
            heading: typed.to_owned(),
            kind,
            thesaurus: None,
            subdivisions: Vec::new(),
            detail: t.get_texts(
                "authority-create",
                &[("name", typed), ("kind", &t.get(kind_key))],
            ),
            create: true,
            sources: false,
        });
    }
    list
}

/// Kind, thesaurus, source of the links (or "local") and the number of Works (item 42).
fn detail(t: &I18n, entry: &Found) -> String {
    let sources = link_sources(&entry.links);
    let source = if sources.is_empty() {
        t.get("authority-local")
    } else {
        sources.join(", ")
    };
    let mut parts = vec![t.get(entry.kind_key)];
    parts.extend(entry.thesaurus.clone());
    parts.push(source);
    parts.push(t.get_numbers("authority-works", &[("count", entry.works)]));
    parts.extend(entry.uses.clone());
    parts.join(" · ")
}

/// `GET /equipe/acervo/relatores`: the LC relators, without the deprecated ones, as the
/// `<datalist>` the relator cells name (item 45). The page asks once and keeps it.
pub(crate) async fn relators(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if current_session(&state, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let options = elzevir_data::vocabulary::scheme("relators")
        .map(|scheme| {
            scheme
                .concepts
                .iter()
                .filter(|concept| !concept.deprecated)
                .map(|concept| FormOption {
                    value: concept.code.to_owned(),
                    label: state
                        .inner
                        .i18n
                        .concept("relators", concept.code, concept.label),
                    icon: None,
                })
                .collect()
        })
        .unwrap_or_default();
    let list = RelatorList {
        id: RELATORS,
        options,
    };
    match list.render() {
        Ok(html) => (
            [(axum::http::header::CACHE_CONTROL, "private, max-age=86400")],
            Html(html),
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
