// SPDX-License-Identifier: GPL-3.0-or-later
//! A visitor's own searches (docs/specs/opac/own-searches.md): the page the browser fills
//! with them, and the library's choice of offering it, a form of its own on the page of
//! what the public sees. The server has only the searches of a patron who asked to keep them
//! on the account (section 1a).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::kept_searches::{
    KEPT_DAYS, KeptSearch, KeptSearchCommand, KeptSearches, MOST_KEPT,
};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    AccountSearch, OnAccount, OnOrderView, OpacOwnSearches, SearchKeeping,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page and the form of its choice.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/my-searches", get(page))
        .route("/my-searches/account", post(choose))
        .route("/my-searches/forget", post(forget))
        .route("/my-searches/keep", post(keep))
        .route("/equipe/admin/visibilidade/minhas-buscas", post(change))
}

impl AppState {
    /// Offers visitors their own searches while the library has them. Call it after the
    /// catalog settings are connected.
    #[must_use]
    pub fn with_own_searches(self) -> Self {
        // A choice that cannot be read offers nothing until the next change.
        let shown = self
            .catalog_settings
            .as_ref()
            .and_then(|store| store.catalog_settings().ok())
            .is_some_and(|settings| settings.own_searches);
        self.inner.i18n.set_own_searches(shown);
        self
    }

    /// Connects the searches that patrons keep on their accounts.
    #[must_use]
    pub fn with_kept_searches(mut self, kept: Arc<dyn KeptSearches>) -> Self {
        self.consents.searches = Some(kept);
        self
    }
}

/// What the last form did, as the address of the page says it.
#[derive(Deserialize)]
pub(crate) struct Said {
    #[serde(default)]
    done: String,
}

/// `GET /my-searches` (items 5 and 12); 404 while the library does not offer it, except for a
/// patron whose account still keeps some (item 13).
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(said): Query<Said>,
) -> Response {
    let t = &state.inner.i18n;
    let offered = t.own_searches();
    let Some((session, store)) =
        current_patron(&state, &headers).zip(state.consents.searches.clone())
    else {
        return if offered {
            render(&OpacOwnSearches { t, account: None })
        } else {
            StatusCode::NOT_FOUND.into_response()
        };
    };
    let patron = session.identity.id;
    let Ok(Ok(kept)) = tokio::task::spawn_blocking(move || store.kept(patron)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if !offered && kept.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let found = |total: usize| t.get_numbers("opac-results-count", &[("count", number(total))]);
    let kept = kept.map(|searches| {
        let line = |search: KeptSearch| AccountSearch {
            found: found(search.found),
            address: search.address,
            said: search.said,
        };
        searches.into_iter().map(line).collect()
    });
    let account = OnAccount {
        csrf: session.csrf,
        kept,
        offered,
        how_long: t.get_numbers(
            "kept-searches-how-long",
            &[("days", u64::from(KEPT_DAYS)), ("most", number(MOST_KEPT))],
        ),
        done: match said.done.as_str() {
            "keep" => Some("kept-searches-started"),
            "stop" => Some("kept-searches-stopped"),
            "forget" => Some("kept-searches-forgotten"),
            _ => None,
        },
    };
    no_store(render(&OpacOwnSearches {
        t,
        account: Some(account),
    }))
}

/// Where the browser keeps the search of a page of results: with the account of a signed-in
/// patron who asked for it, or in the tab (items 2 and 10).
pub(crate) async fn keeping(state: &AppState, headers: &HeaderMap) -> SearchKeeping {
    if !state.inner.i18n.own_searches() {
        return SearchKeeping::InTheTab;
    }
    let Some((session, store)) =
        current_patron(state, headers).zip(state.consents.searches.clone())
    else {
        return SearchKeeping::InTheTab;
    };
    let patron = session.identity.id;
    match tokio::task::spawn_blocking(move || store.keeps(patron)).await {
        Ok(Ok(true)) => SearchKeeping::OnTheAccount(session.csrf),
        // A choice that cannot be read keeps nothing on the account.
        _ => SearchKeeping::InTheTab,
    }
}

/// The search the browser shows, as it sends it to the account.
#[derive(Deserialize)]
pub(crate) struct KeepFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    said: String,
    #[serde(default)]
    found: usize,
}

