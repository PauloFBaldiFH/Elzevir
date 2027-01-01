// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals, under Administration (docs/specs/circulation/sip2.md,
//! items 40 and 41).
//!
//! Koha: `admin/sip2.pl` and the screens of the `sip2` module.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::card_tries::Attempts;
use elzevir_app::sign_in_guard::SignInGuard;
use elzevir_app::sip_terminals::{
    Encoding, MAX_TERMINAL_NAME, MAX_TERMINALS, SipTerminal, SipTerminals, TerminalCommand,
    TerminalEntry, TerminalError, TerminalId, TerminalRefusal, TerminalWays, Terminator,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::StaffMember;
use elzevir_app::terminal_board::{LastMessage, Outcome, TerminalBoard, TerminalSeen};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    I18n, TerminalChoice, TerminalField, TerminalPage, TerminalRow, TerminalsPage,
};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod bins;
mod import;

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/autoatendimento";

/// What the screen of the terminals reads and writes.
#[derive(Clone)]
pub struct SelfCheckTerminals {
    /// The register.
    pub terminals: Arc<dyn SipTerminals>,
    /// What each terminal is doing.
    pub board: Arc<TerminalBoard>,
    /// The refused passwords of the terminals, counted with those of the staff interface
    /// (docs/specs/circulation/sip2.md, item 18a).
    pub sign_ins: Arc<SignInGuard>,
    /// The patrons' refused passwords, counted with those of the OPAC (item 21b).
    pub attempts: Arc<Attempts>,
    /// Where the machines connect; `None` when the server does not listen to them.
    pub listen: Option<SocketAddr>,
}

/// The addresses of this module; the History is with the others.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/autoatendimento", get(list))
        .route("/equipe/admin/autoatendimento/novo", get(new).post(add))
        .route(
            "/equipe/admin/autoatendimento/importar",
            get(import::form)
                .post(import::send)
                .layer(DefaultBodyLimit::max(import::MAX_BODY)),
        )
        .route("/equipe/admin/autoatendimento/separacao", get(bins::list))
        .route(
            "/equipe/admin/autoatendimento/separacao/nova",
            get(bins::new).post(bins::add),
        )
        .route(
            "/equipe/admin/autoatendimento/separacao/{id}",
            get(bins::show).post(bins::change),
        )
        .route("/equipe/admin/autoatendimento/{id}", get(show).post(change))
}

/// Whether the operator keeps the terminals.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.protocols.self_check.is_some() && session.identity.can(Permission::SelfCheckTerminals)
}

/// The signed-in operator and the terminals, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, SelfCheckTerminals), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.protocols.self_check.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::SelfCheckTerminals) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::SelfCheckTerminals,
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

/// What the pages read: the terminals, the staff accounts and the branches, by name.
struct Library {
    terminals: Vec<SipTerminal>,
    accounts: Vec<StaffMember>,
    branches: Vec<(BranchId, String)>,
}

async fn library(state: &AppState, port: &SelfCheckTerminals) -> Result<Library, Unread> {
    let (terminals, catalog) = (
        Arc::clone(&port.terminals),
        Arc::clone(&state.inner.opac.catalog),
    );
    let profiles = state.staff_profiles.clone().ok_or(Unread)?;
    let read = move || -> Result<Library, Unread> {
        let codes = catalog.codes().map_err(|_| Unread)?;
        Ok(Library {
            terminals: terminals.terminals().map_err(|_| Unread)?,
            accounts: profiles.members().map_err(|_| Unread)?,
            branches: codes
                .branches
                .into_iter()
                .map(|branch| (branch.id, branch.name))
                .collect(),
        })
    };
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| Unread)?
}

