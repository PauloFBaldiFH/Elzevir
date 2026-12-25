// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of servers: its two tabs, its filters and its rows
//! (docs/specs/catalog/copy-cataloging.md, items 6b to 6d).

use std::collections::{BTreeMap, BTreeSet};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_duplicates::folded;
use elzevir_app::server_discovery::{newcomers, starting_list};
use elzevir_app::source_search::NoAnswer;
use elzevir_app::source_servers::{
    MAX_ASKED, ServerAccess, ServerEntry, ServerId, ServerRecords, ServerState, SourceServer,
};
use elzevir_web_templates::{
    I18n, Notice, ServerAction, ServerChoice, ServerLink, ServerRow, ServerTab, SourceServersPage,
};
use serde::{Deserialize, Serialize};

use super::form::syntax_label;
use super::health::{Kept, note};
use super::{LIST, open, page_of, servers};
use crate::circulation::{ok, refused as refusing};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The filter that shows only the servers no search asks now (item 21a).
const ALONE: &str = "parados";

/// Servers a page of the list shows.
const PAGE_SIZE: usize = 50;

/// The query string of the list: its filters, its order, its page, and what the last
/// change did to which server.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ListParams {
    #[serde(skip_serializing_if = "String::is_empty")]
    tipo: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    situacao: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pais: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    nome: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    ordem: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pagina: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    feito: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    servidor: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    quantos: String,
}

impl ListParams {
    /// The list of a kind of records, without filters.
    pub(super) fn of(records: ServerRecords) -> Self {
        Self {
            tipo: records.as_str().to_owned(),
            ..Self::default()
        }
    }

    /// The kind of records shown.
    pub(super) fn records(&self) -> ServerRecords {
        ServerRecords::from_name(&self.tipo).unwrap_or(ServerRecords::Bibliographic)
    }

    fn state(&self) -> Option<ServerState> {
        ServerState::from_name(&self.situacao)
    }

    /// Whether only the servers left alone now are shown.
    fn only_alone(&self) -> bool {
        self.situacao == ALONE
    }

    fn by_name(&self) -> bool {
        self.ordem == "nome"
    }

    /// Whether the list is the whole order of the search, which moving a server changes.
    fn in_whole_order(&self) -> bool {
        self.state().is_none()
            && !self.only_alone()
            && self.pais.is_empty()
            && self.nome.trim().is_empty()
            && !self.by_name()
    }

    fn address(&self) -> String {
        format!("{LIST}?{}", self.query())
    }

    fn query(&self) -> String {
        serde_urlencoded::to_string(self).unwrap_or_default()
    }

    /// The filters alone, without what the last change did.
    fn filters(&self) -> Self {
        Self {
            feito: String::new(),
            servidor: String::new(),
            quantos: String::new(),
            ..self.clone()
        }
    }

    fn with(&self, change: impl FnOnce(&mut Self)) -> String {
        let mut other = Self {
            pagina: String::new(),
            ..self.filters()
        };
        change(&mut other);
        other.address()
    }

    /// Where a change leads: the list with the same filters, on the page that holds the
    /// server, saying what was `done`. A removed server is named, since it is gone.
    pub(super) fn after(
        &self,
        done: &str,
        id: Option<ServerId>,
        removed: Option<&SourceServer>,
    ) -> String {
        self.with(|to| {
            done.clone_into(&mut to.feito);
            to.servidor = match (id, removed) {
                (Some(id), _) => id.to_string(),
                (None, Some(server)) => server.entry.name.clone(),
                (None, None) => String::new(),
            };
        })
    }

    /// Where an import leads: the servers not in use, saying how many entered.
    pub(super) fn imported(&self, entered: usize) -> String {
        self.with(|to| {
            ServerState::Listed.as_str().clone_into(&mut to.situacao);
            "importado".clone_into(&mut to.feito);
            to.quantos = entered.to_string();
        })
    }

