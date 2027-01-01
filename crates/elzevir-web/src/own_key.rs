// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a person's own AI key (docs/specs/interface/assistant.md, item 2.11).
//! Everything here is of whoever is signed in: no address, field or answer names
//! another person.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Extension, Form, Router,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use elzevir_app::{
    ai_center::{AiCenterError, AiConnection, AiFunction, AiRefusal},
    ai_control::{AiControl, AiControlError, KeyShown},
    assistant::host::AssistantHost,
    own_ai_key::OwnAiView,
    staff::Permission,
};
use elzevir_web_templates::{AiTestShown, StaffOwnKey};
use serde::Deserialize;

use crate::{
    AppState,
    ai_center::{Typed, blocking, key_text, listing_text, model_test, presets, private, refusal},
    content_history::saved_text,
    render,
    security::tokens_match,
    session::ActiveSession,
    staff::current_session,
};

pub(crate) const PAGE: &str = "/equipe/ia/minha-chave";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/ia/minha-chave", get(page).post(connect))
        .route("/equipe/ia/minha-chave/modelo", post(model))
        .route("/equipe/ia/minha-chave/remover", post(remove))
}

/// Whether the page is among the screens of this person. It is there also while the
/// library does not accept such keys, to say so and to let one saved before be erased.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.ai_center.is_some() && session.identity.can(Permission::Assistant)
}

type Opened = (ActiveSession, Arc<dyn AiControl>);

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    let center = state
        .ai_center
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    Ok((session, center))
}

fn open_form(state: &AppState, headers: &HeaderMap, csrf: &str) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if !tokens_match(&opened.0.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(opened)
}

fn done(what: &str) -> Response {
    Redirect::to(&format!("{PAGE}?feito={what}")).into_response()
}

#[derive(Deserialize)]
struct Done {
    feito: Option<String>,
}

async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = match done.feito.as_deref() {
        Some("provedor") => Some("ai-center-provider-saved"),
        Some("testado") => Some("own-key-tested"),
        Some("removida") => Some("own-key-removed"),
        _ => None,
    };
    let notice = notice.map(|key| state.inner.i18n.get(key));
    show(&state, &opened, notice, None).await
}

/// The page with what was refused, over what is saved now.
async fn refused(
    state: &AppState,
    opened: &Opened,
    error: &AiControlError,
    typed: Option<Typed>,
) -> Response {
    let t = &state.inner.i18n;
    let (status, message) = match error {
        AiControlError::Settings(AiCenterError::Denied) => {
            (StatusCode::FORBIDDEN, t.get("own-key-refused-denied"))
        }
        error => refusal(t, error),
    };
    let page = show(state, opened, None, Some((message, typed))).await;
    if page.status().is_success() {
        (status, page).into_response()
    } else {
        page
    }
}

/// Whose key answers this person, by its stable name, in a sentence, and what to do.
fn standing(
    state: &AppState,
    session: &ActiveSession,
    view: &OwnAiView,
) -> (&'static str, String, Option<String>) {
    let t = &state.inner.i18n;
    let saved = !matches!(view.key, KeyShown::None);
    let host = state.assistant.host(session.identity.id);
    let destination = host.as_deref().map(AssistantHost::destination);
    let (name, text) = match destination {
        Some(to) => {
            let (name, key) = if to.own_key {
                ("own", "own-key-state-own")
            } else {
                ("library", "own-key-state-library")
            };
            let to = [("provider", &*to.provider), ("model", &*to.model)];
            (name, t.get_texts(key, &to))
        }
        None => ("none", t.get("own-key-state-none")),
    };
    let next = if !view.offered {
        Some(if saved {
            "own-key-kept"
        } else {
            "own-key-not-offered"
        })
    } else if name != "own" {
        Some(if saved {
            "own-key-next-test"
        } else {
            "own-key-next-type"
        })
    } else {
        None
    };
    (name, text, next.map(|key| t.get(key)))
}

