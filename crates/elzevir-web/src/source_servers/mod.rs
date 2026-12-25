// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers records are copied from, under Administration
//! (docs/specs/catalog/copy-cataloging.md, section 1, items 6b to 6h): the page of each
//! server and every change; the list is in [`list`], the fields are in [`form`] and the
//! list as a file is in [`transfer`].

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::server_test::ServerTester;
use elzevir_app::source_servers::{
    ServerCommand, ServerEntry, ServerError, ServerId, ServerOutput, ServerPassword, ServerRefusal,
    ServerState, SourceServer, SourceServers, Step,
};
use elzevir_app::staff::Permission;
use elzevir_app::trail::server_changes;
use elzevir_web_templates::{
    I18n, ServerConflict, ServerHealth, ServerTestResult, SourceServerPage,
};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod choice;
mod discover;
mod form;
mod health;
mod list;
mod testing;
mod transfer;

pub(crate) use choice::station_sources;
use form::Typed;
use health::Kept;
use list::ListParams;
use list::list;

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/servidores";

/// The screen's addresses.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/servidores", get(list))
        .route("/equipe/admin/servidores/novo", get(new).post(add))
        .route("/equipe/admin/servidores/exportar", get(transfer::export))
        .route(
            "/equipe/admin/servidores/descobrir",
            get(discover::page).post(discover::act),
        )
        .route(
            "/equipe/admin/servidores/lista-inicial",
            get(transfer::starting).post(transfer::latest),
        )
        .route(
            "/equipe/admin/servidores/importar",
            get(transfer::form)
                .merge(post(transfer::preview).layer(DefaultBodyLimit::max(transfer::MAX_UPLOAD))),
        )
        .route(
            "/equipe/admin/servidores/importar/confirmar",
            post(transfer::confirm).layer(DefaultBodyLimit::max(transfer::MAX_CONFIRMATION)),
        )
        .route("/equipe/admin/servidores/{id}", get(show).post(edit))
        .route("/equipe/admin/servidores/{id}/situacao", post(set_state))
        .route("/equipe/admin/servidores/{id}/mover", post(step))
        .route("/equipe/admin/servidores/{id}/remover", post(remove))
        .route("/equipe/acervo/servidores-da-busca", post(choice::choose))
}

/// The page of a server.
pub(crate) fn page_of(id: ServerId) -> String {
    format!("{LIST}/{id}")
}

/// Whether the operator keeps the list.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.copying.servers.is_some() && session.identity.can(Permission::CatalogServers)
}

type Port = Arc<dyn SourceServers>;

/// The signed-in operator and the list, or the answer that ends the request.
fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.copying.servers.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::CatalogServers) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogServers,
        ])));
    }
    Ok((session, port))
}

async fn servers(port: &Port) -> Result<Kept, Box<Response>> {
    let port = Arc::clone(port);
    match tokio::task::spawn_blocking(move || Kept::read(&port)).await {
        Ok(Some(servers)) => Ok(servers),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Runs `command` for the operator: what it did, or the refusal to explain; any other
/// failure ends the request.
async fn change(
    port: &Port,
    session: &ActiveSession,
    command: ServerCommand,
) -> Result<Result<ServerOutput, ServerRefusal>, Box<Response>> {
    change_with(port, session, command, None).await
}

/// As [`change`], keeping the password just typed for the server the command writes.
async fn change_with(
    port: &Port,
    session: &ActiveSession,
    command: ServerCommand,
    password: Option<ServerPassword>,
) -> Result<Result<ServerOutput, ServerRefusal>, Box<Response>> {
    let port = Arc::clone(port);
    let staff = session.identity.id;
    let changed = tokio::task::spawn_blocking(move || match password {
        Some(password) => port.save_server(Some(staff), command, &password),
        None => port.change_server(Some(staff), command),
    });
    match changed.await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(ServerError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(ServerError::Denied)) => Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogServers,
        ]))),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Who changed the server last, and when, in words (interaction pattern 1.10).
