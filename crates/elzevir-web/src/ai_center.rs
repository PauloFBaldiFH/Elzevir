// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the AI Center (docs/specs/interface/assistant.md, section 2). It receives a
//! key and never writes one: what it shows comes from [`AiView`], which cannot carry it.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Extension, Form, Router,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::post,
};
use elzevir_app::{
    ai_center::{AiCenterError, AiChange, AiConnection, AiFunction, AiProtocol, AiRefusal, AiUse},
    ai_control::{
        AiCause, AiCheck, AiControl, AiControlError, AiFailure, AiListing, AiState, AiTest,
        AiTested, AiView, KeyShown,
    },
    ai_presets::{AiPreset, PRESETS},
    staff::Permission,
    staff_profiles::StaffMember,
};
use elzevir_web_templates::{
    AiAccepted, AiModelTest, AiPresetShown, AiStepShown, AiTestShown, AiUseShown, I18n,
    StaffAiCenter,
};
use serde::Deserialize;

use crate::{
    AppState, ai_settings, content_history::saved_text, own_key, render, security::tokens_match,
    session::ActiveSession, staff::current_session,
};

const PAGE: &str = "/equipe/admin/ia";

/// The functions, in the order the page shows them.
const FUNCTIONS: [AiFunction; 3] = [
    AiFunction::Conversation,
    AiFunction::Photos,
    AiFunction::Suggestions,
];

impl AppState {
    /// Offer the AI Center of the running server. Without it the page shows the profiles
    /// of `elzevir.toml`.
    #[must_use]
    pub fn with_ai_center(mut self, center: Arc<dyn AiControl>) -> Self {
        self.ai_center = Some(center);
        self
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/ia/provedor", post(connect))
        .route("/equipe/admin/ia/chave/remover", post(remove_key))
        .route("/equipe/admin/ia/modelos", post(models))
        .route("/equipe/admin/ia/funcoes", post(functions))
        .route("/equipe/admin/ia/desligar", post(turn_off))
        .route("/equipe/admin/ia/chaves-pessoais", post(own_keys))
        .route("/equipe/admin/ia/leitores", post(patrons))
}

type Opened = (ActiveSession, Arc<dyn AiControl>);

fn open(state: &AppState, headers: &HeaderMap, csrf: &str) -> Result<Opened, Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    if !session.identity.can(Permission::System) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::System])));
    }
    let center = state
        .ai_center
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    if !tokens_match(&session.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, center))
}

pub(crate) async fn blocking<T: Send + 'static>(
    center: &Arc<dyn AiControl>,
    work: impl FnOnce(&dyn AiControl) -> Result<T, AiControlError> + Send + 'static,
) -> Result<T, AiControlError> {
    let center = Arc::clone(center);
    tokio::task::spawn_blocking(move || work(center.as_ref()))
        .await
        .unwrap_or(Err(AiControlError::NotStarted))
}

/// What the person typed about a provider, given back when it is refused.
#[derive(Default)]
pub(crate) struct Typed {
    pub(crate) preset: String,
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) protocol: String,
    /// Whose key it is, when the form asked: `library` or `mine`.
    pub(crate) whose: String,
}

impl Typed {
    /// What the form shows for a provider that is saved.
    pub(crate) fn saved(connection: Option<&AiConnection>) -> Self {
        let Some(connection) = connection else {
            return Self::default();
        };
        match AiPreset::of(connection) {
            Some(preset) => Self {
                preset: preset.id.to_owned(),
                ..Self::default()
            },
            None => Self {
                preset: "other".to_owned(),
                name: connection.provider.clone(),
                address: connection.endpoint.clone(),
                protocol: connection.protocol.as_str().to_owned(),
                ..Self::default()
            },
        }
    }

    /// The provider picked, or the other one described.
    pub(crate) fn connection(&self) -> Option<AiConnection> {
        if let Some(preset) = AiPreset::named(&self.preset) {
            return Some(preset.connection());
        }
        let protocol = AiProtocol::from_name(&self.protocol).filter(|_| self.preset == "other")?;
        Some(AiConnection {
            provider: self.name.trim().to_owned(),
            protocol,
            endpoint: self.address.clone(),
        })
    }
}