/// `POST /my-searches/keep` (item 10): the browser says which search it shows. A page fetched
/// ahead and never shown is no search, so the page itself keeps nothing.
async fn keep(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<KeepFields>,
) -> Response {
    let Some(store) = state.consents.searches.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let session = current_patron(&state, &headers);
    let Some(session) = session.filter(|session| tokens_match(&session.csrf, &fields.csrf)) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if !state.inner.i18n.own_searches() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(search) = KeptSearch::new(&fields.address, &fields.said, fields.found) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let (patron, at) = (session.identity.id, Timestamp::now());
    let command = KeptSearchCommand::Add { patron, search, at };
    match tokio::task::spawn_blocking(move || store.change(command)).await {
        Ok(Ok(_)) => StatusCode::NO_CONTENT.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The fields of the form that starts or stops keeping the searches.
#[derive(Deserialize)]
pub(crate) struct ChooseFields {
    #[serde(default)]
    csrf: String,
    /// `yes` or `no`.
    #[serde(default)]
    keep: String,
}

/// `POST /my-searches/account` (items 9 and 13).
async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ChooseFields>,
) -> Response {
    let (keeps, done) = match fields.keep.as_str() {
        // What the library does not offer is not started.
        "yes" if state.inner.i18n.own_searches() => (true, "keep"),
        "no" => (false, "stop"),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let at = Timestamp::now();
    let command = |patron| KeptSearchCommand::Choose { patron, keeps, at };
    run(&state, &headers, &fields.csrf, command, done).await
}

/// The fields of the form that forgets.
#[derive(Deserialize)]
pub(crate) struct ForgetFields {
    #[serde(default)]
    csrf: String,
    /// The address of the search; none for every one.
    address: Option<String>,
}

/// `POST /my-searches/forget`: one search of the account, or all (item 12).
async fn forget(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ForgetFields>,
) -> Response {
    let address = fields.address;
    let command = |patron| KeptSearchCommand::Forget { patron, address };
    run(&state, &headers, &fields.csrf, command, "forget").await
}

/// Runs what the signed-in patron asked and goes back to the page.
async fn run(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    command: impl FnOnce(PatronId) -> KeptSearchCommand,
    done: &str,
) -> Response {
    let Some(store) = state.consents.searches.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(state, headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = command(session.identity.id);
    match tokio::task::spawn_blocking(move || store.change(command)).await {
        Ok(Ok(Ok(()))) => Redirect::to(&format!("/my-searches?done={done}")).into_response(),
        Ok(Ok(Err(_))) => no_store(crate::opac::not_found(state)),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(super) fn view(state: &AppState) -> Option<OnOrderView> {
    let store = state.catalog_settings.as_ref()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(OnOrderView {
        row_version: settings.row_version,
        on: settings.own_searches,
        titles: t.get("own-searches-hint"),
        last: last_choice(&changes, CatalogChoiceKey::OwnSearches)
            .map(|last| crate::bin_period::last_text(t, &last)),
    })
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// `sim` or `nao`.
    #[serde(default)]
    mostra: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/minhas-buscas`: saves the choice, or undoes its last change
/// (item 1).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match (fields.acao.as_str(), fields.mostra.as_str()) {
            ("salvar", "sim") => CatalogChoice::OwnSearches(true),
            ("salvar", "nao") => CatalogChoice::OwnSearches(false),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::OwnSearches) {
                    Some(last) => last.before,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        let shown = matches!(choice, CatalogChoice::OwnSearches(true));
        store.change(actor, command).map(|()| Some(shown))
    })
    .await;
    match saved {
        Ok(Ok(Some(shown))) => {
            state.inner.i18n.set_own_searches(shown);
            Redirect::to(&format!("{}?feito=minhas-buscas", super::PAGE)).into_response()
        }
        Ok(Ok(None)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            super::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
