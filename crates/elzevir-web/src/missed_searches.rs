// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public searched for and did not find, in the Portal hub
//! (docs/specs/opac/searches-without-result.md, items 12 to 18): the list, and its three
//! actions.

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::authorities::MAX_SEARCH_TERMS;
use elzevir_app::authority_duplicates::folded;
use elzevir_app::authority_search::{AuthorityClass, AuthorityList, MAX_LOOKUP};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{AgentChange, AgentUpdate, CatalogRefusal, SubjectUpdate};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::missed_searches::{
    KeptDays, MissedSearchBook, MissedSearchFailed, MissedTerm, kept_form,
};
use elzevir_app::search::{SearchQuery, SearchScope};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_web_templates::{
    I18n, MissedAuthorityGroup, MissedAuthorityPage, MissedAuthorityView, MissedKeptView,
    MissedNoisePage, MissedPeriodView, MissedSearchesPage, MissedTermView, NoiseTermView,
    url_encode,
};
use jiff::Span;
use serde::Deserialize;

use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::staff_bar::works_suggestions;
use crate::{AppState, render};

/// The list's address.
const PATH: &str = "/equipe/portal/buscas-sem-resultado";
/// The terms marked as noise.
const NOISE: &str = "/equipe/portal/buscas-sem-resultado/ruido";
/// The authority a term leads to.
const AUTHORITY: &str = "/equipe/portal/buscas-sem-resultado/autoridade";

/// How many terms a page has.
const PER_PAGE: usize = 50;

/// The periods the list may show besides everything that is kept, in days, the one that
/// opens last.
const PERIODS: [u16; 2] = [30, 90];

/// The addresses of the page and of its actions.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(list))
        .route(NOISE, get(noise_list).post(set_noise))
        .route(AUTHORITY, get(find_authority))
        .route(AUTHORITY, post(add_term))
}

/// Whether the operator keeps the portal, and so sees the list (item 12).
pub(crate) fn sees_missed(state: &AppState, session: &ActiveSession) -> bool {
    state.missed_book().is_some() && session.identity.can(Permission::NewsAndPages)
}

/// Whether the operator may lead a term to an authority (item 16).
pub(crate) fn names_missed(state: &AppState, session: &ActiveSession) -> bool {
    sees_missed(state, session)
        && state.authority_lookup.is_some()
        && session.identity.can(Permission::Cataloguing)
}

type Admitted = (ActiveSession, Arc<dyn MissedSearchBook>);

/// The operator and the counts, or the answer to who does not see them.
fn admitted(state: &AppState, headers: &HeaderMap) -> Result<Admitted, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(book) = state.missed_book().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if sees_missed(state, &session) {
        Ok((session, book))
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::NewsAndPages])))
    }
}

/// As [`admitted`], for who also catalogs.
fn cataloguer(state: &AppState, headers: &HeaderMap) -> Result<Admitted, Box<Response>> {
    let admitted = admitted(state, headers)?;
    if names_missed(state, &admitted.0) {
        Ok(admitted)
    } else {
        Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])))
    }
}

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The periods the list shows while the counts are kept for `kept` days.
fn periods_of(kept: KeptDays) -> Vec<u16> {
    PERIODS
        .into_iter()
        .filter(|days| *days < kept.get())
        .chain([kept.get()])
        .collect()
}

/// How many days the counts are kept, read where blocking is allowed; Elzevir's own number
/// when it cannot be read.
fn kept_days(state: &AppState) -> KeptDays {
    state
        .catalog_settings
        .as_ref()
        .and_then(|store| store.catalog_settings().ok())
        .map(|settings| settings.missed_days_in_force())
        .unwrap_or_default()
}

/// The period and the page asked for, and what the action that led here did.
#[derive(Debug, Default, Deserialize)]
struct ListQuery {
    #[serde(default)]
    dias: Option<u16>,
    #[serde(default)]
    pagina: Option<usize>,
    /// The term just marked as noise.
    #[serde(default)]
    ruido: Option<String>,
    /// The term that is counted again.
    #[serde(default)]
    contado: Option<String>,
    /// The term just added to an authority.
    #[serde(default)]
    levado: Option<String>,
    /// The line it was on, which the next term took.
    #[serde(default)]
    linha: Option<usize>,
}