/// The providers offered by name.
pub(crate) fn presets() -> Vec<AiPresetShown> {
    PRESETS
        .iter()
        .map(|preset| AiPresetShown {
            id: preset.id,
            name: preset.name,
            keys: preset.keys,
        })
        .collect()
}

/// The page, for `GET /equipe/admin/ia`.
pub(crate) async fn page(
    state: &AppState,
    session: &ActiveSession,
    center: &Arc<dyn AiControl>,
    done: Option<&str>,
) -> Response {
    let notice = match done {
        Some("provedor") => Some("ai-center-provider-saved"),
        Some("modelos") => Some("ai-center-models-saved"),
        Some("testado") => Some("ai-center-tested"),
        Some("funcoes") => Some("ai-center-functions-saved"),
        Some("ligada") => Some("ai-center-turned-on"),
        Some("desligada") => Some("ai-center-turned-off"),
        Some("removida") => Some("ai-center-key-removed"),
        Some("sem-funcoes") => Some("ai-center-no-functions"),
        Some("pessoais" | "leitores") => Some("ai-center-own-saved"),
        _ => None,
    };
    let notice = notice.map(|key| state.inner.i18n.get(key));
    show(state, session, center, notice, None).await
}

/// The page with what was refused, over what is saved now.
async fn refused(
    state: &AppState,
    (session, center): &Opened,
    error: &AiControlError,
    typed: Option<Typed>,
) -> Response {
    let (status, message) = refusal(&state.inner.i18n, error);
    let page = show(state, session, center, None, Some((message, typed))).await;
    if page.status().is_success() {
        (status, page).into_response()
    } else {
        page
    }
}

async fn show(
    state: &AppState,
    session: &ActiveSession,
    center: &Arc<dyn AiControl>,
    notice: Option<String>,
    refused: Option<(String, Option<Typed>)>,
) -> Response {
    let read = blocking(center, |center| Ok((center.view()?, center.own_keys()?)));
    let Ok((view, own_keys)) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let limit = view.file_limit.or(view.settings.limits.institution);
    let (usage_error, totals) = ai_settings::usage(state, limit).await;
    let t = &state.inner.i18n;
    let (refused, typed) = refused.unzip();
    let typed = typed
        .flatten()
        .unwrap_or_else(|| Typed::saved(view.settings.connection.as_ref()));
    let (state_name, state_text, advice) = standing(t, &view);
    let ready = matches!(view.key, KeyShown::Saved { in_use: true, .. });
    let who = users(state).await;
    let gives = session.identity.can(Permission::StaffAccounts);
    let profiles = gives.then_some("/equipe/admin/perfis");
    let uses: Vec<AiUseShown> = FUNCTIONS
        .into_iter()
        .map(|function| use_shown(t, &view, function))
        .map(|shown| AiUseShown {
            users: who
                .filter(|_| shown.id == id_of(AiFunction::Conversation))
                .map(|count| (users_text(t, count), profiles)),
            ..shown
        })
        .collect();
    render(&StaffAiCenter {
        t,
        csrf: &session.csrf,
        revision: view.settings.revision,
        notice,
        refused,
        state: state_name,
        state_text,
        state_next: advice,
        enabled: view.settings.enabled,
        usage_error,
        totals,
        key_text: key_text(state, &view.key),
        presets: presets(),
        whose: &typed.whose,
        accepted: AiAccepted {
            own_keys: view.settings.own_keys,
            patrons: view.settings.patrons,
            own_count: t.get_numbers(
                "ai-center-own-count",
                &[("count", u64::try_from(own_keys).unwrap_or(u64::MAX))],
            ),
        },
        picked: &typed.preset,
        name: &typed.name,
        address: &typed.address,
        protocol: &typed.protocol,
        listing: view
            .listing
            .as_ref()
            .map(|listing| listing_text(t, listing)),
        ready,
        names: view
            .listing
            .as_ref()
            .and_then(|listing| listing.names.clone().ok())
            .unwrap_or_default(),
        uses,
        test: view.test.as_ref().map(|test| test_shown(state, test)),
        diagnosis: diagnosis(state, &view, limit),
    })
}

