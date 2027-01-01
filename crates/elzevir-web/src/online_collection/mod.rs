// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/acervo-online`: what the library subscribes to and does not keep
//! (docs/specs/acquisitions/electronic-resources.md).

use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::online_collection::{OnlineCollection, OnlineCommand, OnlineError};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{I18n, Notice, OnlineHomePage, OnlineRow, OnlineSaid};
use jiff::civil::Date;
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod agreements;
mod audience;
mod costs;
mod forms;
mod packages;
mod platforms;
pub(crate) mod title_words;
mod titles;
mod usage;
mod usage_words;
mod words;

/// The agreements.
pub(crate) const AGREEMENTS: &str = "/equipe/acervo-online/acordos";
/// The platforms.
pub(crate) const PLATFORMS: &str = "/equipe/acervo-online/plataformas";
/// The packages.
pub(crate) const PACKAGES: &str = "/equipe/acervo-online/pacotes";

/// Any of these opens the home.
const ANY: [Permission; 3] = [
    Permission::OnlineCollectionView,
    Permission::OnlineAgreements,
    Permission::OnlinePackages,
];
/// Either of these shows the platforms and the packages (item 3).
const SEES: [Permission; 2] = [Permission::OnlineCollectionView, Permission::OnlinePackages];

/// The addresses of the online collection.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo-online", get(home))
        .route("/equipe/acervo-online/acordos", get(agreements::all))
        .route(
            "/equipe/acervo-online/acordos/novo",
            get(agreements::new).post(agreements::add),
        )
        .route(
            "/equipe/acervo-online/acordos/{agreement}",
            get(agreements::show).post(agreements::change),
        )
        .route(
            "/equipe/acervo-online/acordos/{agreement}/historico",
            get(agreements::history),
        )
        .route("/equipe/acervo-online/plataformas", get(platforms::all))
        .route(
            "/equipe/acervo-online/plataformas/nova",
            get(platforms::new).post(platforms::add),
        )
        .route(
            "/equipe/acervo-online/plataformas/{platform}",
            get(platforms::show).post(platforms::change),
        )
        .route(
            "/equipe/acervo-online/plataformas/{platform}/historico",
            get(platforms::history),
        )
        .route(
            "/equipe/acervo-online/plataformas/{platform}/uso",
            get(usage::all),
        )
        .route(
            "/equipe/acervo-online/plataformas/{platform}/uso/arquivo",
            get(usage::file)
                .post(usage::upload)
                .layer(DefaultBodyLimit::max(titles::MAX_FORM)),
        )
        .route(
            "/equipe/acervo-online/plataformas/{platform}/uso/arquivo/{load}",
            post(usage::use_file),
        )
        .route("/equipe/acervo-online/uso/{title}", get(usage::show))
        .route("/equipe/acervo-online/pacotes", get(packages::all))
        .route(
            "/equipe/acervo-online/pacotes/novo",
            get(packages::new).post(packages::add),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}",
            get(packages::show).post(packages::change),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}/historico",
            get(packages::history),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}/custo",
            get(costs::show).post(costs::change),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}/titulos",
            get(titles::all).post(titles::look_again),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}/titulos/arquivo",
            get(titles::file)
                .post(titles::upload)
                .layer(DefaultBodyLimit::max(titles::MAX_FORM)),
        )
        .route(
            "/equipe/acervo-online/pacotes/{package}/titulos/arquivo/{list}",
            post(titles::use_file),
        )
        .route(
            "/equipe/acervo-online/titulos/{title}",
            get(titles::show).post(titles::tie),
        )
}

type Port = Arc<dyn OnlineCollection>;

/// Whether the module is on and the session has one of `needed`: no menu shows what is off.
fn opens(state: &AppState, session: &ActiveSession, needed: &[Permission]) -> bool {
    state.modules.online_collection().is_some()
        && needed.iter().any(|one| session.identity.can(*one))
}

/// Whether the session may open the home.
pub(crate) fn opens_home(state: &AppState, session: &ActiveSession) -> bool {
    opens(state, session, &ANY)
}

/// Whether the session may change the platforms and the packages.
pub(crate) fn keeps_packages(state: &AppState, session: &ActiveSession) -> bool {
    opens(state, session, &[Permission::OnlinePackages])
}

/// Whether the session may see and change the agreements.
pub(crate) fn sees_agreements(state: &AppState, session: &ActiveSession) -> bool {
    opens(state, session, &[Permission::OnlineAgreements])
}

/// Whether the session may see the platforms and the packages.
pub(crate) fn sees_packages(state: &AppState, session: &ActiveSession) -> bool {
    opens(state, session, &SEES)
}

/// Whether the session may see what the packages cost.
pub(crate) fn sees_costs(state: &AppState, session: &ActiveSession) -> bool {
    opens(state, session, &SEES) && costs::sees(state, session)
}

/// The session and the port, for who has one of `needed`; else the answer to who has none.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.online_collection().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if needed.iter().any(|one| session.identity.can(*one)) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(needed)))
    }
}

/// The page of an agreement.
pub(crate) fn agreement_page(id: AgreementId) -> String {
    agreements::address(id)
}