    fn takes(&self, server: &SourceServer, words: &str, alone: bool) -> bool {
        let entry = &server.entry;
        let state = match self.state() {
            Some(state) => entry.state == state,
            None => entry.state != ServerState::Hidden,
        };
        state
            && (alone || !self.only_alone())
            && (self.pais.is_empty() || entry.country.as_deref() == Some(self.pais.as_str()))
            && (words.is_empty()
                || folded(&entry.name).contains(words)
                || folded(&address(&entry.access)).contains(words))
    }
}

/// The address of the list of a kind of records.
pub(super) fn of_kind(records: ServerRecords) -> String {
    ListParams::of(records).address()
}

/// The address of a server as the list shows it: `z.example.org:210/books`.
pub(super) fn address(access: &ServerAccess) -> String {
    match access {
        ServerAccess::Sru(sru) => sru.url.clone(),
        ServerAccess::Z3950(z3950) => format!(
            "{}:{}/{}",
            z3950.host,
            z3950.port,
            z3950.databases.join(", ")
        ),
    }
}

/// The protocol and what is asked for: "Z39.50 · MARC 21".
pub(super) fn format_of(access: &ServerAccess) -> String {
    match access {
        ServerAccess::Sru(sru) => format!("SRU {} · {}", sru.version.as_str(), sru.record_schema),
        ServerAccess::Z3950(z3950) => format!("Z39.50 · {}", syntax_label(z3950.syntax.as_str())),
    }
}

/// The state in one or two words.
const fn state_key(state: ServerState) -> &'static str {
    match state {
        ServerState::InUse => "sources-state-in-use",
        ServerState::Listed => "sources-state-listed",
        ServerState::Hidden => "sources-state-hidden",
    }
}

/// The state in a sentence, on the server's page.
pub(super) const fn state_about(state: ServerState) -> &'static str {
    match state {
        ServerState::InUse => "sources-about-in-use",
        ServerState::Listed => "sources-about-listed",
        ServerState::Hidden => "sources-about-hidden",
    }
}

/// `GET /equipe/admin/servidores` (item 6b).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match servers(&port).await {
        Ok(servers) => {
            let notice = done(&state.inner.i18n, &params, &servers);
            page(&state, &session, &servers, &params, notice)
        }
        Err(response) => *response,
    }
}

/// The list after a change of a row was refused.
pub(super) fn refused(
    state: &AppState,
    session: &ActiveSession,
    servers: &Kept,
    params: &ListParams,
    text: String,
) -> Response {
    let list = page(
        state,
        session,
        servers,
        &params.filters(),
        Some(refusing(text)),
    );
    (StatusCode::UNPROCESSABLE_ENTITY, list).into_response()
}

/// The list, for a server that is no longer in it.
pub(super) fn gone(state: &AppState, session: &ActiveSession, servers: &Kept) -> Response {
    let notice = refusing(state.inner.i18n.get("sources-gone"));
    let list = page(
        state,
        session,
        servers,
        &ListParams::default(),
        Some(notice),
    );
    (StatusCode::NOT_FOUND, list).into_response()
}

/// What the last change did, in words.
fn done(t: &I18n, params: &ListParams, servers: &[SourceServer]) -> Option<Notice> {
    let key = match params.feito.as_str() {
        "adicionado" => "sources-done-added",
        "salvo" => "sources-done-saved",
        "in_use" => "sources-done-in-use",
        "listed" => "sources-done-listed",
        "hidden" => "sources-done-hidden",
        "sobe" | "desce" => "sources-done-moved",
        "importado" => {
            let count = params.quantos.parse().ok()?;
            return Some(ok(t.get_numbers("sources-import-done", &[("count", count)])));
        }
        "removido" => {
            return Some(ok(t.get_with(
                "sources-done-removed",
                "name",
                &params.servidor,
            )));
        }
        _ => return None,
    };
    let server = servers
        .iter()
        .find(|server| server.id.to_string() == params.servidor)?;
    Some(ok(t.get_with(key, "name", &server.entry.name)))
}

/// What the rows are drawn from.
struct Shown<'a> {
    t: &'a I18n,
    params: &'a ListParams,
    /// The servers in use, in the order they are asked.
    asked: Vec<ServerId>,
    /// The servers shown without filters, in the order they move in.
    order: Vec<ServerId>,
    /// Whether a server can be tested.
    can_test: bool,
    /// Why no search asks some of them now.
    alone: &'a BTreeMap<ServerId, NoAnswer>,
    /// The new addresses some of them said.
    moved: &'a BTreeMap<ServerId, String>,
}

