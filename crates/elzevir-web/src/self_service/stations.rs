// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-service stations, under Administration (docs/specs/circulation/self-service.md,
//! items 2 to 5 and 16).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, RawForm, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::self_service::{
    CODE_CHARACTERS, CODE_LENGTH, CODE_MINUTES, LONGEST_IDLE, MAX_STATION_NAME, MAX_STATIONS,
    SHORTEST_IDLE, SelfService, Station, StationCommand, StationEntry, StationError, StationOutput,
    StationRefusal, StationSecret,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{
    I18n, StationBrowser, StationField, StationPage, StationRow, StationsPage, TerminalChoice,
};
use jiff::Timestamp;
use serde::Deserialize;

use super::unavailable;
use crate::patron_login::no_store;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/estacoes";

/// The addresses of these screens.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/estacoes", get(list))
        .route("/equipe/admin/estacoes/nova", get(new).post(add))
        .route(
            "/equipe/admin/estacoes/historico",
            get(crate::entity_trail::self_service),
        )
        .route("/equipe/admin/estacoes/{id}", get(show).post(change))
}

/// Whether the operator keeps the stations.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.self_service().is_some() && session.identity.can(Permission::SelfCheckTerminals)
}

/// The signed-in operator and the stations, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn SelfService>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(desk) = state.modules.self_service() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::SelfCheckTerminals) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::SelfCheckTerminals,
        ])));
    }
    Ok((session, Arc::clone(&desk.register)))
}

/// Something that could not be read; the page then answers 503.
struct Unread;

/// What the pages read: the stations and the branches, by name.
struct Library {
    stations: Vec<Station>,
    branches: Vec<(BranchId, String)>,
    categories: Vec<(PatronCategoryId, String)>,
}

async fn library(state: &AppState, register: &Arc<dyn SelfService>) -> Result<Library, Unread> {
    let (register, catalog) = (Arc::clone(register), Arc::clone(&state.inner.opac.catalog));
    let patrons = state.patrons.clone();
    let read = move || -> Result<Library, Unread> {
        let codes = catalog.codes().map_err(|_| Unread)?;
        let categories = match patrons {
            Some(patrons) => patrons.categories().map_err(|_| Unread)?,
            None => Vec::new(),
        };
        Ok(Library {
            categories: (categories.into_iter())
                .map(|category| (category.id, category.name))
                .collect(),
            stations: register.stations().map_err(|_| Unread)?,
            branches: (codes.branches.into_iter())
                .map(|branch| (branch.id, branch.name))
                .collect(),
        })
    };
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| Unread)?
}