/// Query string of the list: what the last command did.
#[derive(Default, Deserialize)]
struct ListQuery {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/autoatendimento`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(library) = library(&state, &port).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let accounts: BTreeMap<_, _> = library.accounts.iter().map(|one| (one.id, one)).collect();
    let seen = port.board.now();
    let rows: Vec<_> = library
        .terminals
        .into_iter()
        .map(|terminal| {
            let seen = seen.get(&terminal.id).cloned().unwrap_or_default();
            let hindrance = hindrance(&terminal, accounts.get(&terminal.entry.staff).copied());
            TerminalRow {
                url: page_of(terminal.id),
                name: terminal.entry.name,
                login: terminal.login,
                branch: terminal.branch_name,
                now: now_text(t, &seen, hindrance),
                hindered: hindrance.is_some_and(|key| key != "terminals-off"),
                last: seen.last.map(|last| last_text(&state, &last)),
            }
        })
        .collect();
    let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    render(&TerminalsPage {
        t,
        csrf: &session.csrf,
        address: port.listen.map(|listen| listen.to_string()),
        security: security_text(&state, port.board.secure_until()),
        total: t.get_numbers("terminals-total", &[("count", count)]),
        rows,
        notice: match query.feito.as_deref() {
            Some("salvo") => Some((t.get("terminals-saved"), false)),
            Some("incluidos") => Some((t.get("terminals-imported"), false)),
            Some("retirado") => Some((t.get("terminals-removed"), false)),
            Some("sumiu") => Some((t.get("terminals-error-gone"), true)),
            _ => None,
        },
    })
    .into_response()
}

/// How long before the certificate ends the screen starts to warn.
const ENDS_SOON: SignedDuration = SignedDuration::from_hours(14 * 24);

/// Whether the connections are secure and until when, and whether somebody must act (item 43).
fn security_text(state: &AppState, until: Option<Timestamp>) -> (String, bool) {
    let t = &state.inner.i18n;
    let Some(until) = until else {
        return (t.get("terminals-not-secure"), false);
    };
    let now = crate::circulation::now(state).timestamp();
    let zone = state.inner.config.time_zone.clone();
    let when = crate::patrons::moment_text(t, until.to_zoned(zone).datetime());
    let (key, warns) = if until <= now {
        ("terminals-certificate-ended", true)
    } else if until.duration_since(now) < ENDS_SOON {
        ("terminals-certificate-ends-soon", true)
    } else {
        ("terminals-secure", false)
    };
    (t.get_with(key, "when", &when), warns)
}

/// Why the terminal cannot sign in, when something in Elzevir keeps it out.
fn hindrance(terminal: &SipTerminal, account: Option<&StaffMember>) -> Option<&'static str> {
    if !terminal.entry.active {
        return Some("terminals-off");
    }
    match account {
        Some(account) if !account.active => Some("terminals-account-disabled"),
        Some(account) if !operates(account) => Some("terminals-account-no-desk"),
        _ => None,
    }
}

/// Whether the account may do what a terminal does.
fn operates(account: &StaffMember) -> bool {
    [Permission::StaffInterface, Permission::OperateDesk]
        .iter()
        .all(|needed| account.permissions.contains(needed))
}

/// "Connected", or why it is not.
fn now_text(t: &I18n, seen: &TerminalSeen, hindrance: Option<&'static str>) -> String {
    if let Some(key) = hindrance {
        return t.get(key);
    }
    let count = u64::try_from(seen.connections).unwrap_or(u64::MAX);
    if count == 0 {
        t.get("terminals-not-connected")
    } else {
        t.get_numbers("terminals-connected", &[("count", count)])
    }
}

/// "Checkout, answered, on 2026-12-25 14:30".
fn last_text(state: &AppState, last: &LastMessage) -> String {
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    let message = t.get(message_key(&last.code));
    let outcome = t.get(match last.outcome {
        Outcome::Answered => "terminals-outcome-answered",
        Outcome::Refused => "terminals-outcome-refused",
        Outcome::Waiting => "terminals-outcome-waiting",
        Outcome::Unavailable => "terminals-outcome-unavailable",
        Outcome::Closed => "terminals-outcome-closed",
    });
    let when = crate::patrons::moment_text(t, last.at.to_zoned(zone).datetime());
    t.get_texts(
        "terminals-last-message",
        &[
            ("message", &message),
            ("outcome", &outcome),
            ("when", &when),
        ],
    )
}

/// What a message asks, by its code (docs/specs/circulation/sip2.md, item 13).
fn message_key(code: &str) -> &'static str {
    match code {
        "01" => "terminals-message-block",
        "09" => "terminals-message-checkin",
        "11" => "terminals-message-checkout",
        "15" => "terminals-message-hold",
        "17" => "terminals-message-item",
        "19" => "terminals-message-item-update",
        "23" | "63" => "terminals-message-patron",
        "25" => "terminals-message-enable",
        "29" => "terminals-message-renew",
        "35" => "terminals-message-end",
        "37" => "terminals-message-payment",
        "65" => "terminals-message-renew-all",
        "93" => "terminals-message-login",
        "97" => "terminals-message-resend",
        "99" => "terminals-message-status",
        _ => "terminals-message-unknown",
    }
}

/// The page of a terminal.
fn page_of(id: TerminalId) -> String {
    format!("{LIST}/{}", id.0)
}

/// The posted form. "Take away" posts no field but the version.
#[derive(Default, Deserialize)]
struct Posted {
    csrf: String,
    /// The button: `salvar` or `retirar`.
    #[serde(default)]
    acao: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    conta: i64,
    #[serde(default)]
    filial: i64,
    #[serde(default)]
    ligado: Option<String>,
    #[serde(default)]
    fim: String,
    #[serde(default)]
    codificacao: String,
    /// What becomes of what is paid in excess: `credito` or `recusar`.
    #[serde(default)]
    excesso: String,
    #[serde(default)]
    perdao: String,
}

impl Posted {
    /// What the form says; `None` when a list has a value the page never offers.
    fn entry(&self) -> Option<TerminalEntry> {
        let writeoff = self.perdao.trim();
        Some(TerminalEntry {
            name: self.nome.trim().to_owned(),
            staff: StaffId(self.conta),
            branch: BranchId(self.filial),
            ways: TerminalWays {
                terminator: Terminator::from_name(&self.fim)?,
                encoding: Encoding::from_name(&self.codificacao)?,
                keeps_excess: match self.excesso.as_str() {
                    "credito" => true,
                    "recusar" => false,
                    _ => return None,
                },
                writeoff_type: (!writeoff.is_empty()).then(|| writeoff.to_owned()),
            },
            active: self.ligado.is_some(),
        })
    }
}

/// Why a change was refused, and the field to correct.
type Refused = (String, Option<TerminalField>);

/// The form over `kept`, holding `typed` when the person changed it.
fn form(
    state: &AppState,
    session: &ActiveSession,
    library: &Library,
    kept: Option<&SipTerminal>,
    (typed, refused, conflict): (Option<TerminalEntry>, Option<Refused>, bool),
) -> Response {
    let t = &state.inner.i18n;
    let unsaved = typed
        .as_ref()
        .is_some_and(|typed| kept.is_none_or(|kept| kept.entry != *typed));
    let entry = typed
        .or_else(|| kept.map(|kept| kept.entry.clone()))
        .unwrap_or_else(|| TerminalEntry {
            name: String::new(),
            staff: StaffId(0),
            branch: BranchId(0),
            ways: TerminalWays::default(),
            active: true,
        });
    let taken = |account: StaffId| {
        library.terminals.iter().any(|other| {
            other.entry.staff == account && kept.is_none_or(|kept| kept.id != other.id)
        })
    };
    let accounts = library
        .accounts
        .iter()
        .filter(|account| account.id == entry.staff || account.active && !taken(account.id))
        .map(|account| TerminalChoice {
            value: account.id.0,
            label: if operates(account) {
                account.login.clone()
            } else {
                t.get_with("terminals-account-lacks", "login", &account.login)
            },
            chosen: account.id == entry.staff,
        })
        .collect();
    let branches = library
        .branches
        .iter()
        .map(|(id, name)| TerminalChoice {
            value: id.0,
            label: name.clone(),
            chosen: *id == entry.branch,
        })
        .collect();
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let page = render(&TerminalPage {
        t,
        csrf: &session.csrf,
        heading: match kept {
            Some(kept) => t.get_with("terminals-one", "name", &kept.entry.name),
            None => t.get("terminals-new"),
        },
        action: kept.map_or_else(|| format!("{LIST}/novo"), |kept| page_of(kept.id)),
        row_version: kept.map(|kept| kept.row_version),
        name: entry.name,
        accounts,
        branches,
        active: entry.active,
        ending: entry.ways.terminator.as_str(),
        encoding: entry.ways.encoding.as_str(),
        keeps_excess: entry.ways.keeps_excess,
        writeoff_type: entry.ways.writeoff_type.unwrap_or_default(),
        unsaved,
        refused,
        conflict,
    });
    (status, page).into_response()
}

/// `GET /equipe/admin/autoatendimento/novo`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match library(&state, &port).await {
        Ok(library) => form(&state, &session, &library, None, (None, None, false)),
        Err(Unread) => unavailable(),
    }
}

/// `GET /equipe/admin/autoatendimento/{id}`.
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(library) = library(&state, &port).await else {
        return unavailable();
    };
    match library.terminals.iter().find(|one| one.id.0 == id) {
        Some(kept) => form(&state, &session, &library, Some(kept), (None, None, false)),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `POST /equipe/admin/autoatendimento/novo`.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    write(&state, &headers, None, &posted).await
}

/// `POST /equipe/admin/autoatendimento/{id}`: saves the terminal or takes it away.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    write(&state, &headers, Some(id), &posted).await
}

/// The answer to a change of a terminal somebody took away.
fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

async fn write(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<i64>,
    posted: &Posted,
) -> Response {
    let (session, port) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(read) = library(state, &port).await else {
        return unavailable();
    };
    let kept = id.and_then(|id| read.terminals.iter().find(|one| one.id.0 == id));
    if id.is_some() && kept.is_none() {
        return gone();
    }
    let (command, typed) = match (posted.acao.as_str(), kept) {
        ("retirar", Some(kept)) => (
            TerminalCommand::Remove {
                id: kept.id,
                row_version: posted.row_version,
                name: kept.entry.name.clone(),
                staff: kept.entry.staff,
            },
            None,
        ),
        ("salvar", kept) => {
            let Some(entry) = posted.entry() else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let command = match kept {
                None => TerminalCommand::Add(entry.clone()),
                Some(kept) => TerminalCommand::Change {
                    id: kept.id,
                    row_version: posted.row_version,
                    entry: entry.clone(),
                },
            };
            (command, Some(entry))
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let terminals = Arc::clone(&port.terminals);
    let changed =
        tokio::task::spawn_blocking(move || terminals.change_terminals(Some(actor), command)).await;
    match changed {
        Ok(Ok(_)) => {
            let done = if typed.is_some() { "salvo" } else { "retirado" };
            Redirect::to(&format!("{LIST}?feito={done}")).into_response()
        }
        Ok(Err(TerminalError::Refused(TerminalRefusal::Gone))) => gone(),
        Ok(Err(TerminalError::Refused(refusal))) => {
            // What was typed stays, over the version kept now: saving again is a decision.
            let conflict = refusal == TerminalRefusal::Stale;
            let refused = Some(refused_text(&state.inner.i18n, &refusal));
            let Ok(now) = library(state, &port).await else {
                return unavailable();
            };
            let kept = id.and_then(|id| now.terminals.iter().find(|one| one.id.0 == id));
            form(state, &session, &now, kept, (typed, refused, conflict))
        }
        Ok(Err(TerminalError::Denied)) => crate::refusal::lacks(&[Permission::SelfCheckTerminals]),
        _ => unavailable(),
    }
}

/// Why a change was refused, and the field to correct (item 40).
fn refused_text(t: &I18n, refusal: &TerminalRefusal) -> Refused {
    let limited = |key: &str, limit: usize| {
        t.get_numbers(key, &[("limit", u64::try_from(limit).unwrap_or(u64::MAX))])
    };
    match refusal {
        TerminalRefusal::Name => (
            limited("terminals-error-name", MAX_TERMINAL_NAME),
            Some(TerminalField::Name),
        ),
        TerminalRefusal::NameTaken(name) => (
            t.get_with("terminals-error-name-taken", "name", name),
            Some(TerminalField::Name),
        ),
        TerminalRefusal::WriteoffType(typed) => (
            t.get_with("terminals-error-writeoff", "typed", typed),
            Some(TerminalField::WriteoffType),
        ),
        TerminalRefusal::UnknownAccount => (
            t.get("terminals-error-account"),
            Some(TerminalField::Account),
        ),
        TerminalRefusal::AccountTaken(name) => (
            t.get_with("terminals-error-account-taken", "name", name),
            Some(TerminalField::Account),
        ),
        TerminalRefusal::UnknownBranch => {
            (t.get("terminals-error-branch"), Some(TerminalField::Branch))
        }
        // The bins have a page of their own, which says why.
        TerminalRefusal::SortRule(_) => (t.get("terminal-bins-error-nothing"), None),
        TerminalRefusal::TooMany => (limited("terminals-error-many", MAX_TERMINALS), None),
        TerminalRefusal::Gone => (t.get("terminals-error-gone"), None),
        TerminalRefusal::Stale => (t.get("terminals-error-stale"), None),
    }
}