impl Shown<'_> {
    /// The changes of state of a row. After one, the focus stays on the row.
    fn actions(&self, server: &SourceServer, focus: bool) -> Vec<ServerAction> {
        let actions: &[(&str, &str)] = match server.entry.state {
            ServerState::InUse => &[("listed", "stop"), ("hidden", "hide")],
            ServerState::Listed => &[("in_use", "ask"), ("hidden", "hide")],
            ServerState::Hidden => &[("listed", "show")],
        };
        actions
            .iter()
            .enumerate()
            .map(|(at, (value, key))| self.button(server, value, key, focus && at == 0))
            .collect()
    }

    /// The moves of a row: none at the end it cannot leave, nor out of the whole order.
    /// After a move the focus stays on the same direction, or on the other at the end.
    fn moves(&self, server: &SourceServer) -> Vec<ServerAction> {
        if !self.params.in_whole_order() {
            return Vec::new();
        }
        let first = self.order.first() == Some(&server.id);
        let last = self.order.last() == Some(&server.id);
        let here = self.moved(server);
        let mut moves = Vec::new();
        if !first {
            let focus = here && (self.params.feito == "sobe" || last);
            moves.push(self.button(server, "sobe", "up", focus));
        }
        if !last {
            let focus = here && (self.params.feito == "desce" || first);
            moves.push(self.button(server, "desce", "down", focus));
        }
        moves
    }

    /// Whether the last change moved this server.
    fn moved(&self, server: &SourceServer) -> bool {
        matches!(self.params.feito.as_str(), "sobe" | "desce")
            && server.id.to_string() == self.params.servidor
    }

    fn button(
        &self,
        server: &SourceServer,
        value: &'static str,
        key: &str,
        focus: bool,
    ) -> ServerAction {
        let text = self.t.get(&format!("sources-do-{key}"));
        ServerAction {
            value,
            label: format!("{text}: {}", server.entry.name),
            text,
            focus,
        }
    }

    fn row(&self, server: &SourceServer) -> ServerRow {
        let entry = &server.entry;
        let alone = self.alone.get(&server.id);
        let place = self.asked.iter().position(|id| *id == server.id);
        let changed = server.id.to_string() == self.params.servidor && !self.moved(server);
        ServerRow {
            url: page_of(server.id),
            name: entry.name.clone(),
            order: place.map(|place| place + 1),
            left_out: place.is_some_and(|place| place >= MAX_ASKED),
            state: (entry.state.as_str(), self.t.get(state_key(entry.state))),
            needs_password: entry.needs_password(),
            alone: alone.and_then(|why| note(self.t, *why)),
            moved: self.moved.contains_key(&server.id),
            address: address(&entry.access),
            format: format_of(&entry.access),
            country: entry.country.clone().unwrap_or_default(),
            timeout: self.t.get_numbers(
                "sources-seconds",
                &[("count", u64::from(entry.timeout_seconds))],
            ),
            test: self.can_test.then(|| {
                let (text, named) = if alone.is_some() {
                    ("sources-try", "sources-try-named")
                } else {
                    ("sources-test-do", "sources-test-do-named")
                };
                (
                    self.t.get(text),
                    self.t.get_with(named, "name", &entry.name),
                )
            }),
            row_version: server.row_version,
            actions: self.actions(server, changed),
            moves: self.moves(server),
        }
    }
}

/// How many public servers entered the starting list lately and are not here, when any is
/// (item 40e).
fn newcomers_text(state: &AppState, servers: &[SourceServer]) -> Option<String> {
    let list = starting_list().ok()?;
    let here = servers.iter().map(|server| &server.entry);
    let count = newcomers(&list, here, crate::patrons::today(state));
    let numbers = [("count", number(count))];
    (count > 0).then(|| state.inner.i18n.get_numbers("sources-newcomers", &numbers))
}