/// Query string of the pages: what the last command did.
#[derive(Default, Deserialize)]
struct DoneQuery {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/estacoes`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DoneQuery>,
) -> Response {
    let (session, register) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(library) = library(&state, &register).await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let rows: Vec<_> = (library.stations.into_iter())
        .map(|station| StationRow {
            url: page_of(&station),
            does: t.get(match (station.entry.lends, station.entry.takes_back) {
                (true, true) => "stations-does-both",
                (true, false) => "stations-does-lend",
                _ => "stations-does-take-back",
            }),
            browser: browser_text(&state, &station),
            waits: station.entry.active && station.authorized.is_none(),
            last: station.last_used.map(|at| moment(&state, at)),
            branch: station.branch_name,
            name: station.entry.name,
        })
        .collect();
    let count = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    render(&StationsPage {
        t,
        csrf: &session.csrf,
        total: t.get_numbers("stations-total", &[("count", count)]),
        rows,
        notice: match query.feito.as_deref() {
            Some("salva") => Some((t.get("stations-saved"), false)),
            Some("retirada") => Some((t.get("stations-removed"), false)),
            Some("sumiu") => Some((t.get("stations-error-gone"), true)),
            _ => None,
        },
    })
    .into_response()
}

fn moment(state: &AppState, at: Timestamp) -> String {
    let zone = state.inner.config.time_zone.clone();
    crate::patrons::moment_text(&state.inner.i18n, at.to_zoned(zone).datetime())
}

/// Whether a browser is the station, in words (item 16).
fn browser_text(state: &AppState, station: &Station) -> String {
    let t = &state.inner.i18n;
    let now = crate::circulation::now(state).timestamp();
    let waiting = station.code_until.filter(|until| *until > now);
    match (station.entry.active, station.authorized, waiting) {
        (false, ..) => t.get("stations-off"),
        (true, Some(since), _) => t.get_with("stations-authorized", "when", &moment(state, since)),
        (true, None, Some(until)) => t.get_with("stations-waiting", "when", &moment(state, until)),
        (true, None, None) => t.get("stations-no-browser"),
    }
}

/// The page of a station.
fn page_of(station: &Station) -> String {
    format!("{LIST}/{}", station.id.0)
}

/// The posted form. "Take away" and the buttons of the browser post no field but the version.
#[derive(Default, Deserialize)]
struct Posted {
    csrf: String,
    /// The button: `salvar`, `retirar`, `codigo` or `desautorizar`.
    #[serde(default)]
    acao: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    filial: i64,
    #[serde(default)]
    empresta: Option<String>,
    #[serde(default)]
    recebe: Option<String>,
    /// How the patron identifies: `senha` or `cartao`.
    #[serde(default)]
    identifica: String,
    #[serde(default)]
    mostra: Option<String>,
    #[serde(default)]
    reservas: Option<String>,
    /// Renews for who owes.
    #[serde(default)]
    devendo: Option<String>,
    #[serde(skip)]
    several: Vec<PatronCategoryId>,
    #[serde(default)]
    segundos: String,
    #[serde(default)]
    ligada: Option<String>,
}

impl Posted {
    /// What the form says; `None` when a list has a value the page never offers.
    fn entry(&self) -> Option<StationEntry> {
        Some(StationEntry {
            name: self.nome.trim().to_owned(),
            branch: BranchId(self.filial),
            lends: self.empresta.is_some(),
            takes_back: self.recebe.is_some(),
            card_alone: match self.identifica.as_str() {
                "cartao" => true,
                "senha" => false,
                _ => return None,
            },
            shows_loans: self.mostra.is_some(),
            shows_holds: self.reservas.is_some(),
            renews_owing: self.devendo.is_some(),
            several: self.several.clone(),
            // What is no number is out of bounds, and is said so.
            idle_seconds: self.segundos.trim().parse().unwrap_or(0),
            active: self.ligada.is_some(),
        })
    }
}

/// The posted form, with the categories ticked in it, which come several under one name.
fn posted(body: &[u8]) -> Option<Posted> {
    let mut posted: Posted = serde_urlencoded::from_bytes(body).ok()?;
    let pairs: Vec<(String, String)> = serde_urlencoded::from_bytes(body).ok()?;
    posted.several = (pairs.iter())
        .filter(|(name, _)| name == "varios")
        .map(|(_, value)| value.parse().map(PatronCategoryId))
        .collect::<Result<_, _>>()
        .ok()?;
    Some(posted)
}

/// Why a change was refused, and the field to correct.
type Refused = (String, Option<StationField>);

/// What the form shows besides what is kept.
#[derive(Default)]
struct Shown {
    typed: Option<StationEntry>,
    refused: Option<Refused>,
    conflict: bool,
    /// A code just given.
    code: Option<String>,
    /// What was just done.
    notice: Option<String>,
}

/// The form over `kept`, holding what was typed when the person changed it.
fn form(
    state: &AppState,
    session: &ActiveSession,
    library: &Library,
    kept: Option<&Station>,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let typed = shown.typed;
    let unsaved =
        (typed.as_ref()).is_some_and(|typed| kept.is_none_or(|kept| kept.entry != *typed));
    let entry = typed
        .or_else(|| kept.map(|kept| kept.entry.clone()))
        .unwrap_or_else(|| StationEntry::new(BranchId(0)));
    let branches = (library.branches.iter())
        .map(|(id, name)| TerminalChoice {
            value: id.0,
            label: name.clone(),
            chosen: *id == entry.branch || kept.is_none() && library.branches.len() == 1,
        })
        .collect();
    let status = if shown.refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let page = render(&StationPage {
        t,
        csrf: &session.csrf,
        heading: match kept {
            Some(kept) => t.get_with("stations-one", "name", &kept.entry.name),
            None => t.get("stations-new"),
        },
        action: kept.map_or_else(|| format!("{LIST}/nova"), page_of),
        row_version: kept.map(|kept| kept.row_version),
        name: entry.name,
        branches,
        lends: entry.lends,
        takes_back: entry.takes_back,
        card_alone: entry.card_alone,
        shows_loans: entry.shows_loans,
        shows_holds: entry.shows_holds,
        renews_owing: entry.renews_owing,
        several: (library.categories.iter())
            .map(|(id, name)| TerminalChoice {
                value: id.0,
                label: name.clone(),
                chosen: entry.several.contains(id),
            })
            .collect(),
        idle_seconds: entry.idle_seconds,
        shortest: SHORTEST_IDLE,
        longest: LONGEST_IDLE,
        active: entry.active,
        browser: kept.map(|kept| StationBrowser {
            now: browser_text(state, kept),
            authorized: kept.authorized.is_some(),
            code: shown.code,
            minutes: t.get_numbers(
                "stations-code-hint",
                &[("minutes", u64::try_from(CODE_MINUTES).unwrap_or(0))],
            ),
        }),
        unsaved,
        refused: shown.refused,
        conflict: shown.conflict,
        notice: shown.notice,
    });
    // A code shows once.
    no_store((status, page).into_response())
}

/// `GET /equipe/admin/estacoes/nova`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, register) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match library(&state, &register).await {
        Ok(library) => form(&state, &session, &library, None, Shown::default()),
        Err(Unread) => unavailable(),
    }
}

/// `GET /equipe/admin/estacoes/{id}`.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<DoneQuery>,
) -> Response {
    let (session, register) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(library) = library(&state, &register).await else {
        return unavailable();
    };
    let notice = match query.feito.as_deref() {
        Some("incluida") => Some(state.inner.i18n.get("stations-added")),
        Some("desautorizada") => Some(state.inner.i18n.get("stations-revoked")),
        _ => None,
    };
    let shown = Shown {
        notice,
        ..Shown::default()
    };
    match library.stations.iter().find(|one| one.id.0 == id) {
        Some(kept) => form(&state, &session, &library, Some(kept), shown),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `POST /equipe/admin/estacoes/nova`.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawForm(body): RawForm,
) -> Response {
    match posted(&body) {
        Some(posted) => write(&state, &headers, None, &posted).await,
        None => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// `POST /equipe/admin/estacoes/{id}`: saves the station, takes it away, gives it a code or
/// takes its browser away.
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    RawForm(body): RawForm,
) -> Response {
    match posted(&body) {
        Some(posted) => write(&state, &headers, Some(id), &posted).await,
        None => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// The answer to a change of a station somebody took away.
fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

/// What the buttons ask for: the command, with what was typed or the code to show.
struct Asked {
    command: StationCommand,
    typed: Option<StationEntry>,
    code: Option<String>,
}

fn asked(posted: &Posted, kept: Option<&Station>) -> Result<Asked, StatusCode> {
    let plain = |command| Asked {
        command,
        typed: None,
        code: None,
    };
    let name = kept.map_or_else(String::new, |kept| kept.entry.name.clone());
    Ok(match (posted.acao.as_str(), kept.map(|kept| kept.id)) {
        ("retirar", Some(id)) => plain(StationCommand::Remove {
            id,
            row_version: posted.row_version,
            name,
        }),
        ("desautorizar", Some(id)) => plain(StationCommand::Revoke { id, name }),
        ("codigo", Some(id)) => {
            let code = new_code().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let command = StationCommand::GiveCode {
                id,
                name,
                code: Some(StationSecret::of_code(&code)),
            };
            Asked {
                command,
                typed: None,
                code: Some(code),
            }
        }
        ("salvar", id) => {
            let entry = posted.entry().ok_or(StatusCode::BAD_REQUEST)?;
            let command = match id {
                None => StationCommand::Add(entry.clone()),
                Some(id) => StationCommand::Change {
                    id,
                    row_version: posted.row_version,
                    entry: entry.clone(),
                },
            };
            Asked {
                command,
                typed: Some(entry),
                code: None,
            }
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    })
}

/// A code nobody can guess, in two groups of four.
fn new_code() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; CODE_LENGTH];
    getrandom::fill(&mut bytes)?;
    let mut code = String::with_capacity(CODE_LENGTH + 1);
    for (place, byte) in bytes.into_iter().enumerate() {
        if place == CODE_LENGTH / 2 {
            code.push('-');
        }
        // 256 is a multiple of the 32 characters: each is as likely as the others.
        let at = usize::from(byte) % CODE_CHARACTERS.len();
        code.push(char::from(CODE_CHARACTERS.get(at).copied().unwrap_or(b'2')));
    }
    Ok(code)
}

async fn write(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<i64>,
    posted: &Posted,
) -> Response {
    let (session, register) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(read) = library(state, &register).await else {
        return unavailable();
    };
    let kept = id.and_then(|id| read.stations.iter().find(|one| one.id.0 == id));
    if id.is_some() && kept.is_none() {
        return gone();
    }
    let asked = match asked(posted, kept) {
        Ok(asked) => asked,
        Err(status) => return status.into_response(),
    };
    let revokes = matches!(asked.command, StationCommand::Revoke { .. });
    let (actor, port, command) = (session.identity.id, Arc::clone(&register), asked.command);
    let changed =
        tokio::task::spawn_blocking(move || port.change_stations(Some(actor), command)).await;
    let mut shown = Shown {
        typed: asked.typed,
        code: asked.code,
        ..Shown::default()
    };
    match changed {
        Ok(Ok(StationOutput::Saved { id: saved, .. })) if id.is_none() => {
            // The next step is its code.
            return Redirect::to(&format!("{LIST}/{}?feito=incluida", saved.0)).into_response();
        }
        Ok(Ok(StationOutput::Saved { .. })) => {
            return Redirect::to(&format!("{LIST}?feito=salva")).into_response();
        }
        Ok(Ok(_)) if shown.code.is_some() => {}
        Ok(Ok(_)) if revokes => {
            let page = kept.map_or_else(|| LIST.to_owned(), page_of);
            return Redirect::to(&format!("{page}?feito=desautorizada")).into_response();
        }
        Ok(Ok(_)) => return Redirect::to(&format!("{LIST}?feito=retirada")).into_response(),
        Ok(Err(StationError::Refused(StationRefusal::Gone))) => return gone(),
        Ok(Err(StationError::Refused(refusal))) => {
            // What was typed stays, over the version kept now: saving again is a decision.
            shown.code = None;
            shown.conflict = refusal == StationRefusal::Stale;
            shown.refused = Some(refused_text(&state.inner.i18n, &refusal));
        }
        Ok(Err(StationError::Denied)) => {
            return crate::refusal::lacks(&[Permission::SelfCheckTerminals]);
        }
        _ => return unavailable(),
    }
    let Ok(now) = library(state, &register).await else {
        return unavailable();
    };
    let kept = id.and_then(|id| now.stations.iter().find(|one| one.id.0 == id));
    form(state, &session, &now, kept, shown)
}

/// Why a change was refused, and the field to correct.
fn refused_text(t: &I18n, refusal: &StationRefusal) -> Refused {
    let limited = |key: &str, limit: usize| {
        t.get_numbers(key, &[("limit", u64::try_from(limit).unwrap_or(u64::MAX))])
    };
    match refusal {
        StationRefusal::Name => (
            limited("stations-error-name", MAX_STATION_NAME),
            Some(StationField::Name),
        ),
        StationRefusal::NameTaken(name) => (
            t.get_with("stations-error-name-taken", "name", name),
            Some(StationField::Name),
        ),
        StationRefusal::Idle => (
            t.get_numbers(
                "stations-error-idle",
                &[
                    ("from", u64::from(SHORTEST_IDLE)),
                    ("to", u64::from(LONGEST_IDLE)),
                ],
            ),
            Some(StationField::Idle),
        ),
        StationRefusal::DoesNothing => (t.get("stations-error-nothing"), Some(StationField::Does)),
        StationRefusal::UnknownBranch => {
            (t.get("stations-error-branch"), Some(StationField::Branch))
        }
        StationRefusal::UnknownCategory => (t.get("stations-error-category"), None),
        StationRefusal::TooMany => (limited("stations-error-many", MAX_STATIONS), None),
        // The last two are of the station's own screens.
        StationRefusal::Gone | StationRefusal::WrongCode | StationRefusal::NotHere => {
            (t.get("stations-error-gone"), None)
        }
        StationRefusal::Stale => (t.get("stations-error-stale"), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_eight_of_the_characters_in_two_groups() -> Result<(), getrandom::Error> {
        let code = new_code()?;
        assert_eq!(code.chars().filter(|one| *one != '-').count(), CODE_LENGTH);
        assert!(
            code.bytes()
                .all(|one| one == b'-' || CODE_CHARACTERS.contains(&one)),
            "{code}"
        );
        assert_ne!(code, new_code()?);
        Ok(())
    }
}
