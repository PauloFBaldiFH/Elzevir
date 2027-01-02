// SPDX-License-Identifier: GPL-3.0-or-later
//! The server of a vendor (docs/specs/acquisitions/edifact.md, items 91 to 95).
//!
//! Koha: `admin/file_transports.pl`.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{
    EdiCommand, EdiConnection, EdiConnectionId, EdiError, EdiOutput, EdiRefusal, EdiServer,
    EdiServers, SecretKind, ServerDetails, ServerKind, ServerSecret, ServerTrouble,
};
use elzevir_web_templates::{EdiChoice, EdiServerPage, I18n, Notice};
use zeroize::Zeroizing;

use super::connections::{NEEDED, address, found};
use super::{failed, opened, words};
use crate::AppState;
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The port, as the page holds it.
type Port = Arc<dyn EdiServers>;

/// What a person sent.
#[derive(Default)]
struct Typed {
    csrf: String,
    row_version: i64,
    details: ServerDetails,
    password: Zeroizing<String>,
    key: Zeroizing<String>,
    seen_key: String,
    act: String,
}

impl Typed {
    /// The form; `None` when it is none of this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self::default();
        let details = &mut typed.details;
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => typed.csrf = value,
                "versao" => typed.row_version = value.parse().ok()?,
                "tipo" => details.kind = ServerKind::of(&value)?,
                "endereco" => details.host = value,
                "porta" if value.trim().is_empty() => details.port = 0,
                "porta" => details.port = value.trim().parse().ok()?,
                "usuario" => details.user = value,
                "por" => details.by = SecretKind::of(&value)?,
                "busca" => details.takes_from = value,
                "entrega" => details.puts_in = value,
                "senha" => typed.password = Zeroizing::new(value),
                // A form sends each end of line as two characters.
                "chave" => typed.key = Zeroizing::new(value.replace("\r\n", "\n")),
                "impressao" => typed.seen_key = value,
                "acao" => typed.act = value,
                _ => return None,
            }
        }
        let known = ["tentar", "salvar", "confirmar", "remover"];
        known.contains(&typed.act.as_str()).then_some(typed)
    }

    /// The secret typed, if one was.
    fn secret(&self) -> Result<Option<ServerSecret>, EdiRefusal> {
        let typed = match self.details.by {
            SecretKind::Password => &self.password,
            SecretKind::Key => &self.key,
        };
        if typed.is_empty() {
            return Ok(None);
        }
        ServerSecret::new(self.details.by, typed)
            .map(Some)
            .ok_or(EdiRefusal::BadSecret)
    }
}

/// Who asks, for what.
struct Asked {
    session: ActiveSession,
    port: Port,
    connection: EdiConnection,
}

impl Asked {
    fn page(&self) -> String {
        format!("{}/servidor", address(self.connection.id))
    }

    /// Does `what` with the port away from the async threads.
    async fn with<T: Send + 'static>(
        &self,
        what: impl FnOnce(&dyn EdiServers) -> T + Send + 'static,
    ) -> Result<T, Response> {
        let port = Arc::clone(&self.port);
        tokio::task::spawn_blocking(move || what(&*port))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())
    }

    /// The server of the connection, if it has one.
    async fn server(&self) -> Result<Option<EdiServer>, Response> {
        let id = self.connection.id;
        self.with(move |port| port.server(id))
            .await?
            .map_err(|error| failed(&error, NEEDED))
    }
}

/// The session, the ports and the connection, or the answer to who cannot have them.
async fn asked(state: &AppState, headers: &HeaderMap, number: i64) -> Result<Asked, Response> {
    let (session, edi) = opened(state, headers, NEEDED).map_err(|response| *response)?;
    let Some(port) = state.modules.edi_servers().cloned() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    Ok(Asked {
        connection: found(&edi, number).await?,
        session,
        port,
    })
}

/// What the page shows over what is kept.
#[derive(Default)]
struct Shown {
    notice: Option<Notice>,
    /// What was typed and refused.
    typed: Option<ServerDetails>,
    /// The key that answered and nobody confirmed.
    new_key: Option<String>,
}