async fn show(
    state: &AppState,
    (session, center): &Opened,
    notice: Option<String>,
    refused: Option<(String, Option<Typed>)>,
) -> Response {
    let who = session.identity.id;
    let Ok(view) = blocking(center, move |center| center.own(who)).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let may = session.identity.can(Permission::Assistant);
    // Someone who lost the permission can still erase the key that is theirs.
    if !may && matches!(view.key, KeyShown::None) && notice.is_none() {
        return crate::refusal::lacks(&[Permission::Assistant]);
    }
    let t = &state.inner.i18n;
    let (refused, typed) = refused.unzip();
    let saved = || Typed::saved(view.own.settings.connection.as_ref());
    let typed = typed.flatten().unwrap_or_else(saved);
    let (name, text, next) = standing(state, session, &view);
    let model = view.own.settings.of(AiFunction::Conversation);
    let hint = match (&model.model, model.proven) {
        (None, _) => "ai-proof-no-model",
        (Some(_), None) => "ai-proof-tool-untested",
        (Some(_), Some(true)) => "ai-proof-tool",
        (Some(_), Some(false)) => "ai-proof-tool-failed",
    };
    render(&StaffOwnKey {
        t,
        csrf: &session.csrf,
        revision: view.own.settings.revision,
        notice,
        refused,
        state: name,
        state_text: text,
        state_next: next,
        offered: may && view.offered,
        key_text: key_text(state, &view.key),
        presets: presets(),
        picked: &typed.preset,
        name: &typed.name,
        address: &typed.address,
        protocol: &typed.protocol,
        listing: view.listing.as_ref().map(|one| listing_text(t, one)),
        ready: matches!(view.key, KeyShown::Saved { in_use: true, .. }),
        names: view
            .listing
            .as_ref()
            .and_then(|listing| listing.names.clone().ok())
            .unwrap_or_default(),
        model: model.model.clone().unwrap_or_default(),
        hint: t.get(hint),
        test: view.test.as_ref().map(|test| {
            let when = saved_text(t, &state.inner.config.time_zone, test.at);
            let mut models: Vec<_> = test.models.iter().map(|one| model_test(t, one)).collect();
            for model in &mut models {
                // The conversation sends no image, so that step says nothing here.
                model.steps.truncate(2);
            }
            AiTestShown {
                when: t.get_with("ai-center-test-heading", "when", &when),
                models,
            }
        }),
    })
}

#[derive(Deserialize)]
struct Provider {
    csrf: String,
    revision: i64,
    preset: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    protocol: String,
    #[serde(default)]
    key: String,
}

/// `POST /equipe/ia/minha-chave`: saves the provider and the key, then asks for the list
/// of models, which shows at once whether the key works.
async fn connect(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Form(form): Form<Provider>,
) -> Response {
    let opened = match open_form(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let key = Some(form.key).filter(|key| !key.trim().is_empty());
    if key.is_some() && !private(&state, &headers, peer.as_deref()) {
        let message = state.inner.i18n.get("ai-refused-open-connection");
        let page = show(&state, &opened, None, Some((message, None))).await;
        return (StatusCode::FORBIDDEN, page).into_response();
    }
    let typed = Typed {
        preset: form.preset,
        name: form.name,
        address: form.address.trim().to_owned(),
        protocol: form.protocol,
        whose: String::new(),
    };
    let Some(connection) = typed.connection() else {
        let none = AiCenterError::Refused(AiRefusal::NoProvider).into();
        return refused(&state, &opened, &none, Some(typed)).await;
    };
    let (session, center) = &opened;
    let who = session.identity.id;
    let saved = blocking(center, move |center| {
        center.connect_own(who, form.revision, connection, key.as_deref(), false)
    });
    if let Err(error) = saved.await {
        return refused(&state, &opened, &error, Some(typed)).await;
    }
    match center.list_own(who).await {
        Ok(()) => done("provedor"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

/// The first key of the AI Center when whoever types it says that it is theirs. It also
/// lets the others of the team use keys of their own, as the form says.
pub(crate) async fn first(
    session: &ActiveSession,
    center: &Arc<dyn AiControl>,
    connection: AiConnection,
    key: Option<String>,
) -> Result<Response, AiControlError> {
    let who = session.identity.id;
    blocking(center, move |center| {
        let revision = center.own(who)?.own.settings.revision;
        center.connect_own(who, revision, connection, key.as_deref(), true)
    })
    .await?;
    center.list_own(who).await?;
    Ok(done("provedor"))
}

#[derive(Deserialize)]
struct Chosen {
    csrf: String,
    revision: i64,
    model: String,
}

/// `POST /equipe/ia/minha-chave/modelo`: saves the model and tests it. Only a model that
/// passed answers.
async fn model(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Chosen>,
) -> Response {
    let opened = match open_form(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (session, center) = &opened;
    let who = session.identity.id;
    let model = form.model.trim().to_owned();
    if model.is_empty() {
        return refused(&state, &opened, &AiControlError::NoModel, None).await;
    }
    let saved = blocking(center, move |center| {
        let now = center.own(who)?.own.settings;
        // Testing the same model again is not a change.
        if now.revision == form.revision && now.conversation.model.as_ref() == Some(&model) {
            return Ok(());
        }
        center.choose_own(who, form.revision, model)
    });
    if let Err(error) = saved.await {
        return refused(&state, &opened, &error, None).await;
    }
    match center.test_own(who).await {
        Ok(()) => done("testado"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

#[derive(Deserialize)]
struct Removal {
    csrf: String,
    revision: i64,
    confirm: Option<String>,
}

/// `POST /equipe/ia/minha-chave/remover`: erases the key from the server.
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Removal>,
) -> Response {
    let opened = match open_form(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if form.confirm.as_deref() != Some("yes") {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let (session, center) = &opened;
    let who = session.identity.id;
    match blocking(center, move |center| center.remove_own(who, form.revision)).await {
        Ok(()) => done("removida"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}