/// What whoever helps with a problem needs to know (item 2.5).
fn diagnosis(state: &AppState, view: &AiView, limit: Option<u32>) -> Vec<(String, String)> {
    let t = &state.inner.i18n;
    let settings = &view.settings;
    let none = || t.get("ai-diagnosis-none");
    let limit_text = |limit: Option<u32>| limit.map_or_else(none, |limit| limit.to_string());
    let of_connection = |read: fn(&AiConnection) -> &str| {
        let one = settings.connection.as_ref();
        one.map_or_else(none, |one| read(one).to_owned())
    };
    let mut lines = vec![
        ("version", env!("CARGO_PKG_VERSION").to_owned()),
        ("state", standing(t, view).1),
        ("provider", of_connection(|one| &one.provider)),
        ("address", of_connection(|one| &one.endpoint)),
        ("format", of_connection(|one| one.protocol.as_str())),
        ("dialect", settings.dialect.as_str().to_owned()),
        ("key", key_text(state, &view.key).unwrap_or_else(none)),
    ];
    for function in FUNCTIONS {
        let one = settings.of(function);
        let on = if one.on {
            "ai-diagnosis-on"
        } else {
            "ai-diagnosis-off"
        };
        let model = one.model.clone().unwrap_or_else(none);
        lines.push((id_of(function), format!("{model} · {}", t.get(on))));
    }
    for (name, on) in [
        ("patrons", settings.patrons),
        ("own-keys", settings.own_keys),
    ] {
        let state = if on {
            "ai-diagnosis-on"
        } else {
            "ai-diagnosis-off"
        };
        lines.push((name, t.get(state)));
    }
    lines.push(("limit", limit_text(limit)));
    lines.push(("limit-person", limit_text(settings.limits.operator)));
    if let Some(listing) = &view.listing {
        lines.push(("listing", listing_text(t, listing)));
    }
    lines
        .into_iter()
        .map(|(name, value)| (t.get(&format!("ai-diagnosis-{name}")), value))
        .collect()
}

fn standing(t: &I18n, view: &AiView) -> (&'static str, String, Option<String>) {
    let provider = view
        .settings
        .connection
        .as_ref()
        .map_or("", |connection| connection.provider.as_str());
    let missing = |name, next| (name, t.get("ai-center-not-working"), Some(t.get(next)));
    match view.state {
        AiState::On => ("on", t.get_with("ai-center-on", "provider", provider), None),
        AiState::Off => (
            "off",
            t.get("ai-center-off"),
            Some(t.get("ai-center-off-next")),
        ),
        AiState::NoKey => missing("no-key", "ai-center-no-key"),
        AiState::KeyForAnotherAddress => missing("other-key", "ai-center-key-elsewhere"),
        AiState::Failed => missing("failed", "ai-center-failed"),
    }
}

pub(crate) fn key_text(state: &AppState, key: &KeyShown) -> Option<String> {
    let t = &state.inner.i18n;
    match key {
        KeyShown::None => None,
        KeyShown::Unusable => Some(t.get("ai-center-key-unusable")),
        KeyShown::Saved {
            ending,
            saved_at,
            in_use,
        } => {
            let when = saved_text(t, &state.inner.config.time_zone, *saved_at);
            let text = match (in_use, ending) {
                (false, _) => t.get_with("ai-center-key-other", "when", &when),
                (true, Some(ending)) => t.get_texts(
                    "ai-center-key-saved",
                    &[("ending", ending), ("when", &when)],
                ),
                (true, None) => t.get_with("ai-center-key-saved-short", "when", &when),
            };
            Some(text)
        }
    }
}