pub(super) fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn tabs(t: &I18n, servers: &[SourceServer], shown: ServerRecords) -> Vec<ServerTab> {
    [ServerRecords::Bibliographic, ServerRecords::Authority]
        .into_iter()
        .map(|records| {
            let count = servers
                .iter()
                .filter(|server| server.entry.records == records)
                .count();
            let name = t.get(&format!("sources-records-{}", records.as_str()));
            ServerTab {
                url: of_kind(records),
                label: format!("{name} ({count})"),
                current: records == shown,
            }
        })
        .collect()
}

/// The filters in force, each with the list without it.
fn filters(t: &I18n, params: &ListParams) -> Vec<ServerLink> {
    let mut links = Vec::new();
    let mut link = |key: &str, value: &str, url| {
        links.push(ServerLink {
            url,
            label: format!("{}: {value}", t.get(key)),
        });
    };
    if let Some(state) = params.state() {
        let url = params.with(|to| to.situacao.clear());
        link("sources-state", &t.get(state_key(state)), url);
    }
    if params.only_alone() {
        let url = params.with(|to| to.situacao.clear());
        link("sources-state", &t.get("sources-state-alone"), url);
    }
    if !params.pais.is_empty() {
        let url = params.with(|to| to.pais.clear());
        link("sources-country", &params.pais, url);
    }
    if !params.nome.trim().is_empty() {
        let url = params.with(|to| to.nome.clear());
        link("sources-filter-words", params.nome.trim(), url);
    }
    links
}

fn state_choices(t: &I18n, params: &ListParams) -> Vec<ServerChoice> {
    let any = ServerChoice {
        value: String::new(),
        label: t.get("sources-state-any"),
        chosen: params.state().is_none() && !params.only_alone(),
    };
    let alone = ServerChoice {
        value: ALONE.to_owned(),
        label: t.get("sources-state-alone"),
        chosen: params.only_alone(),
    };
    let states = [ServerState::InUse, ServerState::Listed, ServerState::Hidden];
    std::iter::once(any)
        .chain(states.into_iter().map(|state| ServerChoice {
            value: state.as_str().to_owned(),
            label: t.get(state_key(state)),
            chosen: params.state() == Some(state),
        }))
        .chain([alone])
        .collect()
}

/// The countries of the servers of the tab, and the one asked for even when it has none.
fn country_choices(t: &I18n, params: &ListParams, of_kind: &[&SourceServer]) -> Vec<ServerChoice> {
    let countries: BTreeSet<&str> = of_kind
        .iter()
        .filter_map(|server| server.entry.country.as_deref())
        .chain((!params.pais.is_empty()).then_some(params.pais.as_str()))
        .collect();
    if countries.is_empty() {
        return Vec::new();
    }
    let choice = |value: &str, label| ServerChoice {
        value: value.to_owned(),
        label,
        chosen: value == params.pais,
    };
    std::iter::once(choice("", t.get("sources-country-any")))
        .chain(
            countries
                .into_iter()
                .map(|code| choice(code, code.to_owned())),
        )
        .collect()
}

fn order_choices(t: &I18n, params: &ListParams) -> Vec<ServerChoice> {
    [
        ("", "sources-order-search", !params.by_name()),
        ("nome", "sources-order-name", params.by_name()),
    ]
    .into_iter()
    .map(|(value, key, chosen)| ServerChoice {
        value: value.to_owned(),
        label: t.get(key),
        chosen,
    })
    .collect()
}

/// The warning of more servers in use than a search asks (item 6).
fn too_many(t: &I18n, in_use: usize) -> Option<String> {
    (in_use > MAX_ASKED).then(|| {
        t.get_numbers(
            "sources-too-many",
            &[
                ("count", number(in_use)),
                ("limit", number(MAX_ASKED)),
                ("next", number(MAX_ASKED + 1)),
            ],
        )
    })
}

/// How many servers no search asks now, with the list of only them.
fn alone_link(t: &I18n, params: &ListParams, shown: &Shown<'_>) -> Option<ServerLink> {
    let count = shown
        .order
        .iter()
        .filter(|id| shown.alone.contains_key(id))
        .count();
    (count > 0 && !params.only_alone()).then(|| ServerLink {
        url: params.with(|to| ALONE.clone_into(&mut to.situacao)),
        label: t.get_numbers("sources-alone-count", &[("count", number(count))]),
    })
}

