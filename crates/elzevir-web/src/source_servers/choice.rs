// SPDX-License-Identifier: GPL-3.0-or-later
//! The servers one operator's search asks, chosen in the search itself
//! (docs/specs/catalog/copy-cataloging.md, items 4a and 4c to 4f).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::source_servers::{
    MAX_ASKED, ServerCommand, ServerError, ServerId, ServerRecords, ServerRefusal, ServerState,
    SourceServer, SourceServers, asked_by,
};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{
    ChosenServer, I18n, SourceChoice, SourceChoiceAnswer, SourceSlot, StationSources,
};
use serde::Deserialize;

use crate::{AppState, render};

/// What a search of `records` shows `staff`: the servers it asks, and the choice of them
/// when the library keeps a list. `None` when there is nothing to ask or choose.
pub(crate) fn station_sources(
    state: &AppState,
    staff: StaffId,
    records: ServerRecords,
) -> Option<StationSources> {
    let names = match records {
        ServerRecords::Bibliographic => state.drafts.as_ref()?.of(staff).sources(),
        ServerRecords::Authority => state.authority_sources.as_ref()?(staff).authority_sources(),
    };
    let sources = state
        .source_servers
        .as_deref()
        .and_then(|port| shown(&state.inner.i18n, port, staff, records).ok())
        .unwrap_or_else(|| StationSources {
            slots: slots(names.into_iter().map(|name| (String::new(), name))),
            choice: None,
        });
    let choosable = sources.choice.as_ref();
    (!sources.slots.is_empty() || choosable.is_some_and(|choice| !choice.servers.is_empty()))
        .then_some(sources)
}

fn slots(servers: impl Iterator<Item = (String, String)>) -> Vec<SourceSlot> {
    servers
        .enumerate()
        .map(|(place, (server, name))| SourceSlot {
            place,
            server,
            name,
        })
        .collect()
}

/// The choice of `staff` as it is kept now.
fn shown(
    t: &I18n,
    port: &dyn SourceServers,
    staff: StaffId,
    records: ServerRecords,
) -> Result<StationSources, ServerError> {
    let (servers, marks) = (port.servers()?, port.marks(staff)?);
    let asked: Vec<&SourceServer> = asked_by(&servers, &marks, records).collect();
    let place = |id| asked.iter().position(|server| server.id == id);
    let offered: Vec<&SourceServer> = servers
        .iter()
        .filter(|server| {
            server.entry.records == records && server.entry.state != ServerState::Hidden
        })
        .collect();
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let choice = SourceChoice {
        records: records.as_str(),
        summary: t.get_numbers(
            "sources-choice",
            &[
                ("asked", count(asked.len().min(MAX_ASKED))),
                ("total", count(offered.len())),
            ],
        ),
        differs: offered.iter().any(|server| differs(&marks, server)),
        none: asked.is_empty(),
        servers: offered
            .iter()
            .map(|server| ChosenServer {
                id: server.id.0,
                name: server.entry.name.clone(),
                asked: place(server.id).is_some(),
                left_out: place(server.id).is_some_and(|place| place >= MAX_ASKED),
            })
            .collect(),
        said: None,
    };
    Ok(StationSources {
        slots: slots(
            asked
                .iter()
                .take(MAX_ASKED)
                .map(|server| (server.id.to_string(), server.entry.name.clone())),
        ),
        choice: Some(choice),
    })
}

/// Whether the operator's mark says other than the library's list.
fn differs(marks: &BTreeMap<ServerId, bool>, server: &SourceServer) -> bool {
    marks
        .get(&server.id)
        .is_some_and(|asked| *asked != (server.entry.state == ServerState::InUse))
}

/// A box ticked or unticked, or every mark taken away when it names no server.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chosen {
    records: String,
    server: Option<i64>,
    #[serde(default)]
    asked: bool,
}

impl Chosen {
    /// The marks to write (item 4c): none over what the library's list already says.
    fn commands(
        &self,
        servers: &[SourceServer],
        marks: &BTreeMap<ServerId, bool>,
        records: ServerRecords,
    ) -> Vec<ServerCommand> {
        let Some(id) = self.server.map(ServerId) else {
            return servers
                .iter()
                .filter(|server| server.entry.records == records && marks.contains_key(&server.id))
                .map(|server| ServerCommand::Mark {
                    id: server.id,
                    asked: None,
                })
                .collect();
        };
        let library = servers
            .iter()
            .any(|server| server.id == id && server.entry.state == ServerState::InUse);
        vec![ServerCommand::Mark {
            id,
            asked: (self.asked != library).then_some(self.asked),
        }]
    }
}

/// `POST /equipe/acervo/servidores-da-busca`: keeps the choice and shows it again (items 4c
/// and 4d).
pub(super) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(chosen): Json<Chosen>,
) -> Response {
    let staff = match crate::editing::authorize(&state, &headers) {
        Ok(session) => session.identity.id,
        Err(status) => return status.into_response(),
    };
    let Some(port) = state.source_servers.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(records) = ServerRecords::from_name(&chosen.records) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let context = state.clone();
    let kept = tokio::task::spawn_blocking(move || {
        let t = &context.inner.i18n;
        let gone = keep(&port, staff, &chosen, records)?;
        let mut sources = shown(t, port.as_ref(), staff, records)?;
        if let Some(choice) = sources.choice.as_mut().filter(|_| gone) {
            choice.said = Some(t.get("sources-gone"));
        }
        Ok::<_, ServerError>(sources)
    })
    .await;
    match kept {
        Ok(Ok(sources)) => render(&SourceChoiceAnswer {
            t: &state.inner.i18n,
            sources,
        }),
        Ok(Err(ServerError::Denied)) => StatusCode::FORBIDDEN.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Writes the marks; `true` when a server left the list meanwhile.
fn keep(
    port: &Arc<dyn SourceServers>,
    staff: StaffId,
    chosen: &Chosen,
    records: ServerRecords,
) -> Result<bool, ServerError> {
    let mut gone = false;
    for command in chosen.commands(&port.servers()?, &port.marks(staff)?, records) {
        match port.change_server(Some(staff), command) {
            Ok(_) => {}
            Err(ServerError::Refused(ServerRefusal::Gone)) => gone = true,
            Err(error) => return Err(error),
        }
    }
    Ok(gone)
}