fn cause_text(t: &I18n, failure: &AiFailure) -> String {
    t.get(match failure.cause {
        AiCause::Key => "ai-cause-key",
        AiCause::Network => "ai-cause-network",
        AiCause::Limit => "ai-cause-limit",
        AiCause::NotFound => "ai-cause-not-found",
        AiCause::Provider => "ai-cause-provider",
        AiCause::Server => "ai-cause-server",
    })
}

pub(crate) fn listing_text(t: &I18n, listing: &AiListing) -> String {
    match &listing.names {
        Ok(names) => t.get_with("ai-center-listed", "count", &names.len().to_string()),
        Err(failure) => t.get_with("ai-center-not-listed", "cause", &cause_text(t, failure)),
    }
}

const fn id_of(function: AiFunction) -> &'static str {
    match function {
        AiFunction::Conversation => "conversation",
        AiFunction::Photos => "photos",
        AiFunction::Suggestions => "suggestions",
    }
}

/// The Fluent ID of a function's name.
pub(crate) const fn use_label(function: AiFunction) -> &'static str {
    match function {
        AiFunction::Conversation => "ai-use-conversation",
        AiFunction::Photos => "ai-use-photos",
        AiFunction::Suggestions => "ai-use-suggestions",
    }
}

/// How many accounts may use the conversation, when the profiles can be read.
async fn users(state: &AppState) -> Option<usize> {
    let profiles = state.staff_profiles.clone()?;
    let members = tokio::task::spawn_blocking(move || profiles.members())
        .await
        .ok()?
        .ok()?;
    let may = |member: &&StaffMember| {
        member.active && member.permissions.contains(&Permission::Assistant)
    };
    Some(members.iter().filter(may).count())
}

fn users_text(t: &I18n, count: usize) -> String {
    let count = u64::try_from(count).unwrap_or(u64::MAX);
    t.get_numbers("ai-center-conversation-users", &[("count", count)])
}

fn use_shown(t: &I18n, view: &AiView, function: AiFunction) -> AiUseShown {
    let id = id_of(function);
    let AiUse { model, proven, on } = view.settings.of(function).clone();
    let photos = view.settings.of(AiFunction::Photos);
    // What each function needs, what is said while it is lacking, and what is said of the
    // model by its proof.
    let (ready, lacking, [untested, passed, failed]) = match function {
        AiFunction::Conversation => (
            proven == Some(true),
            "ai-center-needs-tool-test",
            [
                "ai-proof-tool-untested",
                "ai-proof-tool",
                "ai-proof-tool-failed",
            ],
        ),
        AiFunction::Photos => (
            proven == Some(true),
            "ai-center-needs-test",
            [
                "ai-proof-image-untested",
                "ai-proof-image",
                "ai-proof-image-failed",
            ],
        ),
        // Suggestions are asked for while a photograph is reviewed.
        AiFunction::Suggestions => (
            photos.model.is_some() && photos.proven == Some(true),
            "ai-refused-need-photos",
            ["ai-proof-text"; 3],
        ),
    };
    let can = model.is_some() && ready;
    let hint = match (&model, proven) {
        (None, _) => "ai-proof-no-model",
        (Some(_), None) => untested,
        (Some(_), Some(true)) => passed,
        (Some(_), Some(false)) => failed,
    };
    let missing = match (&model, can) {
        (None, _) => Some("ai-center-needs-model"),
        (Some(_), true) => None,
        (Some(_), false) => Some(lacking),
    };
    let chosen = FUNCTIONS.iter().any(|one| view.settings.of(*one).on);
    AiUseShown {
        id,
        label: t.get(use_label(function)),
        model: model.unwrap_or_default(),
        hint: t.get(hint),
        sends: t.get(&format!("ai-sends-{id}")),
        // Until something was chosen, what can work comes checked.
        on: on || (can && !chosen),
        can,
        missing: missing.map(|key| t.get(key)),
        users: None,
    }
}

