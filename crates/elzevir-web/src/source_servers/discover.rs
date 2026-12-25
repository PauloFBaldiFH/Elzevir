// SPDX-License-Identifier: GPL-3.0-or-later
//! The discovery of other servers from the screen (docs/specs/catalog/copy-cataloging.md,
//! items 41 to 41e): what it will ask, how far it went, and what it found to choose from.

use std::collections::BTreeSet;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::server_discovery::{
    Discovered, Discoveries, DiscoveryCommand, Outcome, Progress, Reservation, RunState, Useless,
    Verdict, read_countries, server_key,
};
use elzevir_app::source_servers::{ServerCommand, compact};
use elzevir_web_templates::{
    DiscoveredServers, DiscoveryAction, DiscoveryTab, I18n, ImportedServer, LeftOutServer,
    ServerDiscoveryPage,
};
use serde::Deserialize;

use super::list::{address, format_of, number};
use super::{Port, change, open, servers, testing};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page.
const PAGE: &str = "/equipe/admin/servidores/descobrir";
/// Most servers on one page of the results.
const PAGE_SIZE: usize = 100;

/// Which results are shown.
#[derive(Debug, Default, Deserialize)]
pub(super) struct Shown {
    #[serde(default)]
    resultado: String,
    #[serde(default)]
    pagina: Option<usize>,
}

/// What the page sends.
#[derive(Debug, Deserialize)]
pub(super) struct Sent {
    #[serde(default)]
    csrf: String,
    acao: String,
    #[serde(default)]
    paises: String,
}

/// What is kept of the last discovery: how far it went, and the servers with the outcome
/// shown.
struct Kept {
    progress: Option<Progress>,
    found: Vec<Discovered>,
}

/// `GET /equipe/admin/servidores/descobrir`.
pub(super) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Shown>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, list)) => shown_page(&state, (&session, &list), &asked, None).await,
        Err(response) => *response,
    }
}

/// `POST /equipe/admin/servidores/descobrir`: starts one, stops it for now, or goes on.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let (session, list) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = match sent.acao.as_str() {
        "comecar" => match read_countries(&sent.paises) {
            Ok(countries) => DiscoveryCommand::Start { countries },
            Err(part) => {
                let refused = Some((sent.paises, part));
                let results = Shown::default();
                return shown_page(&state, (&session, &list), &results, refused).await;
            }
        },
        "pausar" => DiscoveryCommand::Pause,
        "continuar" => DiscoveryCommand::Resume,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match change(&list, &session, ServerCommand::Discovery(command)).await {
        Ok(Ok(_)) => Redirect::to(PAGE).into_response(),
        Ok(Err(_)) => StatusCode::BAD_REQUEST.into_response(),
        Err(response) => *response,
    }
}

