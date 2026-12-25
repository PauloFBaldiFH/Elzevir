// SPDX-License-Identifier: GPL-3.0-or-later
//! The sets offered for harvest, under Administration (docs/specs/opac/oai-pmh.md,
//! item 11i).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::oai::{
    MAX_SET_DESCRIPTION, MAX_SET_NAME, MAX_SETS, MAX_SPEC, OaiSet, OaiSetCommand, OaiSetEditor,
    OaiSetError, OaiSetFields, OaiSetId, OaiSetRefusal,
};
use elzevir_app::search::{Facet, SearchQuery, SearchScope};
use elzevir_app::staff::Permission;
use elzevir_app::trail::SetDone;
use elzevir_web_templates::{
    HarvestItemsView, HarvestSetField, HarvestSetPage, HarvestSetRow, HarvestSetsPage,
    HarvestSource, HarvestSources, I18n,
};
use serde::Deserialize;

use crate::content_showcase::collection_address;
use crate::opac::SearchParams;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, facets, render};

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/coleta";

/// The addresses of this module; the History is with the others.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/coleta", get(list))
        .route("/equipe/admin/coleta/novo", get(new).post(add))
        .route("/equipe/admin/coleta/exemplares", post(choose_items))
        .route("/equipe/admin/coleta/{id}", get(show).post(change))
}

/// Whether the operator keeps the sets.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.protocols.sets.is_some() && session.identity.can(Permission::CatalogPolicy)
}

type Port = Arc<dyn OaiSetEditor>;

/// The signed-in operator and the sets, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.protocols.sets.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogPolicy) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, port))
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
        .into_response()
}

/// Something that could not be read; the page then answers 503.
struct Unread;

/// The search a person typed or pasted, as a set keeps it: an address of the portal
/// without its page and order, or words, which are searched as the search box does.
fn search_of(typed: &str) -> String {
    let typed = typed.trim();
    let address = typed.split_once('?').map_or(typed, |(_, rest)| rest);
    let address = address.split_once('#').map_or(address, |(kept, _)| kept);
    let pairs: Vec<(String, String)> = if address.contains('=') {
        serde_urlencoded::from_str(address).unwrap_or_default()
    } else {
        vec![("q".to_owned(), typed.to_owned())]
    };
    let kept: Vec<_> = pairs
        .into_iter()
        .filter(|(name, value)| {
            !["page", "advanced", facets::SORT_PARAM].contains(&name.as_str())
                && !value.trim().is_empty()
        })
        .collect();
    // Text always encodes; an empty search is refused with its reason.
    serde_urlencoded::to_string(kept).unwrap_or_default()
}

/// The search as a person reads it.
fn read_back(search: &str) -> String {
    let pairs: Vec<(String, String)> = serde_urlencoded::from_str(search).unwrap_or_default();
    let said: Vec<_> = pairs
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    said.join(" & ")
}

/// Where the portal shows what is in a set.
fn found_at(search: &str) -> String {
    format!("{}?{search}", facets::OPAC_SEARCH)
}

/// How many records the public finds with `search` now; `None` when the portal does not
/// read all of it, and the set follows the catalog no more.
fn count(state: &AppState, search: &str) -> Result<Option<u64>, Unread> {
    let Some(params) = SearchParams::of_set(search, state.modules.repository().is_some()) else {
        return Ok(None);
    };
    let found = state
        .inner
        .opac
        .index
        .search(&params.set_query(), SearchScope::Public, 0, 0)
        .map_err(|_| Unread)?;
    Ok(Some(u64::try_from(found.total).unwrap_or(u64::MAX)))
}