fn test_shown(state: &AppState, test: &AiTest) -> AiTestShown {
    let t = &state.inner.i18n;
    let when = saved_text(t, &state.inner.config.time_zone, test.at);
    AiTestShown {
        when: t.get_with("ai-center-test-heading", "when", &when),
        models: test.models.iter().map(|one| model_test(t, one)).collect(),
    }
}

pub(crate) fn model_test(t: &I18n, one: &AiTested) -> AiModelTest {
    let step = |name: &str, check: &AiCheck| {
        let (result, text, detail) = match check {
            AiCheck::Passed => ("passed", t.get(&format!("ai-step-{name}-passed")), None),
            AiCheck::NotShown => (
                "not-shown",
                t.get(&format!("ai-step-{name}-not-shown")),
                None,
            ),
            AiCheck::Skipped => ("skipped", t.get(&format!("ai-step-{name}-skipped")), None),
            AiCheck::Failed(failure) => (
                "failed",
                t.get_with(
                    &format!("ai-step-{name}-failed"),
                    "cause",
                    &cause_text(t, failure),
                ),
                Some(failure.detail.clone()),
            ),
        };
        AiStepShown {
            result,
            text,
            detail,
        }
    };
    AiModelTest {
        name: one.model.clone(),
        steps: vec![
            step("answer", &one.answer),
            step("tool", &one.tool),
            step("image", &one.image),
        ],
    }
}

pub(crate) fn refusal(t: &I18n, error: &AiControlError) -> (StatusCode, String) {
    let unprocessable = |key| (StatusCode::UNPROCESSABLE_ENTITY, t.get(key));
    let unavailable = |key| (StatusCode::SERVICE_UNAVAILABLE, t.get(key));
    let function = |function: AiFunction| t.get(use_label(function));
    match error {
        AiControlError::Settings(AiCenterError::Refused(refusal)) => match refusal {
            AiRefusal::Stale { .. } => (StatusCode::CONFLICT, t.get("ai-refused-stale")),
            AiRefusal::NoProvider => unprocessable("ai-refused-no-provider"),
            AiRefusal::InvalidName => unprocessable("ai-refused-name"),
            AiRefusal::InvalidAddress => unprocessable("ai-refused-address"),
            AiRefusal::NoModel(one) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                t.get_with("ai-refused-no-model", "function", &function(*one)),
            ),
            AiRefusal::NotProven {
                function: one,
                model,
            } => (
                StatusCode::UNPROCESSABLE_ENTITY,
                t.get_texts(
                    "ai-refused-not-proven",
                    &[("function", &function(*one)), ("model", model)],
                ),
            ),
            AiRefusal::SuggestionsNeedPhotos => unprocessable("ai-refused-need-photos"),
            AiRefusal::NoFunction => unprocessable("ai-refused-no-function"),
            AiRefusal::OwnKeysNotOffered => (StatusCode::FORBIDDEN, t.get("own-key-not-offered")),
        },
        AiControlError::Settings(AiCenterError::Denied) => {
            (StatusCode::FORBIDDEN, t.get("ai-refused-denied"))
        }
        AiControlError::InvalidKey => unprocessable("ai-refused-key"),
        AiControlError::NoKey => unprocessable("ai-refused-no-key"),
        AiControlError::NoModel => unprocessable("ai-refused-choose-model"),
        AiControlError::Busy => (StatusCode::CONFLICT, t.get("ai-refused-busy")),
        AiControlError::KeyFile => unavailable("ai-refused-key-file"),
        AiControlError::Settings(AiCenterError::Unavailable)
        | AiControlError::KeyOperation
        | AiControlError::NotStarted => unavailable("ai-refused-not-started"),
    }
}

fn done(what: &str) -> Response {
    Redirect::to(&format!("{PAGE}?feito={what}")).into_response()
}

#[derive(Deserialize)]
pub(crate) struct Provider {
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
    #[serde(default)]
    whose: String,
}