async fn last_change(state: &AppState, id: ServerId) -> String {
    let t = &state.inner.i18n;
    let last = match state.trail.clone() {
        Some(trail) => {
            tokio::task::spawn_blocking(move || trail.trail(AuditEntity::SourceServer, id.0, 0, 1))
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|page| page.entries.into_iter().next())
        }
        None => None,
    };
    let Some(entry) = last else {
        return t.get("sources-changed-by-someone");
    };
    let who = entry.actor.unwrap_or_else(|| t.get("trail-no-account"));
    let at = entry.at.unwrap_or_default();
    let when = crate::patrons::logged_text(t, &at);
    t.get_texts("sources-changed-by", &[("who", &who), ("when", &when)])
}

/// What the page of a server shows besides its fields.
#[derive(Default)]
struct Said {
    refused: Option<String>,
    conflict: Option<ServerConflict>,
    tested: Option<ServerTestResult>,
    health: Option<ServerHealth>,
    /// Whether the fields differ from what is kept, though nobody typed yet.
    unsaved: bool,
}

/// The page of `stored`, or of a new server, with the fields as `typed`.
fn page(
    state: &AppState,
    session: &ActiveSession,
    stored: Option<&SourceServer>,
    typed: &Typed,
    said: Said,
) -> Response {
    let t = &state.inner.i18n;
    let refused = said.refused.is_some() || said.conflict.is_some();
    let form = typed.form(t, stored);
    let list = match typed.records() {
        Some(records) => list::of_kind(records),
        None => LIST.to_owned(),
    };
    let body = render(&SourceServerPage {
        t,
        csrf: &session.csrf,
        heading: stored.map_or_else(
            || t.get("sources-new"),
            |server| t.get_with("sources-one", "name", &server.entry.name),
        ),
        back: list,
        history: stored.map(|server| format!("{}/historico", page_of(server.id))),
        state: stored.map(|server| t.get(list::state_about(server.entry.state))),
        health: said.health,
        refused: said.refused,
        conflict: said.conflict,
        form,
        unsaved: refused
            || said.unsaved
            || said.tested.as_ref().is_some_and(|tested| tested.unsaved),
        tested: said.tested,
        can_test: state.copying.tester.is_some(),
        remove: stored.map(|server| format!("{}/remover", page_of(server.id))),
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, body).into_response()
}

/// `GET /equipe/admin/servidores/novo` (item 6e).
async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => {
            let typed = Typed::blank(params.records());
            page(&state, &session, None, &typed, Said::default())
        }
        Err(response) => *response,
    }
}

/// How the page of a server opens.
#[derive(Debug, Deserialize)]
struct Shown {
    /// `novo` fills in the address the server said it moved to (item 19a).
    #[serde(default)]
    endereco: String,
}

/// `GET /equipe/admin/servidores/{id}` (item 6e).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(shown): Query<Shown>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match servers(&port).await {
        Ok(servers) => match servers.iter().find(|server| server.id.0 == id) {
            Some(server) => {
                let mut typed = Typed::of(server);
                let moved = servers.moved.get(&server.id);
                let moved = moved.filter(|_| shown.endereco == "novo");
                if let Some(address) = moved {
                    typed.move_to(address);
                }
                let said = Said {
                    health: health::of(&state, server.id).await,
                    unsaved: moved.is_some(),
                    ..Said::default()
                };
                page(&state, &session, Some(server), &typed, said)
            }
            None => list::gone(&state, &session, &servers),
        },
        Err(response) => *response,
    }
}

/// `POST /equipe/admin/servidores/novo`: adds a server at the end of the list, or tests it.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match tester(&state, &typed) {
        Some(tester) => testing::run(&state, &session, tester, None, typed).await,
        None => save(&state, &session, &port, None, typed).await,
    }
}