/// `GET /equipe/portal/buscas-sem-resultado?dias=&pagina=` (items 12 to 14).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, book) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(refused) => return *refused,
    };
    let today = today(&state);
    let index = Arc::clone(&state.inner.opac.index);
    let asked = query.pagina.unwrap_or(1).max(1);
    let (asked_days, worker_state) = (query.dias, state.clone());
    let read = move || {
        let kept = kept_days(&worker_state);
        let days = asked_days
            .filter(|days| periods_of(kept).contains(days))
            .unwrap_or_else(|| kept.get().min(PERIODS[1]));
        // The period includes today; a shorter one just chosen holds before its deletion.
        let since = today.saturating_sub(Span::new().days(i32::from(days) - 1));
        let terms = |page: usize| {
            book.missed_terms(since, (page - 1).saturating_mul(PER_PAGE), PER_PAGE)
                .ok()
        };
        let (mut rows, total) = terms(asked)?;
        // A page left empty by the last action shows the one before it.
        let page = asked.min(total.div_ceil(PER_PAGE).max(1));
        if page != asked {
            rows = terms(page)?.0;
        }
        let rows = rows
            .into_iter()
            .map(|row| {
                let found = index.search(&SearchQuery::words(&row.term), SearchScope::Public, 0, 1);
                (row, found.ok().map(|found| found.total))
            })
            .collect::<Vec<_>>();
        Some((rows, total, (page, days, kept)))
    };
    let Ok(Some((rows, total, (page, days, kept)))) = tokio::task::spawn_blocking(read).await
    else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let last = rows.len().saturating_sub(1);
    let line = query.linha.map(|line| line.min(last));
    let address = |page: usize| format!("{PATH}?dias={days}&pagina={page}");
    render(&MissedSearchesPage {
        t,
        csrf: &session.csrf,
        periods: periods(t, kept, days),
        days,
        page,
        total: t.get_numbers("missed-total", &[("count", count(total))]),
        rows: rows
            .into_iter()
            .enumerate()
            .map(|(at, (row, found))| view(&state, &session, row, found, line == Some(at)))
            .collect(),
        previous: (page > 1).then(|| address(page - 1)),
        next: (page.saturating_mul(PER_PAGE) < total).then(|| address(page + 1)),
        notice: notice(t, &query),
        marked: query.ruido,
        kept: kept_text(&state, &session, kept),
    })
}

fn periods(t: &I18n, kept: KeptDays, shown: u16) -> Vec<MissedPeriodView> {
    periods_of(kept)
        .into_iter()
        .filter(|days| *days > 0)
        .map(|days| MissedPeriodView {
            href: format!("{PATH}?dias={days}"),
            text: t.get_numbers("missed-period-days", &[("days", u64::from(days))]),
            current: days == shown,
        })
        .collect()
}

/// For how long the counts are kept, and the choice for whoever may change it (item 21).
fn kept_text(state: &AppState, session: &ActiveSession, kept: KeptDays) -> MissedKeptView {
    let t = &state.inner.i18n;
    let key = if kept.get() == 0 {
        "missed-kept-nothing"
    } else {
        "missed-kept"
    };
    MissedKeptView {
        text: t.get_with(key, "value", &crate::missed_days::period_text(t, kept)),
        choice: (state.catalog_settings.is_some()
            && session.identity.can(Permission::CatalogPolicy))
        .then(|| format!("{}#buscas", crate::opac_rules::PAGE)),
    }
}

/// What the last action did, from the address it led to.
fn notice(t: &I18n, query: &ListQuery) -> Option<String> {
    [
        ("missed-noise-done", &query.ruido),
        ("missed-authority-done", &query.levado),
    ]
    .into_iter()
    .find_map(|(key, term)| Some(t.get_with(key, "term", term.as_deref()?)))
}

fn view(
    state: &AppState,
    session: &ActiveSession,
    row: MissedTerm,
    found: Option<usize>,
    focused: bool,
) -> MissedTermView {
    let t = &state.inner.i18n;
    let term = url_encode(&row.term);
    // Only an ISBN is kept with no letter in it (item 6).
    let field = if row.term.chars().any(char::is_alphabetic) {
        "titulo"
    } else {
        "isbn"
    };
    MissedTermView {
        searches: row.searches,
        days: row.days,
        last: shown(t, row.last),
        now: found.map_or_else(
            || t.get("missed-now-unknown"),
            |found| t.get_numbers("missed-now-count", &[("count", count(found))]),
        ),
        found: found
            .is_some_and(|found| found > 0)
            .then(|| format!("/search?q={term}")),
        suggest: works_suggestions(state, session)
            .then(|| format!("/equipe/aquisicao/sugestoes/nova?{field}={term}")),
        authority: names_missed(state, session).then(|| format!("{AUTHORITY}?termo={term}")),
        focused,
        term: row.term,
    }
}