/// Whether a key may be typed over this connection (item 2.3). With secure cookies the
/// browser sent this session over HTTPS or from the server's own machine. Without them only
/// the server's own machine will do, or its own HTTPS.
pub(crate) fn private(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<&ConnectInfo<SocketAddr>>,
) -> bool {
    state.inner.config.secure_cookies
        || crate::access::encrypted(headers)
        || peer.is_some_and(|peer| peer.0.ip().is_loopback())
}

/// `POST /equipe/admin/ia/provedor`: saves the provider and its key, then asks for the
/// list of models, which shows at once whether the key works.
async fn connect(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Form(form): Form<Provider>,
) -> Response {
    let opened = match open(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let key = Some(form.key).filter(|key| !key.trim().is_empty());
    if key.is_some() && !private(&state, &headers, peer.as_deref()) {
        let message = state.inner.i18n.get("ai-refused-open-connection");
        let (session, center) = &opened;
        let page = show(&state, session, center, None, Some((message, None))).await;
        return (StatusCode::FORBIDDEN, page).into_response();
    }
    let typed = Typed {
        preset: form.preset,
        name: form.name,
        address: form.address.trim().to_owned(),
        protocol: form.protocol,
        whose: form.whose,
    };
    let Some(connection) = typed.connection() else {
        let none = AiCenterError::Refused(AiRefusal::NoProvider).into();
        return refused(&state, &opened, &none, Some(typed)).await;
    };
    let (session, center) = &opened;
    let actor = session.identity.id;
    // The first key says whose it is, and nothing answers for the person (item 2.11).
    let first = blocking(center, |center| {
        Ok(matches!(center.view()?.key, KeyShown::None))
    });
    let first = match first.await {
        Ok(first) => first,
        Err(error) => return refused(&state, &opened, &error, Some(typed)).await,
    };
    let may = session.identity.can(Permission::Assistant);
    let (status, unanswered) = match (typed.whose.as_str(), first) {
        ("mine", true) if may => {
            return match own_key::first(session, center, connection, key).await {
                Ok(response) => response,
                Err(error) => refused(&state, &opened, &error, Some(typed)).await,
            };
        }
        ("mine", true) => (StatusCode::FORBIDDEN, Some("own-key-refused-denied")),
        // Saved by someone else since the page was drawn: it never becomes the library's.
        ("mine", false) => (StatusCode::CONFLICT, Some("ai-refused-stale")),
        ("library", _) | (_, false) => (StatusCode::OK, None),
        _ => (StatusCode::UNPROCESSABLE_ENTITY, Some("ai-refused-whose")),
    };
    if let Some(message) = unanswered {
        let message = state.inner.i18n.get(message);
        let page = show(&state, session, center, None, Some((message, Some(typed)))).await;
        return (status, page).into_response();
    }
    let saved = blocking(center, move |center| {
        center.connect(actor, form.revision, connection, key.as_deref())
    })
    .await;
    if let Err(error) = saved {
        return refused(&state, &opened, &error, Some(typed)).await;
    }
    // The page shows what the provider answered, also when it refused the key.
    if let Err(error) = center.list_models().await {
        return refused(&state, &opened, &error, None).await;
    }
    done("provedor")
}

#[derive(Deserialize)]
pub(crate) struct Models {
    csrf: String,
    revision: i64,
    #[serde(default)]
    conversation: String,
    #[serde(default)]
    photos: String,
    #[serde(default)]
    suggestions: String,
    action: String,
}

/// `POST /equipe/admin/ia/modelos`: saves the model of each use and, when asked, tests them.
async fn models(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Models>,
) -> Response {
    let opened = match open(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (session, center) = &opened;
    let actor = session.identity.id;
    let named = |name: &str| Some(name.trim().to_owned()).filter(|name| !name.is_empty());
    let chosen = [&form.conversation, &form.photos, &form.suggestions].map(|name| named(name));
    let saved = blocking(center, move |center| {
        let now = center.view()?.settings;
        // Testing the same models again is not a change.
        if now.revision == form.revision
            && FUNCTIONS.map(|function| now.of(function).model.clone()) == chosen
        {
            return Ok(());
        }
        let [conversation, photos, suggestions] = chosen;
        let change = AiChange::Models {
            conversation,
            photos,
            suggestions,
        };
        center.change(actor, form.revision, change).map(drop)
    })
    .await;
    if let Err(error) = saved {
        return refused(&state, &opened, &error, None).await;
    }
    if form.action != "test" {
        return done("modelos");
    }
    match center.test(actor).await {
        Ok(()) => done("testado"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

#[derive(Deserialize)]
pub(crate) struct Functions {
    csrf: String,
    revision: i64,
    conversation: Option<String>,
    photos: Option<String>,
    suggestions: Option<String>,
}

/// `POST /equipe/admin/ia/funcoes`: saves which functions are on and, when AI is off,
/// turns it on.
async fn functions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Functions>,
) -> Response {
    let opened = match open(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (session, center) = &opened;
    let actor = session.identity.id;
    let saved = blocking(center, move |center| {
        let now = center.view()?.settings;
        let change = AiChange::Functions {
            conversation: form.conversation.is_some(),
            photos: form.photos.is_some(),
            suggestions: form.suggestions.is_some(),
        };
        let after = center.change(actor, form.revision, change)?;
        if now.enabled {
            return Ok(if after.enabled {
                "funcoes"
            } else {
                "sem-funcoes"
            });
        }
        center.change(actor, after.revision, AiChange::TurnOn)?;
        Ok("ligada")
    })
    .await;
    match saved {
        Ok(what) => done(what),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

#[derive(Deserialize)]
pub(crate) struct Plain {
    csrf: String,
    revision: i64,
    confirm: Option<String>,
}

/// `POST /equipe/admin/ia/desligar`: turns AI off and keeps every choice.
async fn turn_off(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Plain>,
) -> Response {
    let opened = match open(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (session, center) = &opened;
    let actor = session.identity.id;
    let saved = blocking(center, move |center| {
        center.change(actor, form.revision, AiChange::TurnOff)
    })
    .await;
    match saved {
        Ok(_) => done("desligada"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

/// A choice of one check box.
#[derive(Deserialize)]
pub(crate) struct Choice {
    csrf: String,
    revision: i64,
    offered: Option<String>,
}

/// `POST /equipe/admin/ia/leitores`: accepts questions about patrons, or stops them (item
/// 2.12).
async fn patrons(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Choice>,
) -> Response {
    choose(&state, &headers, &form, AiChange::Patrons, "leitores").await
}

/// `POST /equipe/admin/ia/chaves-pessoais`: lets people use keys of their own, or stops
/// all of them (item 2.11).
async fn own_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Choice>,
) -> Response {
    choose(&state, &headers, &form, AiChange::OwnKeys, "pessoais").await
}

async fn choose(
    state: &AppState,
    headers: &HeaderMap,
    form: &Choice,
    change: fn(bool) -> AiChange,
    said: &'static str,
) -> Response {
    let opened = match open(state, headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (session, center) = &opened;
    let (actor, revision) = (session.identity.id, form.revision);
    let change = change(form.offered.is_some());
    let saved = blocking(center, move |center| center.change(actor, revision, change));
    match saved.await {
        Ok(_) => done(said),
        Err(error) => refused(state, &opened, &error, None).await,
    }
}

/// `POST /equipe/admin/ia/chave/remover`: erases the key, which also turns AI off.
async fn remove_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Plain>,
) -> Response {
    let opened = match open(&state, &headers, &form.csrf) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if form.confirm.as_deref() != Some("yes") {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    }
    let (session, center) = &opened;
    let actor = session.identity.id;
    match blocking(center, move |center| {
        center.remove_key(actor, form.revision)
    })
    .await
    {
        Ok(()) => done("removida"),
        Err(error) => refused(&state, &opened, &error, None).await,
    }
}

/// `?feito=` of the page.
#[derive(Deserialize)]
pub(crate) struct Done {
    pub(crate) feito: Option<String>,
    pub(crate) saved: Option<u8>,
}

pub(crate) type DoneQuery = Query<Done>;
