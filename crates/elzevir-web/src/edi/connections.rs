// SPDX-License-Identifier: GPL-3.0-or-later
//! The connections with vendors (docs/specs/acquisitions/edifact.md, items 25 to 27).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{
    ConnectionDetails, EdiCommand, EdiConnection, EdiConnectionId, EdiError, EdiKind, EdiOutput,
    EdiRefusal, GivenBy,
};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::VendorId;
use elzevir_web_templates::{
    BarBranch, EdiChoice, EdiConnectionPage, EdiConnectionRow, EdiConnectionsPage, EdiKept, Notice,
};

use super::{CONNECTIONS, Port, failed, givers, opened, reads, with, words};
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const NEEDED: Permission = Permission::EdiConnections;

/// The address of a connection.
fn address(connection: EdiConnectionId) -> String {
    format!("{CONNECTIONS}/{}", connection.0)
}

/// `GET /equipe/aquisicao/edi/conexoes`.
pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let connections = match with(&port, |port| port.connections()).await {
        Ok(connections) => connections,
        Err(error) => return failed(&error, NEEDED),
    };
    let t = &state.inner.i18n;
    let row = |one: &EdiConnection| {
        let comes = one.details.kinds.iter().map(|kind| words::kind(t, *kind));
        EdiConnectionRow {
            href: address(one.id),
            description: one.details.description.clone(),
            vendor: one.vendor_name.clone(),
            code: one.details.code.clone(),
            comes: comes.collect::<Vec<_>>().join(", "),
            on: one.details.on,
        }
    };
    render(&EdiConnectionsPage {
        t,
        notice: notice(&state, &headers, &session, CONNECTIONS),
        messages: reads(&state, &session),
        total: counted(t, "edi-connection-count", connections.len()),
        rows: connections.iter().map(row).collect(),
    })
}

/// What a person sent.
#[derive(Debug, Default)]
pub(super) struct Typed {
    csrf: String,
    row_version: i64,
    description: String,
    vendor: Option<VendorId>,
    code: String,
    given_by: Option<GivenBy>,
    kinds: Vec<EdiKind>,
    on: bool,
    act: String,
}

impl Typed {
    /// The form; `None` when it is none of this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "versao" => typed.row_version = value.parse().ok()?,
                "descricao" => typed.description = value,
                "fornecedor" => typed.vendor = value.parse().ok().map(VendorId),
                "codigo" => typed.code = value,
                "dado_por" => typed.given_by = Some(GivenBy::of(&value)?),
                "vem" => typed.kinds.push(EdiKind::of(&value)?),
                "ligada" => typed.on = true,
                "acao" => typed.act = value,
                _ => return None,
            }
        }
        Some(typed)
    }

    /// As the page shows a connection that is kept; a new one starts on.
    fn of(kept: Option<&EdiConnection>) -> Self {
        let Some(kept) = kept else {
            return Self {
                given_by: Some(GivenBy::Ean),
                kinds: EdiKind::ALL.to_vec(),
                on: true,
                ..Self::default()
            };
        };
        let details = kept.details.clone();
        Self {
            description: details.description,
            vendor: Some(details.vendor),
            code: details.code,
            given_by: Some(details.given_by),
            kinds: details.kinds,
            on: details.on,
            ..Self::default()
        }
    }

    /// What is said of the connection.
    fn details(&self) -> Result<ConnectionDetails, EdiRefusal> {
        Ok(ConnectionDetails {
            description: self.description.clone(),
            vendor: self.vendor.ok_or(EdiRefusal::UnknownVendor)?,
            code: self.code.clone(),
            given_by: self.given_by.ok_or(EdiRefusal::BadCode)?,
            kinds: self.kinds.clone(),
            on: self.on,
        })
    }
}

/// The page over `kept`, or to add one, with what was typed and refused.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    kept: Option<&EdiConnection>,
    (notice, typed): (Option<Notice>, Option<Typed>),
) -> Response {
    let t = &state.inner.i18n;
    let warns = typed.is_some();
    let typed = typed.unwrap_or_else(|| Typed::of(kept));
    let page = EdiConnectionPage {
        t,
        csrf: &session.csrf,
        heading: kept.map_or_else(
            || t.get("edi-connection-new"),
            |kept| kept.details.description.clone(),
        ),
        action: kept.map_or_else(|| format!("{CONNECTIONS}/nova"), |kept| address(kept.id)),
        notice,
        kept: kept.map(|kept| EdiKept {
            row_version: kept.row_version,
            messages: t.get_numbers("edi-connection-messages", &[("count", kept.messages)]),
            removable: kept.messages == 0,
        }),
        vendors: vendors(state, typed.vendor).await,
        description: typed.description,
        code: typed.code,
        given_by: givers(t, typed.given_by),
        kinds: (EdiKind::ALL.into_iter())
            .map(|kind| EdiChoice {
                value: kind.stored(),
                name: words::kind(t, kind),
                selected: typed.kinds.contains(&kind),
            })
            .collect(),
        on: typed.on,
        warns,
    };
    answered(&page, warns)
}