/// The page, with the countries typed and the part refused, if any.
async fn shown_page(
    state: &AppState,
    (session, list): (&ActiveSession, &Port),
    asked: &Shown,
    refused: Option<(String, String)>,
) -> Response {
    let Some(discoveries) = state.copying.discovery.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let listed = match servers(list).await {
        Ok(listed) => listed,
        Err(response) => return *response,
    };
    let outcome = Outcome::from_name(&asked.resultado).unwrap_or(Outcome::Usable);
    let read = tokio::task::spawn_blocking(move || kept(&*discoveries, outcome)).await;
    let Ok(Some(mut kept)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    // A server that entered the list since is no longer something to choose.
    let known: BTreeSet<String> = listed
        .iter()
        .map(|server| server_key(&server.entry))
        .collect();
    kept.found
        .retain(|one| !known.contains(&server_key(&one.entry)));
    let t = &state.inner.i18n;
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let (countries, refused) = if let Some((typed, part)) = refused {
        let why = t.get_with("sources-discovery-countries-refused", "part", &part);
        (typed, Some(why))
    } else {
        let asked_last = kept.progress.as_ref().map(|run| run.countries.join(", "));
        (asked_last.unwrap_or_default(), None)
    };
    let state_now = kept.progress.as_ref().map(|run| run.state);
    let body = render(&ServerDiscoveryPage {
        t,
        csrf: &session.csrf,
        refused,
        countries,
        lines: kept
            .progress
            .as_ref()
            .map_or_else(Vec::new, |run| lines(t, run)),
        action: state_now.and_then(|state| action(t, state)),
        running: state_now == Some(RunState::Running),
        tabs: kept
            .progress
            .as_ref()
            .map_or_else(Vec::new, |run| tabs(t, run, outcome)),
        results: kept
            .progress
            .is_some()
            .then(|| results(t, &kept.found, outcome, asked.pagina.unwrap_or(1))),
    });
    (status, body).into_response()
}

fn kept(port: &dyn Discoveries, outcome: Outcome) -> Option<Kept> {
    let progress = port.progress().ok()?;
    let found = if progress.is_some() {
        port.discovered(outcome).ok()?
    } else {
        Vec::new()
    };
    Some(Kept { progress, found })
}

/// How far the discovery went, in words.
fn lines(t: &I18n, run: &Progress) -> Vec<String> {
    let mut lines = vec![
        t.get(&format!("sources-discovery-{}", run.state.as_str())),
        t.get_numbers(
            "sources-discovery-pages",
            &[
                ("read", number(run.pages)),
                ("all", number(Progress::all_pages())),
            ],
        ),
        t.get_numbers(
            "sources-discovery-servers",
            &[
                ("tested", number(run.all_tested())),
                ("all", number(run.servers)),
            ],
        ),
    ];
    if run.pages_failed > 0 {
        let failed = [("count", number(run.pages_failed))];
        lines.push(t.get_numbers("sources-discovery-pages-failed", &failed));
    }
    if !run.countries.is_empty() {
        let countries = run.countries.join(", ");
        lines.push(t.get_with("sources-discovery-limited", "countries", &countries));
    }
    lines
}

fn action(t: &I18n, state: RunState) -> Option<DiscoveryAction> {
    let (value, key) = match state {
        RunState::Running => ("pausar", "sources-discovery-pause"),
        RunState::Paused => ("continuar", "sources-discovery-resume"),
        RunState::Finished => return None,
    };
    let text = t.get(key);
    Some(DiscoveryAction { value, text })
}

/// The outcomes, each with how many servers had it.
fn tabs(t: &I18n, run: &Progress, chosen: Outcome) -> Vec<DiscoveryTab> {
    [Outcome::Usable]
        .into_iter()
        .chain(Outcome::LEFT_OUT)
        .map(|outcome| {
            let count = run.tested.get(&outcome).copied().unwrap_or(0);
            DiscoveryTab {
                label: t.get_numbers(
                    &format!("sources-discovery-tab-{}", outcome.as_str()),
                    &[("count", number(count))],
                ),
                url: format!("{PAGE}?resultado={}", outcome.as_str()),
                current: outcome == chosen,
            }
        })
        .collect()
}

/// One page of the servers `found` with `outcome`.
fn results(t: &I18n, found: &[Discovered], outcome: Outcome, page: usize) -> DiscoveredServers {
    let pages = found.len().div_ceil(PAGE_SIZE).max(1);
    let page = page.clamp(1, pages);
    let on_page: Vec<&Discovered> = found
        .iter()
        .skip((page - 1).saturating_mul(PAGE_SIZE))
        .take(PAGE_SIZE)
        .collect();
    let link = |page: usize| format!("{PAGE}?resultado={}&pagina={page}", outcome.as_str());
    let usable = outcome == Outcome::Usable;
    let (choose, left_out) = if usable {
        let choose = on_page
            .iter()
            .zip(1..)
            .map(|(one, place)| offer(t, one, place));
        (choose.collect(), Vec::new())
    } else {
        (
            Vec::new(),
            on_page.iter().map(|one| kept_out(t, one)).collect(),
        )
    };
    let entries: Vec<_> = on_page.iter().map(|one| &one.entry).collect();
    DiscoveredServers {
        count: t.get_numbers(
            "sources-discovery-count",
            &[
                ("count", number(found.len())),
                ("page", number(page)),
                ("pages", number(pages)),
            ],
        ),
        list: if usable {
            compact(&entries)
        } else {
            String::new()
        },
        choose,
        left_out,
        previous: (page > 1).then(|| link(page - 1)),
        next: (page < pages).then(|| link(page + 1)),
    }
}

/// A usable server, as the `place`th of the list the confirmation carries.
fn offer(t: &I18n, one: &Discovered, place: usize) -> ImportedServer {
    let entry = &one.entry;
    let mut notes = Vec::new();
    if let Verdict::Reserved(why) = &one.verdict {
        notes.push(t.get(match why {
            Reservation::Slow => "sources-discovery-slow",
            Reservation::Unsteady => "sources-discovery-unsteady",
        }));
    }
    if one.libraries > 1 {
        let libraries = [("count", number(one.libraries))];
        notes.push(t.get_numbers("sources-discovery-libraries", &libraries));
    }
    ImportedServer {
        place,
        label: t.get_with("sources-import-choose", "name", &entry.name),
        name: entry.name.clone(),
        records: t.get(&format!("sources-records-{}", entry.records.as_str())),
        format: format_of(&entry.access),
        address: address(&entry.access),
        country: entry.country.clone().unwrap_or_default(),
        notes,
    }
}

fn kept_out(t: &I18n, one: &Discovered) -> LeftOutServer {
    let why = match &one.verdict {
        Verdict::Ready | Verdict::Reserved(_) => String::new(),
        Verdict::NeedsPassword(said) => t.get_with("sources-discovery-password", "said", said),
        Verdict::Moved(to) => t.get_with("sources-discovery-moved", "address", to),
        Verdict::Useless(Useless::FindsAnything) => t.get("sources-discovery-finds-anything"),
        Verdict::Useless(Useless::FindsNothing) => t.get("sources-discovery-finds-nothing"),
        Verdict::Failed(step, why) => testing::reason(t, &one.entry, *step, why),
    };
    LeftOutServer {
        name: one.entry.name.clone(),
        address: address(&one.entry.access),
        day: shown(t, one.checked),
        why,
    }
}

/// Whether the screen of servers offers the discovery.
pub(super) fn offered(state: &AppState) -> bool {
    state.copying.discovery.is_some()
}
