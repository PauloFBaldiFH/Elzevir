// SPDX-License-Identifier: GPL-3.0-or-later
//! The system map and the "Go to" scope (interface §22 item 18; evolution roadmap item
//! W1-5c): every screen the operator may open, under its hub, drawn from the registry of
//! staff screens, and the search that finds one by its name or its search words.

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_duplicates::folded;
use elzevir_web_templates::{BarPin, HubLink, I18n, MapHub, StaffMap};

use crate::generated::staff_screens::{HUBS, SCREENS};
use crate::screens::Screen;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The map's address, which the "Go to" scope searches.
pub(crate) const PATH: &str = "/equipe/mapa";

/// The staff home, whose own screens head the map.
const HOME: (&str, &str, &str, &str) = ("home", "/equipe", "staff-home-title", "admin");

/// The longest filter read; the field allows no more.
const MAX_QUERY: usize = 200;

/// `GET /equipe/mapa?q=`: the map of the screens this operator may open, filtered by `q`.
/// A filter that leaves exactly one screen opens it, so "Go to" with a precise word goes
/// straight there (§22 item 18).
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let query: String = pairs
        .iter()
        .rev()
        .find(|(name, _)| name == "q")
        .map(|(_, value)| value.trim().chars().take(MAX_QUERY).collect())
        .unwrap_or_default();
    let t = &state.inner.i18n;
    let words = query_words(&query);
    let mut hubs: Vec<MapHub> = std::iter::once(HOME)
        .chain(
            HUBS.iter()
                .map(|hub| (hub.key, hub.route, hub.name_key, hub.tone)),
        )
        .filter_map(|(key, route, name_key, tone)| {
            let links: Vec<HubLink> = listed()
                .filter(|screen| {
                    screen.hub == key
                        && (screen.allowed)(&state, &session)
                        && matches(&words, &t.get(screen.name_key), screen.words)
                })
                .map(|screen| link(screen, &state, &session))
                .collect();
            (!links.is_empty()).then(|| MapHub {
                name: t.get(name_key),
                href: route,
                tone,
                links,
            })
        })
        .collect();
    let total: usize = hubs.iter().map(|hub| hub.links.len()).sum();
    if !words.is_empty()
        && total == 1
        && let Some(href) = hubs
            .first()
            .and_then(|hub| hub.links.first())
            .and_then(|link| link.href.clone())
    {
        return Redirect::to(&href).into_response();
    }
    let status = if total == 0 {
        t.get_with("map-none", "query", &query)
    } else {
        t.get_numbers(
            "map-count",
            &[("count", u64::try_from(total).unwrap_or(u64::MAX))],
        )
    };
    if words.is_empty() {
        // Listed again under their hubs, and so not counted (personal-navigation.md, item 5).
        let pins = crate::personal_nav::of(&state, &session).await.pins;
        if !pins.is_empty() {
            hubs.insert(0, pinned(t, &pins));
        }
    }
    render(&StaffMap {
        t,
        query,
        hubs,
        status,
    })
}

/// The screens the map lists, whoever may open them.
pub(crate) fn listed() -> impl Iterator<Item = &'static Screen> {
    SCREENS.iter().filter(|screen| shown(screen))
}

/// The section of the account's pinned screens, whose heading leads to where they are
/// chosen.
fn pinned(t: &I18n, pins: &[BarPin]) -> MapHub {
    MapHub {
        name: t.get("nav-pins"),
        href: crate::personal_nav::PATH,
        tone: "admin",
        links: pins
            .iter()
            .map(|pin| HubLink {
                href: Some(pin.link.href.to_owned()),
                text: t.get(pin.link.label_key),
                keys: pin.keys(),
            })
            .collect(),
    }
}

/// Whether the map lists `screen`: what its hub page lists (a screen with no parameter that
/// answers alone), but not the hub pages, which head their sections, nor the map itself.
pub(crate) fn shown(screen: &Screen) -> bool {
    screen.kind != "hub"
        && !screen.route.contains('{')
        && screen.from.is_none()
        && screen.route != PATH
}

/// A screen's link, with the bar letter that leads to it when there is one.
fn link(screen: &Screen, state: &AppState, session: &ActiveSession) -> HubLink {
    HubLink {
        href: Some(screen.route.to_owned()),
        text: state.inner.i18n.get(screen.name_key),
        keys: crate::hub_pages::scope_keys(screen, state, session),
    }
}

/// The words of a filter, folded as names compare: lower case and without accents.
pub(crate) fn query_words(query: &str) -> Vec<String> {
    folded(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether every word of the filter starts a word of the screen's name or one of its search
/// words, so "feriado" finds the calendar and "regr circ" the circulation rules. An empty
/// filter keeps every screen.
pub(crate) fn matches(query: &[String], name: &str, words: &[&str]) -> bool {
    let name = folded(name);
    let own: Vec<String> = words.iter().map(|word| folded(word)).collect();
    let known: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .chain(own.iter().map(String::as_str))
        .filter(|word| !word.is_empty())
        .collect();
    query
        .iter()
        .all(|word| known.iter().any(|known| known.starts_with(word.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str, name: &str, words: &[&str]) -> bool {
        matches(&query_words(query), name, words)
    }

    #[test]
    fn a_filter_finds_a_screen_by_the_start_of_its_words_without_case_or_accents() {
        let words = ["holiday", "feriado", "fechamento"];
        assert!(found("", "Library calendar", &words));
        assert!(found("Feriado", "Library calendar", &words));
        assert!(found("FERIADOS", "Calendário da biblioteca", &["feriados"]));
        assert!(found("calendario", "Calendário da biblioteca", &[]));
        assert!(found("cal bib", "Calendário da biblioteca", &[]));
        assert!(found("fech", "Library calendar", &words));
        // Every word must be found, and a word inside another does not count.
        assert!(!found("feriado multa", "Library calendar", &words));
        assert!(!found("riado", "Library calendar", &words));
        assert!(!found("rules", "Library calendar", &words));
    }

    #[test]
    fn punctuation_and_spacing_do_not_count_as_words() {
        assert_eq!(
            query_words("  regras, de  circulação! "),
            ["regras", "de", "circulacao"]
        );
        assert!(query_words(" -- ").is_empty());
    }
}