/// What a set may be made of: the digital collections, the branches, their collections,
/// the types of content the public finds, and the saved searches the portal reads whole.
fn sources(state: &AppState) -> Result<Vec<HarvestSources>, Unread> {
    let t = &state.inner.i18n;
    let codes = state.inner.opac.catalog.codes().map_err(|_| Unread)?;
    let of = |search: &str, label: String| HarvestSource {
        value: search_of(search),
        label,
        chosen: false,
    };
    let digital = match state.modules.repository() {
        Some(access) => access.port.collections().map_err(|_| Unread)?,
        None => Vec::new(),
    };
    let contents = state
        .inner
        .opac
        .index
        .facets(&SearchQuery::words(""), SearchScope::Public)
        .map_err(|_| Unread)?
        .facets
        .into_iter()
        .find(|(facet, _)| *facet == Facet::Content)
        .map(|(_, values)| values)
        .unwrap_or_default();
    let saved = state
        .inner
        .staff_ports
        .work_lists
        .saved_searches()
        .map_err(|_| Unread)?;
    let groups = [
        (
            "facet-digital-collection",
            digital
                .into_iter()
                .map(|(id, name)| of(&collection_address(id), name))
                .collect::<Vec<_>>(),
        ),
        (
            "facet-branch",
            codes
                .branches
                .iter()
                .map(|branch| of(&format!("f=branch:{}", branch.id.0), branch.name.clone()))
                .collect(),
        ),
        (
            "facet-collection",
            codes
                .collections
                .iter()
                .map(|place| {
                    let name = format!("{} / {}", codes.branch(place.branch), place.name);
                    of(&format!("f=collection:{}", place.id.0), name)
                })
                .collect(),
        ),
        (
            "facet-content",
            contents
                .iter()
                .map(|found| {
                    let name = facets::label(Facet::Content, &found.value, t, &codes);
                    of(&format!("f=content:{}", found.value), name)
                })
                .collect(),
        ),
        (
            "harvest-sets-source-saved",
            saved
                .into_iter()
                .filter(|saved| {
                    SearchParams::of_set(&saved.address, state.modules.repository().is_some())
                        .is_some()
                })
                .map(|saved| of(&saved.address, saved.name))
                .collect(),
        ),
    ];
    Ok(groups
        .into_iter()
        .filter(|(_, options)| !options.is_empty())
        .map(|(key, options)| HarvestSources {
            name: t.get(key),
            options,
        })
        .collect())
}

/// "Branch: Central", or the search itself when it is none of the sources.
fn said_source(sources: &[HarvestSources], search: &str) -> String {
    let search = search_of(search);
    sources
        .iter()
        .find_map(|group| {
            let source = group.options.iter().find(|one| one.value == search)?;
            Some(format!("{}: {}", group.name, source.label))
        })
        .unwrap_or_else(|| read_back(&search))
}

fn counted(t: &I18n, key: &str, count: u64) -> String {
    t.get_numbers(key, &[("count", count)])
}

/// Query string of the list: what the last command did.
#[derive(Default, Deserialize)]
struct ListQuery {
    #[serde(default)]
    feito: Option<String>,
}

/// The form of the choice of sending the Items (item 15a); `None` without the settings.
fn items_choice(state: &AppState, port: &Port) -> Result<Option<HarvestItemsView>, Unread> {
    let Some(store) = &state.catalog_settings else {
        return Ok(None);
    };
    let settings = store.catalog_settings().map_err(|_| Unread)?;
    let changes = store.choice_changes().map_err(|_| Unread)?;
    let records = port.records_with_items().map_err(|_| Unread)?;
    let t = &state.inner.i18n;
    Ok(Some(HarvestItemsView {
        row_version: settings.row_version,
        on: settings.harvest_items,
        records: counted(t, "harvest-items-records", records),
        last: last_choice(&changes, CatalogChoiceKey::HarvestItems)
            .map(|last| crate::bin_period::last_text(t, &last)),
    }))
}