/// The session of who may open the agreement `id`, with the agreement's name; else the answer.
pub(crate) async fn opened_agreement(
    state: &AppState,
    headers: &HeaderMap,
    id: AgreementId,
) -> Result<(ActiveSession, String), Box<Response>> {
    let (session, port) = opened(state, headers, &[Permission::OnlineAgreements])?;
    let kept = found(with(&port, move |port| port.agreement(id)).await)?;
    Ok((session, kept.details.name))
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn OnlineCollection) -> Result<T, OnlineError> + Send + 'static,
) -> Result<T, OnlineError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(OnlineError::Unavailable(error.to_string())))
}

/// What was read, or the answer when it is not there or could not be read.
fn found<T>(read: Result<Option<T>, OnlineError>) -> Result<T, Box<Response>> {
    match read {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error, &ANY))),
    }
}

/// The answer to what the person did not get wrong.
fn failed(error: &OnlineError, needed: &[Permission]) -> Response {
    match error {
        OnlineError::Denied => crate::refusal::lacks(needed),
        OnlineError::Refused(_) | OnlineError::Busy | OnlineError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Today at the library, and how many days before a date it chose to be warned (item 13).
fn now(state: &AppState) -> (Date, u16) {
    let today = crate::circulation::now(state).date();
    let days = state.technical().online_notice_days().value;
    (today, u16::try_from(days).unwrap_or(u16::MAX))
}

/// What the last operation left for `page`.
fn notice(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Lets the search hear, after the answer, of the records that turned with what was just
/// changed (item 41). What it cannot be told now it hears from the next hourly round.
fn follow(state: &AppState) {
    let Some(port) = state.modules.online_collection().cloned() else {
        return;
    };
    let today = now(state).0;
    drop(tokio::task::spawn_blocking(move || {
        port.follow_access(today)
    }));
}

/// Leaves `said` for the page at `address` and goes there. When it was done, the search hears
/// of what it changed.
fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Notice,
) -> Response {
    if !said.refused {
        follow(state);
    }
    let kept = Kept::Notices(vec![said]);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    after_post::see_other(state, (headers, session), (address, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

/// What the address of a list asks for.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Asked {
    q: String,
    estado: String,
    plataforma: String,
    conteudo: String,
    acordo: String,
    relatorio: String,
    uso: String,
    pagina: Option<usize>,
}

impl Asked {
    fn words(&self) -> String {
        self.q.trim().chars().take(200).collect()
    }

    fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }

    fn offset(&self) -> usize {
        (self.page() - 1).saturating_mul(elzevir_app::online_collection::PAGE_SIZE)
    }

    /// The pages before and after this one of `total` lines of the list at `url`.
    fn around(&self, url: &str, total: usize) -> (Option<String>, Option<String>) {
        let at = |page: usize| {
            let mut address = format!("{url}?pagina={page}");
            for (name, value) in [
                ("q", &self.q),
                ("estado", &self.estado),
                ("plataforma", &self.plataforma),
                ("conteudo", &self.conteudo),
                ("acordo", &self.acordo),
                ("relatorio", &self.relatorio),
                ("uso", &self.uso),
            ] {
                if !value.is_empty() {
                    let value = elzevir_web_templates::url_encode(value);
                    address.extend(["&", name, "=", &value]);
                }
            }
            address
        };
        let page = self.page();
        let more = page.saturating_mul(elzevir_app::online_collection::PAGE_SIZE) < total;
        ((page > 1).then(|| at(page - 1)), more.then(|| at(page + 1)))
    }
}

/// The way back to the home.
fn to_home(t: &I18n) -> OnlineSaid {
    OnlineSaid {
        href: Some("/equipe/acervo-online".to_owned()),
        text: t.get("online-title"),
    }
}

fn counted(t: &I18n, key: &str, count: usize) -> String {
    t.get_numbers(key, &[("count", u64::try_from(count).unwrap_or(u64::MAX))])
}

/// `GET /equipe/acervo-online`.
async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, port) = match opened(&state, &headers, &ANY) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (today, notice_days) = now(&state);
    let sees = sees_agreements(&state, &session);
    let read = with(&port, move |port| {
        let warned = sees.then(|| port.warned(today, notice_days)).transpose()?;
        Ok((port.counts()?, warned))
    });
    let (counts, warned) = match read.await {
        Ok(read) => read,
        Err(error) => return failed(&error, &ANY),
    };
    let t = &state.inner.i18n;
    let mut ways = Vec::new();
    if sees {
        ways.push((AGREEMENTS, "online-ways-agreements", counts.agreements));
    }
    if sees_packages(&state, &session) {
        ways.push((PACKAGES, "online-ways-packages", counts.packages));
        ways.push((PLATFORMS, "online-ways-platforms", counts.platforms));
    }
    render(&OnlineHomePage {
        t,
        warned: warned.map(|warned| {
            warned
                .into_iter()
                .map(|one| OnlineRow {
                    href: format!("{AGREEMENTS}/{}", one.id.0),
                    name: one.name,
                    cells: vec![
                        one.vendor.unwrap_or_default(),
                        words::warning(t, one.warning),
                    ],
                })
                .collect()
        }),
        ways: ways
            .into_iter()
            .map(|(address, key, count)| OnlineSaid {
                href: Some(address.to_owned()),
                text: t.get_numbers(key, &[("count", count)]),
            })
            .collect(),
    })
}

/// What a command did, for the History.
pub(crate) fn logged(t: &I18n, command: &OnlineCommand) -> String {
    words::logged(t, command)
}