/// `GET /equipe/portal/buscas-sem-resultado/ruido` (item 17).
async fn noise_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, book) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(refused) => return *refused,
    };
    let worker_state = state.clone();
    let read = move || Some((book.noise_terms().ok()?, kept_days(&worker_state)));
    let Ok(Some((terms, kept))) = tokio::task::spawn_blocking(read).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    render(&MissedNoisePage {
        t,
        csrf: &session.csrf,
        intro: t.get_with(
            "missed-noise-intro",
            "value",
            &crate::missed_days::period_text(t, kept),
        ),
        total: t.get_numbers("missed-noise-total", &[("count", count(terms.len()))]),
        rows: terms
            .into_iter()
            .map(|noise| NoiseTermView {
                term: noise.term,
                marked: shown(t, noise.marked),
            })
            .collect(),
        notice: query
            .contado
            .map(|term| t.get_with("missed-counted-again", "term", &term)),
    })
}

/// "Noise" beside a term, or "Count again" when `contar` comes.
#[derive(Debug, Deserialize)]
struct NoiseForm {
    csrf: String,
    termo: String,
    #[serde(default)]
    contar: Option<String>,
    #[serde(default)]
    dias: Option<u16>,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    linha: Option<usize>,
}

/// `POST /equipe/portal/buscas-sem-resultado/ruido` (item 17).
async fn set_noise(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NoiseForm>,
) -> Response {
    let (session, book) = match admitted(&state, &headers) {
        Ok(admitted) => admitted,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(term) = same_form(&form.termo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let on = form.contar.is_none().then(|| today(&state));
    let (actor, sent) = (session.identity.id, term.clone());
    let written = tokio::task::spawn_blocking(move || book.set_noise(actor, sent, on)).await;
    let term = url_encode(&term);
    match written {
        Ok(Ok(())) if on.is_none() => {
            Redirect::to(&format!("{NOISE}?contado={term}")).into_response()
        }
        Ok(Ok(())) => Redirect::to(&format!(
            "{PATH}?dias={}&pagina={}&linha={}&ruido={term}",
            form.dias.unwrap_or(PERIODS[1]),
            form.pagina.unwrap_or(1),
            form.linha.unwrap_or(0),
        ))
        .into_response(),
        Ok(Err(MissedSearchFailed::NotPermitted)) => {
            crate::refusal::lacks(&[Permission::NewsAndPages])
        }
        Ok(Err(MissedSearchFailed::Unavailable)) | Err(_) => unavailable(),
    }
}

/// `term` when it is written as the list keeps it: a form made by hand marks nothing else.
fn same_form(term: &str) -> Option<String> {
    kept_form(term).filter(|kept| kept == term)
}

/// The term and the start of the heading typed.
#[derive(Debug, Deserialize)]
struct AuthorityQuery {
    #[serde(default)]
    termo: String,
    #[serde(default)]
    q: String,
}

/// `GET /equipe/portal/buscas-sem-resultado/autoridade?termo=&q=` (item 16).
async fn find_authority(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AuthorityQuery>,
) -> Response {
    let session = match cataloguer(&state, &headers) {
        Ok((session, _)) => session,
        Err(refused) => return *refused,
    };
    let Some(term) = same_form(&query.termo) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    authority_page(&state, &session, term, &query.q, None).await
}

async fn authority_page(
    state: &AppState,
    session: &ActiveSession,
    term: String,
    query: &str,
    refused: Option<String>,
) -> Response {
    let t = &state.inner.i18n;
    let query: String = query.trim().chars().take(MAX_LOOKUP).collect();
    let mut groups = Vec::new();
    if let (Some(lookup), false) = (state.authority_lookup.clone(), query.is_empty()) {
        let asked = query.clone();
        let read = move || {
            [AuthorityClass::Subject, AuthorityClass::Agent]
                .map(|class| lookup.look_up(Some(class), &asked, NonZeroUsize::MIN))
        };
        let Ok(found) = tokio::task::spawn_blocking(read).await else {
            return unavailable();
        };
        for list in found {
            let Ok(list) = list else {
                return unavailable();
            };
            groups.push(group(t, &list));
        }
    }
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let page = render(&MissedAuthorityPage {
        t,
        csrf: &session.csrf,
        term,
        query,
        groups,
        refused,
    });
    (status, page).into_response()
}

fn group(t: &I18n, list: &AuthorityList) -> MissedAuthorityGroup {
    let (class, key) = match list.class {
        AuthorityClass::Agent => ("agente", "missed-authority-agents"),
        AuthorityClass::Subject => ("assunto", "missed-authority-subjects"),
    };
    MissedAuthorityGroup {
        class,
        heading: t.get_numbers(
            key,
            &[("total", list.total()), ("shown", count(list.rows.len()))],
        ),
        rows: list
            .rows
            .iter()
            .map(|row| MissedAuthorityView {
                id: match row.authority {
                    LinkedAuthority::Agent(id) => id.0,
                    LinkedAuthority::Subject(id) => id.0,
                },
                heading: row.heading.clone(),
                works: t.get_numbers("missed-authority-works-count", &[("count", row.works)]),
            })
            .collect(),
    }
}

/// The authority chosen.
#[derive(Debug, Deserialize)]
struct TermForm {
    csrf: String,
    termo: String,
    #[serde(default)]
    q: String,
    classe: String,
    autoridade: i64,
}

/// `POST /equipe/portal/buscas-sem-resultado/autoridade` (item 16).
async fn add_term(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<TermForm>,
) -> Response {
    let session = match cataloguer(&state, &headers) {
        Ok((session, _)) => session,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let authority = match form.classe.as_str() {
        "agente" => LinkedAuthority::Agent(AgentId(form.autoridade)),
        "assunto" => LinkedAuthority::Subject(SubjectId(form.autoridade)),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let Some(term) = same_form(&form.termo) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let refused = match added(&state, &session, authority, &term).await {
        Ok(()) => {
            return Redirect::to(&format!("{PATH}?levado={}", url_encode(&term))).into_response();
        }
        Err(Some(refused)) => state.inner.i18n.get(refused),
        Err(None) => return unavailable(),
    };
    authority_page(&state, &session, term, &form.q, Some(refused)).await
}

/// Adds `term` to the search terms of `authority`, at the version just read; the text that
/// says why not, or `None` when the catalog does not answer.
async fn added(
    state: &AppState,
    session: &ActiveSession,
    authority: LinkedAuthority,
    term: &str,
) -> Result<(), Option<&'static str>> {
    let authorities = Arc::clone(&state.inner.staff_ports.authorities);
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let (actor, term) = (session.identity.id, term.to_owned());
    let write = move || {
        let read = match authority {
            LinkedAuthority::Agent(id) => authorities
                .agent(id)
                .map(|agent| agent.map(|agent| (agent.search_terms, agent.version))),
            LinkedAuthority::Subject(id) => authorities
                .subject(id)
                .map(|subject| subject.map(|subject| (subject.search_terms, subject.version))),
        };
        let (mut terms, row_version) = read
            .map_err(|_| None)?
            .ok_or(Some("missed-authority-gone"))?;
        if terms.iter().any(|known| folded(known) == term) {
            return Err(Some("missed-authority-known"));
        }
        if terms.len() >= MAX_SEARCH_TERMS {
            return Err(Some("missed-authority-full"));
        }
        terms.push(term);
        let changes = vec![AgentChange::SearchTerms(terms)];
        let edit = match authority {
            LinkedAuthority::Agent(agent) => Edit::Agent(Box::new(AgentUpdate {
                agent,
                row_version,
                changes,
                works: None,
            })),
            LinkedAuthority::Subject(subject) => Edit::Subject(Box::new(SubjectUpdate {
                subject,
                row_version,
                changes,
                works: None,
            })),
        };
        match editor.apply(actor, edit) {
            Ok(_) => Ok(()),
            Err(EditFailed::Refused(CatalogRefusal::Stale { .. })) => {
                Err(Some("missed-authority-changed"))
            }
            Err(EditFailed::Refused(_)) => Err(Some("missed-authority-gone")),
            Err(EditFailed::Busy | EditFailed::Unavailable(_)) => Err(None),
        }
    };
    tokio::task::spawn_blocking(write)
        .await
        .unwrap_or(Err(None))
}