/// The vendors in use, and the chosen one even when it is not.
async fn vendors(state: &AppState, chosen: Option<VendorId>) -> Vec<BarBranch> {
    let Some(port) = state.vendors.clone() else {
        return Vec::new();
    };
    let read = tokio::task::spawn_blocking(move || port.vendors()).await;
    (read.ok().and_then(Result::ok).into_iter().flatten())
        .filter(|vendor| vendor.active || Some(vendor.id) == chosen)
        .map(|vendor| BarBranch {
            id: vendor.id.0,
            selected: Some(vendor.id) == chosen,
            name: vendor.name,
        })
        .collect()
}

/// `GET /equipe/aquisicao/edi/conexoes/nova`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers, NEEDED) {
        Ok((session, _)) => page(&state, &session, None, (None, None)).await,
        Err(response) => *response,
    }
}

/// The connection `number`.
async fn found(port: &Port, number: i64) -> Result<EdiConnection, Response> {
    let all = with(port, |port| port.connections()).await;
    let all = all.map_err(|error| failed(&error, NEEDED))?;
    (all.into_iter().find(|one| one.id.0 == number))
        .ok_or_else(|| StatusCode::NOT_FOUND.into_response())
}

/// `GET /equipe/aquisicao/edi/conexoes/{connection}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match found(&port, number).await {
        Ok(kept) => {
            let said = notice(&state, &headers, &session, &address(kept.id));
            page(&state, &session, Some(&kept), (said, None)).await
        }
        Err(response) => response,
    }
}

/// Does what the form asks over `kept`, or adds a connection.
async fn save(
    (state, headers): (&AppState, &HeaderMap),
    (session, port): (&ActiveSession, &Port),
    kept: Option<&EdiConnection>,
    typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let removes = typed.act == "remover";
    let command = match (typed.act.as_str(), kept) {
        ("salvar", None) => typed.details().map(EdiCommand::Connect),
        ("salvar", Some(kept)) => typed.details().map(|details| EdiCommand::Change {
            connection: kept.id,
            row_version: typed.row_version,
            details,
        }),
        ("remover", Some(kept)) => Ok(EdiCommand::Remove {
            connection: kept.id,
            row_version: typed.row_version,
        }),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let actor = session.identity.id;
    let done = match command {
        Ok(command) => with(port, move |port| port.change_edi(actor, command)).await,
        Err(refusal) => Err(refusal.into()),
    };
    match done {
        Ok(EdiOutput::Connection(_)) if removes => {
            let said = ok(t.get("edi-connection-removed"));
            go(state, (headers, session), CONNECTIONS, said)
        }
        Ok(EdiOutput::Connection(id)) => {
            let said = ok(t.get("edi-connection-saved"));
            go(state, (headers, session), &address(id), said)
        }
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => {
            let said = Some(refused(words::said(t, &refusal)));
            // A removal sends none of the fields, so they show as they are kept.
            page(state, session, kept, (said, (!removes).then_some(typed))).await
        }
        Err(error) => failed(&error, NEEDED),
    }
}

/// The session, the port and the form, or the answer to who cannot send it.
fn asked(
    state: &AppState,
    headers: &HeaderMap,
    sent: Vec<(String, String)>,
) -> Result<(ActiveSession, Port, Typed), Box<Response>> {
    let (session, port) = opened(state, headers, NEEDED)?;
    let Some(typed) = Typed::read(sent) else {
        let response = (StatusCode::BAD_REQUEST, "unknown field");
        return Err(Box::new(response.into_response()));
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, port, typed))
}

/// `POST /equipe/aquisicao/edi/conexoes/nova`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    match asked(&state, &headers, sent) {
        Ok((session, port, typed)) => {
            save((&state, &headers), (&session, &port), None, typed).await
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/edi/conexoes/{connection}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port, typed) = match asked(&state, &headers, sent) {
        Ok(asked) => asked,
        Err(response) => return *response,
    };
    match found(&port, number).await {
        Ok(kept) => save((&state, &headers), (&session, &port), Some(&kept), typed).await,
        Err(response) => response,
    }
}

/// `GET /equipe/aquisicao/edi/conexoes/{connection}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    if let Err(response) = opened(&state, &headers, NEEDED) {
        return *response;
    }
    crate::entity_trail::of_edi_connection(&state, &headers, number, &query).await
}