/// The page asked for, or, after a change, the one that holds the server.
fn page_number(params: &ListParams, listed: &[&SourceServer]) -> usize {
    let last = listed.len().div_ceil(PAGE_SIZE).max(1);
    let holding = listed
        .iter()
        .position(|server| server.id.to_string() == params.servidor)
        .map(|at| at / PAGE_SIZE + 1);
    params
        .pagina
        .parse()
        .ok()
        .or(holding)
        .unwrap_or(1)
        .clamp(1, last)
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    servers: &Kept,
    params: &ListParams,
    notice: Option<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let records = params.records();
    let of_kind: Vec<&SourceServer> = servers
        .iter()
        .filter(|server| server.entry.records == records)
        .collect();
    let within = |takes: fn(&ServerEntry) -> bool| -> Vec<ServerId> {
        of_kind
            .iter()
            .filter(|server| takes(&server.entry))
            .map(|server| server.id)
            .collect()
    };
    let shown = Shown {
        t,
        params,
        can_test: state.copying.tester.is_some(),
        asked: within(|entry| entry.state == ServerState::InUse && entry.can_be_asked()),
        order: within(|entry| entry.state != ServerState::Hidden),
        alone: &servers.alone,
        moved: &servers.moved,
    };
    let words = folded(params.nome.trim());
    let mut listed: Vec<&SourceServer> = of_kind
        .iter()
        .copied()
        .filter(|server| params.takes(server, &words, servers.alone.contains_key(&server.id)))
        .collect();
    if params.by_name() {
        listed.sort_by_cached_key(|server| folded(&server.entry.name));
    }
    let number_of_page = page_number(params, &listed);
    let pages = listed.len().div_ceil(PAGE_SIZE).max(1);
    let rows: Vec<ServerRow> = listed
        .iter()
        .skip((number_of_page - 1) * PAGE_SIZE)
        .take(PAGE_SIZE)
        .map(|server| shown.row(server))
        .collect();
    let to_page = |page: usize| params.with(|to| to.pagina = page.to_string());
    let hidden = of_kind.len() - shown.order.len();
    let focused = rows.iter().any(|row| {
        row.actions
            .iter()
            .chain(&row.moves)
            .any(|action| action.focus)
    });
    render(&SourceServersPage {
        discovery: super::discover::offered(state),
        newcomers: newcomers_text(state, servers),
        t,
        csrf: &session.csrf,
        focus_notice: notice.is_some() && !focused,
        notice,
        tabs: tabs(t, servers, records),
        kind: records.as_str(),
        states: state_choices(t, params),
        countries: country_choices(t, params, &of_kind),
        words: params.nome.clone(),
        filters: filters(t, params),
        orders: order_choices(t, params),
        count: t.get_numbers(
            "sources-count",
            &[
                ("shown", number(listed.len())),
                ("total", number(of_kind.len())),
                ("asked", number(shown.asked.len())),
            ],
        ),
        hidden: (hidden > 0 && params.state().is_none() && !params.only_alone()).then(|| {
            ServerLink {
                url: params.with(|to| ServerState::Hidden.as_str().clone_into(&mut to.situacao)),
                label: t.get_numbers("sources-hidden", &[("count", number(hidden))]),
            }
        }),
        alone: alone_link(t, params, &shown),
        warning: too_many(t, shown.asked.len()),
        empty: rows.is_empty().then(|| {
            t.get(if of_kind.is_empty() {
                "sources-empty"
            } else {
                "sources-empty-filtered"
            })
        }),
        rows,
        query: params.filters().query(),
        previous: (number_of_page > 1).then(|| to_page(number_of_page - 1)),
        next: (number_of_page < pages).then(|| to_page(number_of_page + 1)),
        page: (pages > 1).then(|| {
            t.get_numbers(
                "sources-page",
                &[("page", number(number_of_page)), ("pages", number(pages))],
            )
        }),
    })
}