/// `POST /equipe/admin/servidores/{id}`: writes everything about a server again, or
/// tests it.
async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let servers = match servers(&port).await {
        Ok(servers) => servers,
        Err(response) => return *response,
    };
    let Some(stored) = servers.iter().find(|server| server.id.0 == id) else {
        return list::gone(&state, &session, &servers);
    };
    match tester(&state, &typed) {
        Some(tester) => {
            let left_alone = servers.alone.contains_key(&stored.id);
            let listed = Some((stored, &port, left_alone));
            testing::run(&state, &session, tester, listed, typed).await
        }
        None => save(&state, &session, &port, Some(stored), typed).await,
    }
}

/// The tester, when the button pressed was **Test**.
fn tester(state: &AppState, typed: &Typed) -> Option<Arc<dyn ServerTester>> {
    state
        .copying
        .tester
        .clone()
        .filter(|_| !typed.testar.is_empty())
}

/// Saves what was typed, for a new server or over `stored`.
async fn save(
    state: &AppState,
    session: &ActiveSession,
    port: &Port,
    stored: Option<&SourceServer>,
    mut typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let refused = |typed: &Typed, why: String| {
        let said = Said {
            refused: Some(t.get_with("sources-not-saved", "why", &why)),
            ..Said::default()
        };
        page(state, session, stored, typed, said)
    };
    let entry = match typed.entry(stored) {
        Ok(entry) => entry,
        Err(problem) => {
            let text = typed.refuse(t, &problem);
            return refused(&typed, text);
        }
    };
    let command = match stored {
        None => ServerCommand::Add(Box::new(entry.clone())),
        Some(server) => ServerCommand::Edit {
            id: server.id,
            row_version: typed.version(),
            entry: Box::new(entry.clone()),
        },
    };
    match change_with(port, session, command, typed.password()).await {
        Ok(Ok(output)) => {
            let done = if stored.is_some() {
                "salvo"
            } else {
                "adicionado"
            };
            let id = match output {
                ServerOutput::Saved { id, .. } => Some(id),
                _ => None,
            };
            Redirect::to(&ListParams::of(entry.records).after(done, id, None)).into_response()
        }
        Ok(Err(ServerRefusal::Stale { .. })) => match reread(port, stored).await {
            Ok(Some(now)) => conflict(state, session, &now, &entry, typed).await,
            Ok(None) => removed(state, session, port).await,
            Err(response) => *response,
        },
        Ok(Err(ServerRefusal::Gone)) => removed(state, session, port).await,
        Ok(Err(ServerRefusal::Taken { .. })) => {
            let text = typed.refuse(t, &form::Problem::Taken(entry.access.kind()));
            refused(&typed, text)
        }
        Ok(Err(ServerRefusal::Invalid(problem))) => {
            let text = typed.refuse(t, &form::Problem::Entry(problem));
            refused(&typed, text)
        }
        Err(response) => *response,
    }
}

async fn reread(
    port: &Port,
    stored: Option<&SourceServer>,
) -> Result<Option<SourceServer>, Box<Response>> {
    let id = stored.map(|server| server.id);
    Ok(servers(port)
        .await?
        .servers
        .into_iter()
        .find(|server| Some(server.id) == id))
}

/// The list, saying the server is no longer in it.
async fn removed(state: &AppState, session: &ActiveSession, port: &Port) -> Response {
    match servers(port).await {
        Ok(servers) => list::gone(state, session, &servers),
        Err(response) => *response,
    }
}

/// The page after somebody else saved: what was typed stays over the version kept now, so
/// saving again is a decision (item 6g).
async fn conflict(
    state: &AppState,
    session: &ActiveSession,
    now: &SourceServer,
    entry: &ServerEntry,
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let typed = typed.over(now);
    let changes: Vec<_> = server_changes(&now.entry, entry)
        .iter()
        .map(|part| crate::trail_lines::change(t, part))
        .collect();
    let next = if changes.is_empty() {
        "sources-conflict-same"
    } else {
        "sources-conflict-next"
    };
    let text = format!("{} {}", last_change(state, now.id).await, t.get(next));
    let said = Said {
        conflict: Some(ServerConflict {
            text,
            changes,
            theirs: page_of(now.id),
        }),
        ..Said::default()
    };
    page(state, session, Some(now), &typed, said)
}