async fn page(state: &AppState, asked: &Asked, shown: Shown) -> Response {
    let server = match asked.server().await {
        Ok(server) => server,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let warns = shown.typed.is_some();
    let kept = server.as_ref().map(|server| server.details.clone());
    let is_kept = kept.is_some();
    let details = shown.typed.or(kept).unwrap_or_default();
    let (has_secret, host_key) = server.map_or((false, None), |server| {
        (server.secret.is_some(), server.host_key)
    });
    let page = EdiServerPage {
        t,
        csrf: &asked.session.csrf,
        connection: address(asked.connection.id),
        description: asked.connection.details.description.clone(),
        action: asked.page(),
        notice: shown.notice,
        row_version: asked.connection.row_version,
        kept: is_kept,
        kinds: kinds(t, details.kind),
        host: details.host,
        port: match details.port {
            0 => String::new(),
            port => port.to_string(),
        },
        user: details.user,
        by: (SecretKind::ALL.into_iter())
            .map(|one| EdiChoice {
                value: one.stored(),
                name: t.get(match one {
                    SecretKind::Password => "edi-server-by-password",
                    SecretKind::Key => "edi-server-by-key",
                }),
                selected: one == details.by,
            })
            .collect(),
        has_secret,
        takes_from: details.takes_from,
        puts_in: details.puts_in,
        host_key: host_key.unwrap_or_default(),
        new_key: shown.new_key,
        warns,
    };
    answered(&page, warns)
}

/// How a server is spoken to, to choose.
fn kinds(t: &I18n, chosen: ServerKind) -> Vec<EdiChoice> {
    (ServerKind::ALL.into_iter())
        .map(|one| EdiChoice {
            value: one.stored(),
            name: t.get(match one {
                ServerKind::Sftp => "edi-server-sftp",
                ServerKind::FtpPassive => "edi-server-ftp-passive",
                ServerKind::FtpActive => "edi-server-ftp-active",
            }),
            selected: one == chosen,
        })
        .collect()
}

/// `GET /equipe/aquisicao/edi/conexoes/{connection}/servidor`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let asked = match asked(&state, &headers, number).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    let shown = Shown {
        notice: notice(&state, &headers, &asked.session, &asked.page()),
        ..Shown::default()
    };
    page(&state, &asked, shown).await
}

/// `POST /equipe/aquisicao/edi/conexoes/{connection}/servidor`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Vec<(String, String)>>,
) -> Response {
    let Some(typed) = Typed::read(sent) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    let asked = match asked(&state, &headers, number).await {
        Ok(asked) => asked,
        Err(response) => return response,
    };
    if !tokens_match(&asked.session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (connection, row_version) = (asked.connection.id, typed.row_version);
    let (command, said) = match typed.act.as_str() {
        "tentar" => return tries(&state, &asked).await,
        "salvar" => (
            EdiCommand::SetServer {
                connection,
                row_version,
                details: typed.details.clone(),
                secret: None,
            },
            "edi-server-saved",
        ),
        "confirmar" => (
            EdiCommand::ConfirmKey {
                connection,
                row_version,
                key: typed.seen_key.clone(),
            },
            "edi-key-was-confirmed",
        ),
        "remover" => (
            EdiCommand::RemoveServer {
                connection,
                row_version,
            },
            "edi-server-removed",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    save((&state, &headers), &asked, (command, said), typed).await
}

/// Does what the form asks.
async fn save(
    (state, headers): (&AppState, &HeaderMap),
    asked: &Asked,
    (command, said): (EdiCommand, &str),
    typed: Typed,
) -> Response {
    let sets = matches!(command, EdiCommand::SetServer { .. });
    let secret = if sets { typed.secret() } else { Ok(None) };
    let actor = asked.session.identity.id;
    let done = match secret {
        Ok(secret) => {
            let change =
                move |port: &dyn EdiServers| port.change_server(actor, command, secret.as_ref());
            match asked.with(change).await {
                Ok(done) => done,
                Err(response) => return response,
            }
        }
        Err(refusal) => Err(refusal.into()),
    };
    let t = &state.inner.i18n;
    match done {
        Ok(EdiOutput::Connection(id)) => {
            let to = if said == "edi-server-removed" {
                address(id)
            } else {
                asked.page()
            };
            go(state, (headers, &asked.session), &to, ok(t.get(said)))
        }
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => {
            let shown = Shown {
                notice: Some(refused(words::said(t, &refusal))),
                typed: sets.then_some(typed.details),
                new_key: None,
            };
            page(state, asked, shown).await
        }
        Err(error) => failed(&error, NEEDED),
    }
}

/// Goes in at the server as it is kept, and says what it found (item 95).
async fn tries(state: &AppState, asked: &Asked) -> Response {
    let t = &state.inner.i18n;
    let server = match asked.server().await {
        Ok(Some(server)) => server,
        Ok(None) => {
            let notice = Some(refused(words::said(t, &EdiRefusal::NoServer)));
            let shown = Shown {
                notice,
                ..Shown::default()
            };
            return page(state, asked, shown).await;
        }
        Err(response) => return response,
    };
    let shown = match asked.with(move |port| port.try_server(&server)).await {
        Ok(Ok(files)) => Shown {
            notice: Some(ok(counted(t, "edi-server-works", files))),
            ..Shown::default()
        },
        Ok(Err(ServerTrouble::Key(key))) => Shown {
            new_key: Some(key),
            ..Shown::default()
        },
        Ok(Err(trouble)) => Shown {
            notice: Some(refused(words::fault_kind(t, trouble.fault()))),
            ..Shown::default()
        },
        Err(response) => return response,
    };
    page(state, asked, shown).await
}

/// The page of the server of a connection, when this server has where to keep secrets.
pub(super) fn of(state: &AppState, connection: EdiConnectionId) -> Option<String> {
    state
        .modules
        .edi_servers()
        .map(|_| format!("{}/servidor", address(connection)))
}