/// The fields of the choice of sending the Items.
#[derive(Deserialize)]
struct ItemsPosted {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// `sim` or `nao`.
    #[serde(default)]
    exemplares: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/coleta/exemplares`: saves the choice, or undoes its last change.
async fn choose_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<ItemsPosted>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(store) = state.catalog_settings.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match (posted.acao.as_str(), posted.exemplares.as_str()) {
            ("salvar", "sim") => CatalogChoice::HarvestItems(true),
            ("salvar", "nao") => CatalogChoice::HarvestItems(false),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::HarvestItems) {
                    Some(last) => last.before,
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version: posted.row_version,
        };
        store.change(actor, command).map(|()| true)
    })
    .await;
    match saved {
        Ok(Ok(true)) => Redirect::to(&format!("{LIST}?feito=exemplares")).into_response(),
        Ok(Ok(false)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let text = state.inner.i18n.get("harvest-items-error-stale");
            let page = listed(&state, &headers, Some((text, true))).await;
            (StatusCode::UNPROCESSABLE_ENTITY, page).into_response()
        }
        _ => unavailable(),
    }
}

/// `GET /equipe/admin/coleta`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let t = &state.inner.i18n;
    let notice = match query.feito.as_deref() {
        Some("salvo") => Some((t.get("harvest-sets-saved"), false)),
        Some("apagado") => Some((t.get("harvest-sets-deleted"), false)),
        Some("sumiu") => Some((t.get("harvest-sets-error-gone"), true)),
        Some("exemplares") => Some((t.get("harvest-items-saved"), false)),
        _ => None,
    };
    listed(&state, &headers, notice).await
}

/// The list, saying `notice` above it.
async fn listed(state: &AppState, headers: &HeaderMap, notice: Option<(String, bool)>) -> Response {
    let (session, port) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let worker = state.clone();
    let read = move || -> Result<(Vec<HarvestSetRow>, Option<HarvestItemsView>), Unread> {
        let t = &worker.inner.i18n;
        let sets = port.sets().map_err(|_| Unread)?;
        let sources = sources(&worker)?;
        let rows: Result<Vec<_>, Unread> = sets
            .into_iter()
            .map(|OaiSet { id, fields, .. }| {
                let now = count(&worker, &fields.search)?;
                Ok(HarvestSetRow {
                    url: page_of(id),
                    source: said_source(&sources, &fields.search),
                    found: found_at(&fields.search),
                    count: now.map(|now| counted(t, "harvest-sets-count", now)),
                    stopped: now.is_none(),
                    name: fields.name,
                    spec: fields.spec,
                })
            })
            .collect();
        Ok((rows?, items_choice(&worker, &port)?))
    };
    let Ok(Ok((rows, items))) = tokio::task::spawn_blocking(read).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    render(&HarvestSetsPage {
        t,
        csrf: &session.csrf,
        items,
        address: state
            .protocols
            .oai
            .as_ref()
            .map(|oai| oai.settings.base_url.as_str()),
        total: counted(
            t,
            "harvest-sets-total",
            u64::try_from(rows.len()).unwrap_or(u64::MAX),
        ),
        rows,
        notice,
    })
    .into_response()
}

/// The page of a set.
fn page_of(id: OaiSetId) -> String {
    format!("{LIST}/{}", id.0)
}

/// What the page says above the form.
#[derive(Default)]
struct Said {
    preview: Option<u64>,
    refused: Option<(String, Option<HarvestSetField>)>,
    conflict: bool,
}

/// The form over `kept`, holding `typed` when the person changed it.
async fn form(
    state: &AppState,
    session: &ActiveSession,
    kept: Option<OaiSet>,
    typed: Option<OaiSetFields>,
    said: Said,
) -> Response {
    let worker = state.clone();
    let read = tokio::task::spawn_blocking(move || sources(&worker)).await;
    let Ok(Ok(mut sources)) = read else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let unsaved = typed
        .as_ref()
        .is_some_and(|typed| kept.as_ref().is_none_or(|kept| kept.fields != *typed));
    let fields = typed
        .or_else(|| kept.as_ref().map(|kept| kept.fields.clone()))
        .unwrap_or_else(|| OaiSetFields {
            spec: String::new(),
            name: String::new(),
            description: String::new(),
            search: String::new(),
        });
    let search = search_of(&fields.search);
    // Two saved searches may be alike: only the first is marked.
    let chosen = sources
        .iter_mut()
        .flat_map(|group| &mut group.options)
        .find(|source| !search.is_empty() && source.value == search)
        .map(|source| source.chosen = true);
    let status = if said.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&HarvestSetPage {
        t,
        csrf: &session.csrf,
        heading: match &kept {
            Some(kept) => t.get_with("harvest-sets-one", "name", &kept.fields.name),
            None => t.get("harvest-sets-new"),
        },
        action: kept
            .as_ref()
            .map_or_else(|| format!("{LIST}/novo"), |kept| page_of(kept.id)),
        row_version: kept.map(|kept| kept.row_version),
        name: fields.name,
        spec: fields.spec,
        description: fields.description,
        sources,
        other: if chosen.is_some() {
            String::new()
        } else {
            search.clone()
        },
        unsaved,
        preview: said
            .preview
            .map(|now| (counted(t, "harvest-sets-previewed", now), found_at(&search))),
        refused: said.refused,
        conflict: said.conflict,
    });
    (status, body).into_response()
}

/// `GET /equipe/admin/coleta/novo`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => form(&state, &session, None, None, Said::default()).await,
        Err(response) => *response,
    }
}

/// The set of that number; `None` when there is none.
async fn kept(port: &Port, id: i64) -> Result<Option<OaiSet>, Box<Response>> {
    let port = Arc::clone(port);
    match tokio::task::spawn_blocking(move || port.sets()).await {
        Ok(Ok(sets)) => Ok(sets.into_iter().find(|set| set.id.0 == id)),
        _ => Err(Box::new(unavailable())),
    }
}

/// `GET /equipe/admin/coleta/{id}`.
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match kept(&port, id).await {
        Ok(Some(set)) => form(&state, &session, Some(set), None, Said::default()).await,
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => *response,
    }
}

/// What the buttons of the form ask.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Asked {
    Previa,
    Salvar,
    Apagar,
}

/// The posted form. "Delete" posts no field but the version.
#[derive(Deserialize)]
struct Posted {
    csrf: String,
    acao: Asked,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    codigo: String,
    #[serde(default)]
    descricao: String,
    #[serde(default)]
    origem: String,
    #[serde(default)]
    busca: String,
}

impl Posted {
    /// The fields; a chosen source wins over what is typed below it.
    fn fields(&self) -> OaiSetFields {
        let search = if self.origem.is_empty() {
            &self.busca
        } else {
            &self.origem
        };
        OaiSetFields {
            spec: self.codigo.trim().to_owned(),
            name: self.nome.trim().to_owned(),
            description: self.descricao.replace("\r\n", "\n").trim().to_owned(),
            search: search_of(search),
        }
    }
}

/// `POST /equipe/admin/coleta/novo`.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    write(&state, &session, port, None, &posted).await
}

/// `POST /equipe/admin/coleta/{id}`: previews, saves or deletes.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match kept(&port, id).await {
        Ok(Some(set)) => write(&state, &session, port, Some(set), &posted).await,
        Ok(None) => gone(),
        Err(response) => *response,
    }
}

/// The answer to a change of a set somebody deleted.
fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

async fn write(
    state: &AppState,
    session: &ActiveSession,
    port: Port,
    kept: Option<OaiSet>,
    posted: &Posted,
) -> Response {
    let t = &state.inner.i18n;
    let fields = posted.fields();
    if posted.acao != Asked::Apagar {
        let worker = state.clone();
        let search = fields.search.clone();
        let Ok(Ok(found)) = tokio::task::spawn_blocking(move || count(&worker, &search)).await
        else {
            return unavailable();
        };
        let said = match found {
            None => Some(Said {
                refused: Some(if fields.search.is_empty() {
                    (
                        t.get("harvest-sets-error-empty"),
                        Some(HarvestSetField::Search),
                    )
                } else {
                    refused_text(t, &OaiSetRefusal::BadSearch)
                }),
                ..Said::default()
            }),
            Some(_) if posted.acao == Asked::Previa => Some(Said {
                preview: found,
                ..Said::default()
            }),
            Some(_) => None,
        };
        if let Some(said) = said {
            return form(state, session, kept, Some(fields), said).await;
        }
    }
    let command = match &kept {
        None if posted.acao == Asked::Apagar => return StatusCode::BAD_REQUEST.into_response(),
        None => OaiSetCommand::Add(fields.clone()),
        Some(kept) if posted.acao == Asked::Apagar => OaiSetCommand::Delete {
            set: kept.id,
            row_version: posted.row_version,
            name: kept.fields.name.clone(),
        },
        Some(kept) => OaiSetCommand::Change {
            set: kept.id,
            row_version: posted.row_version,
            fields: fields.clone(),
        },
    };
    let actor = session.identity.id;
    let changed = tokio::task::spawn_blocking(move || port.change_oai_sets(actor, command)).await;
    match changed {
        Ok(Ok(_)) if posted.acao == Asked::Apagar => {
            Redirect::to(&format!("{LIST}?feito=apagado")).into_response()
        }
        Ok(Ok(_)) => Redirect::to(&format!("{LIST}?feito=salvo")).into_response(),
        Ok(Err(OaiSetError::Refused(OaiSetRefusal::Unknown))) => gone(),
        Ok(Err(OaiSetError::Refused(refusal))) => {
            // What was typed stays, over the version kept now: saving again is a decision.
            let said = Said {
                refused: Some(refused_text(t, &refusal)),
                conflict: refusal == OaiSetRefusal::Stale,
                ..Said::default()
            };
            let typed = (posted.acao != Asked::Apagar).then_some(fields);
            form(state, session, kept, typed, said).await
        }
        Ok(Err(OaiSetError::Denied)) => crate::refusal::lacks(&[Permission::CatalogPolicy]),
        _ => unavailable(),
    }
}

/// Why a change was refused, and the field to correct (item 11h).
fn refused_text(t: &I18n, refusal: &OaiSetRefusal) -> (String, Option<HarvestSetField>) {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let limited = |key: &str, limit: usize| t.get_numbers(key, &[("limit", number(limit))]);
    match refusal {
        OaiSetRefusal::BadSpec(_) => (
            limited("harvest-sets-error-spec", MAX_SPEC),
            Some(HarvestSetField::Spec),
        ),
        OaiSetRefusal::SpecTaken(spec) => (
            t.get_with("harvest-sets-error-taken", "spec", spec),
            Some(HarvestSetField::Spec),
        ),
        OaiSetRefusal::BadName => (
            limited("harvest-sets-error-name", MAX_SET_NAME),
            Some(HarvestSetField::Name),
        ),
        OaiSetRefusal::LongDescription { given } => (
            t.get_numbers(
                "harvest-sets-error-description",
                &[
                    ("given", number(*given)),
                    ("limit", number(MAX_SET_DESCRIPTION)),
                ],
            ),
            Some(HarvestSetField::Description),
        ),
        OaiSetRefusal::BadSearch => (
            t.get("harvest-sets-error-search"),
            Some(HarvestSetField::Search),
        ),
        OaiSetRefusal::TooMany => (limited("harvest-sets-error-many", MAX_SETS), None),
        OaiSetRefusal::Unknown => (t.get("harvest-sets-error-gone"), None),
        OaiSetRefusal::Stale => (t.get("harvest-sets-error-stale"), None),
    }
}

/// A change, as a line of the History.
pub(crate) fn said(t: &I18n, done: SetDone, name: &str, left: Option<&(String, String)>) -> String {
    let key = match done {
        SetDone::Added => "trail-harvest-sets-added",
        SetDone::Changed => "trail-harvest-sets-changed",
        SetDone::Deleted => return t.get_with("trail-harvest-sets-deleted", "name", name),
    };
    let (spec, search) = left.map_or(("", String::new()), |(spec, search)| {
        (spec.as_str(), read_back(search))
    });
    t.get_texts(key, &[("name", name), ("spec", spec), ("search", &search)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_or_words_become_the_search_a_set_keeps() {
        for (typed, kept) in [
            ("história do brasil", "q=hist%C3%B3ria+do+brasil"),
            (
                "https://biblioteca.example/search?q=mar&page=3&sort=newest&f=branch%3A1#topo",
                "q=mar&f=branch%3A1",
            ),
            ("/search?q=&f=content:text", "f=content%3Atext"),
            ("onde fica o mar?", "q=onde+fica+o+mar%3F"),
            ("  ", ""),
        ] {
            assert_eq!(search_of(typed), kept, "{typed}");
            assert_eq!(search_of(kept), kept, "{typed}");
        }
        assert_eq!(read_back("q=a+mar&f=branch%3A1"), "q=a mar & f=branch:1");
    }
}