/// A button of a row, or the removal.
#[derive(Debug, Deserialize)]
struct Pressed {
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    situacao: String,
    #[serde(default)]
    passo: String,
}

/// Runs a button's command and returns to the list with the same filters (item 6d).
async fn press(
    state: &AppState,
    headers: &HeaderMap,
    params: ListParams,
    pressed: &Pressed,
    (id, command): (ServerId, Option<ServerCommand>),
    done: &str,
) -> Response {
    let (session, port) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &pressed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(command) = command else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // The message names the server, which the list no longer has after a removal.
    let before = match servers(&port).await {
        Ok(servers) => servers,
        Err(response) => return *response,
    };
    let Some(server) = before.iter().find(|server| server.id == id) else {
        return list::gone(state, &session, &before);
    };
    match change(&port, &session, command).await {
        Ok(Ok(ServerOutput::Removed)) => {
            let to = ListParams::of(server.entry.records).after(done, None, Some(server));
            Redirect::to(&to).into_response()
        }
        Ok(Ok(_)) => Redirect::to(&params.after(done, Some(id), None)).into_response(),
        Ok(Err(ServerRefusal::Stale { .. })) => {
            let t = &state.inner.i18n;
            let text = format!(
                "{} {}",
                last_change(state, id).await,
                t.get_with("sources-stale-list", "name", &server.entry.name)
            );
            match servers(&port).await {
                Ok(servers) => list::refused(state, &session, &servers, &params, text),
                Err(response) => *response,
            }
        }
        Ok(Err(_)) => removed(state, &session, &port).await,
        Err(response) => *response,
    }
}

/// `POST /equipe/admin/servidores/{id}/situacao` (item 6d).
async fn set_state(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ListParams>,
    Form(pressed): Form<Pressed>,
) -> Response {
    let id = ServerId(id);
    let command = ServerState::from_name(&pressed.situacao).map(|state| ServerCommand::SetState {
        id,
        row_version: pressed.row_version,
        state,
    });
    let done = pressed.situacao.clone();
    press(&state, &headers, params, &pressed, (id, command), &done).await
}

/// `POST /equipe/admin/servidores/{id}/mover` (item 6d).
async fn step(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ListParams>,
    Form(pressed): Form<Pressed>,
) -> Response {
    let id = ServerId(id);
    let step = match pressed.passo.as_str() {
        "sobe" => Some(Step::Up),
        "desce" => Some(Step::Down),
        _ => None,
    };
    let command = step.map(|step| ServerCommand::Move { id, step });
    let done = pressed.passo.clone();
    press(&state, &headers, params, &pressed, (id, command), &done).await
}

/// `POST /equipe/admin/servidores/{id}/remover` (item 6h).
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pressed): Form<Pressed>,
) -> Response {
    let id = ServerId(id);
    let command = Some(ServerCommand::Remove {
        id,
        row_version: pressed.row_version,
    });
    let params = ListParams::default();
    press(
        &state,
        &headers,
        params,
        &pressed,
        (id, command),
        "removido",
    )
    .await
}

/// The words of a part of a server that keeps a stored name.
pub(crate) fn part_value(
    t: &I18n,
    part: elzevir_app::trail::ServerPart,
    value: &str,
) -> Option<String> {
    use elzevir_app::trail::ServerPart;
    match part {
        ServerPart::Records => Some(t.get(&format!("sources-records-{value}"))),
        ServerPart::Charset if !value.is_empty() => Some(form::charset_label(t, value)),
        ServerPart::Format if matches!(value, "usmarc" | "unimarc") => {
            Some(form::syntax_label(value).to_owned())
        }
        ServerPart::OwnNetwork => Some(t.get(match value {
            "true" => "trail-yes",
            _ => "trail-no",
        })),
        ServerPart::TimeLimit => {
            let seconds = value.parse().unwrap_or_default();
            Some(t.get_numbers("sources-seconds", &[("count", seconds)]))
        }
        _ => None,
    }
}
