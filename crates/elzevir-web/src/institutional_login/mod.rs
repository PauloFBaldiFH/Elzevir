// SPDX-License-Identifier: GPL-3.0-or-later
//! The institution's sign-in, under Administration
//! (docs/specs/operations/institutional-login.md): the providers the library registered, the
//! test of one of them, and how the staff enter by it.
//!
//! Koha: `admin/identity_providers.pl`.

use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::sign_in_providers::{
    MAX_PROVIDERS, NamedProvider, PatronLinks, ProviderCommand, ProviderError, ProviderFlow,
    ProviderId, ProviderOutput, ProviderRefusal, SignInProvider, SignInProviders, StaffLinks,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{ProviderOffer, ProviderPage, ProviderRow, ProvidersPage};
use serde::Deserialize;

use crate::after_post::Kept;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod attempts;
mod authorizing;
mod confirming;
mod door;
mod form;
mod linking;
mod only;
mod patrons;
mod testing;

use attempts::{Going, Proved};
pub(crate) use attempts::{Of, Waiting};
pub(crate) use authorizing::ways_to_authorize;
pub(crate) use confirming::{Act, NotTheirs, ways_to_confirm};
pub(crate) use door::ways;
use form::{Problem, Typed};
pub(crate) use linking::{OWN, change_account, own_page, part_of};
pub(crate) use only::{refuses_password_of, refuses_patron_password};
use patrons::{OfferTyped, PatronGoing};
pub(crate) use patrons::{leaving, offer_said, patron_ways, ways_of};
pub(crate) use testing::Tested;

/// The kind of the offer to the patrons, whose line in the History says how they are found.
pub(crate) const OFFERED: &str = "sign_in.offer_to_patrons";
/// The address of the list.
pub(crate) const LIST: &str = "/equipe/admin/login-da-instituicao";
/// What whoever registers a provider needs: together they already are who may enter by any
/// account (item 2).
const NEEDED: [Permission; 2] = [Permission::StaffAccounts, Permission::System];

/// What the institution's sign-in is made of.
#[derive(Clone)]
pub struct InstitutionalLogin {
    /// The registered providers.
    pub providers: Arc<dyn SignInProviders>,
    /// Which person of a provider is which staff account.
    pub links: Arc<dyn StaffLinks>,
    /// Which person of a provider is which patron.
    pub patrons: Arc<dyn PatronLinks>,
    /// The conversation with them; `None` on a computer that cannot check a certificate.
    pub flow: Option<Arc<dyn ProviderFlow>>,
}

/// The connection, and what waits for the next step of a browser.
#[derive(Clone, Default)]
pub(crate) struct LoginPorts {
    login: Option<InstitutionalLogin>,
    /// The attempts, for the browser to come back from the provider.
    attempts: Arc<Waiting<Going>>,
    /// Those of the patrons, on the public site.
    patron_attempts: Arc<Waiting<PatronGoing>>,
    /// The people proved, for the step that is missing.
    proved: Arc<Waiting<Proved>>,
    /// The providers the staff enter by, as last read: what the menus and the forms offer.
    offered: Arc<RwLock<Vec<NamedProvider>>>,
}

impl LoginPorts {
    fn keep_offered(&self, offered: Vec<NamedProvider>) {
        *self.offered.write().unwrap_or_else(PoisonError::into_inner) = offered;
    }

    fn offered(&self) -> RwLockReadGuard<'_, Vec<NamedProvider>> {
        self.offered.read().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the account has its own sign-in to look after: the library offers some provider,
/// or uses the second factor.
pub(crate) fn offers_own(state: &AppState, _: &ActiveSession) -> bool {
    !state.institution.offered().is_empty() || state.second_factor.is_used()
}

impl AppState {
    /// Connects the institution's sign-in. Without it, its pages answer 404.
    #[must_use]
    pub fn with_institutional_login(mut self, login: InstitutionalLogin) -> Self {
        self.institution.login = Some(login);
        self
    }
}

/// The addresses of this module; the History is with the others.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/login-da-instituicao", get(list))
        .route(
            "/equipe/admin/login-da-instituicao/novo",
            get(new).post(add),
        )
        .route(
            "/equipe/admin/login-da-instituicao/{id}",
            get(show).post(edit),
        )
        .route(
            "/equipe/admin/login-da-instituicao/{id}/remover",
            post(remove),
        )
        // A link and not a form: the browser goes on to the provider, and the page's policy
        // lets no form leave the site.
        .route(
            "/equipe/admin/login-da-instituicao/{id}/testar",
            get(testing::begin),
        )
        .route(
            "/equipe/admin/login-da-instituicao/{id}/equipe",
            post(offer),
        )
        .route(
            "/equipe/admin/login-da-instituicao/{id}/leitores",
            post(patrons::offer),
        )
        .route("/conta/entrar/{id}", get(patrons::back))
        .route("/conta/entrar/{id}/ir", get(patrons::enter_by))
        .route("/conta/entrar/{id}/confirmar", get(confirming::begin))
        .route("/conta/entradas", post(patrons::undo_own))
        .route("/equipe/leitores/{id}/entrada", post(patrons::undo_at_desk))
        .route("/equipe/entrar/{id}", get(door::back))
        .route("/equipe/entrar/{id}/ir", get(door::enter_by))
        .route("/equipe/entrar/{id}/autorizar", get(authorizing::begin))
        .route(
            "/equipe/entrar/{id}/unidade",
            get(door::branch).post(door::at_branch),
        )
        .route(
            "/equipe/entrar/{id}/ligar",
            get(linking::confirmation).post(linking::confirm),
        )
        .route(
            "/equipe/minha-entrada",
            get(linking::own).post(linking::undo_own),
        )
        .route("/equipe/minha-entrada/{id}/ligar", get(linking::begin_own))
        .route("/equipe/convite/{secret}", get(linking::invitation))
        .route("/equipe/convite/{secret}/{id}", get(linking::begin_invited))
        .route(
            "/equipe/admin/perfis/contas/{id}/entrada",
            post(change_account),
        )
}

/// The page of a provider.
pub(crate) fn page_of(id: ProviderId) -> String {
    format!("{LIST}/{id}")
}

/// Whether the operator keeps the providers.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.institution.login.is_some() && NEEDED.iter().all(|&one| session.identity.can(one))
}

/// The signed-in operator and the connection, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, InstitutionalLogin), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(login) = state.institution.login.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let lacking: Vec<Permission> = NEEDED
        .into_iter()
        .filter(|&one| !session.identity.can(one))
        .collect();
    if !lacking.is_empty() {
        return Err(Box::new(crate::refusal::lacks(&lacking)));
    }
    Ok((session, login))
}

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

async fn read(login: &InstitutionalLogin) -> Result<Vec<SignInProvider>, Box<Response>> {
    let port = Arc::clone(&login.providers);
    match tokio::task::spawn_blocking(move || port.providers()).await {
        Ok(Ok(providers)) => Ok(providers),
        _ => Err(unavailable().into()),
    }
}

async fn find(
    login: &InstitutionalLogin,
    id: i64,
) -> Result<Option<SignInProvider>, Box<Response>> {
    let mut providers = read(login).await?.into_iter();
    Ok(providers.find(|provider| provider.id.0 == id))
}

/// Runs `command` for the operator: what it did, or the refusal to explain.
async fn change(
    login: &InstitutionalLogin,
    session: &ActiveSession,
    command: ProviderCommand,
    secret: Option<elzevir_app::sign_in_providers::ClientSecret>,
) -> Result<Result<ProviderOutput, ProviderRefusal>, Box<Response>> {
    let (port, staff) = (Arc::clone(&login.providers), session.identity.id);
    let run = move || port.change_provider(Some(staff), command, secret.as_ref());
    match tokio::task::spawn_blocking(run).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(ProviderError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(ProviderError::Denied)) => Err(Box::new(crate::refusal::lacks(&NEEDED))),
        _ => Err(unavailable().into()),
    }
}

/// How the list opens.
#[derive(Debug, Default, Deserialize)]
struct ListParams {
    /// What was just done: `adicionado`, `removido` or `sumiu`.
    #[serde(default)]
    feito: String,
}

/// `GET /equipe/admin/login-da-instituicao` (item 1).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let providers = match read(&login).await {
        Ok(providers) => providers,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match params.feito.as_str() {
        "removido" => Some((t.get("signin-removed"), false)),
        "sumiu" => Some((t.get("signin-gone"), true)),
        _ => None,
    };
    let count = u64::try_from(providers.len()).unwrap_or(u64::MAX);
    render(&ProvidersPage {
        t,
        csrf: &session.csrf,
        notice,
        total: t.get_numbers("signin-total", &[("count", count)]),
        full: providers.len() >= MAX_PROVIDERS,
        rows: providers
            .iter()
            .map(|provider| ProviderRow {
                url: page_of(provider.id),
                name: provider.entry.name.clone(),
                issuer: provider.entry.issuer.clone(),
                standing: testing::standing(&state, provider),
                incomplete: provider.tested_at.is_none(),
            })
            .collect(),
    })
}

/// What the page of a provider says besides its fields.
#[derive(Default)]
struct Said {
    refused: Option<String>,
    saved: bool,
    /// It was offered to the staff, or taken back.
    offered: bool,
    /// The same, to the patrons.
    offered_to_patrons: bool,
    /// The offer to the patrons that was refused, to correct.
    patron_offer: Option<OfferTyped>,
    tested: Option<Tested>,
}

/// How many accounts are linked at `provider`; none when it cannot be read.
async fn linked(login: &InstitutionalLogin, provider: ProviderId) -> u32 {
    let links = Arc::clone(&login.links);
    match tokio::task::spawn_blocking(move || links.linked_at(provider)).await {
        Ok(Ok(linked)) => linked,
        _ => 0,
    }
}

/// The page of `stored`, or of a new provider, with the fields as `typed`.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    login: &InstitutionalLogin,
    stored: Option<&SignInProvider>,
    typed: &Typed,
    said: Said,
) -> Response {
    let t = &state.inner.i18n;
    let refused = said.refused.is_some();
    let linked = match stored {
        Some(one) => linked(login, one.id).await,
        None => 0,
    };
    let patrons = match stored {
        Some(one) => Some(patrons::part_of(state, login, one, said.patron_offer).await),
        None => None,
    };
    let staff_address = state.inner.config.staff_address.as_deref();
    let only = crate::policy_in_force::read_staff(state)
        .await
        .is_ok_and(|policy| policy.staff_by_institution_only().value);
    let body = render(&ProviderPage {
        t,
        csrf: &session.csrf,
        heading: stored.map_or_else(|| t.get("signin-new"), |one| one.entry.name.clone()),
        list: LIST,
        history: stored.map(|one| format!("{}/historico", page_of(one.id))),
        standing: stored.map(|one| testing::standing(state, one)),
        refused: said.refused,
        saved: said.saved,
        tested: said.tested.map(|tested| tested.view(t)),
        form: typed.form(t, stored),
        unsaved: refused,
        return_address: stored
            .zip(staff_address)
            .map(|(one, address)| testing::return_address(address, one.id)),
        no_address: stored.is_some() && staff_address.is_none(),
        test: stored
            .filter(|one| testing::can_be_tested(state, login, one))
            .map(|one| format!("{}/testar", page_of(one.id))),
        no_flow: stored.is_some() && login.flow.is_none(),
        remove: stored.map(|one| format!("{}/remover", page_of(one.id))),
        offer: stored.map(|one| ProviderOffer {
            action: format!("{}/equipe", page_of(one.id)),
            offered: one.for_staff,
            in_force: one.signs_staff_in(),
            tested: one.tested_at.is_some(),
            only,
        }),
        offered: said.offered,
        patrons,
        offered_to_patrons: said.offered_to_patrons,
        linked: (linked > 0)
            .then(|| t.get_numbers("signin-linked", &[("count", u64::from(linked))])),
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, body).into_response()
}

/// `GET /equipe/admin/login-da-instituicao/novo`.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, login)) => {
            let typed = Typed::default();
            page(&state, &session, &login, None, &typed, Said::default()).await
        }
        Err(response) => *response,
    }
}

/// How the page of a provider opens.
#[derive(Debug, Default, Deserialize)]
struct Shown {
    /// `sim` after it was saved.
    #[serde(default)]
    salvo: String,
}

/// `GET /equipe/admin/login-da-instituicao/{id}`.
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(shown): Query<Shown>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match find(&login, id).await {
        Ok(Some(provider)) => {
            let of = page_of(provider.id);
            let tested = match crate::after_post::take(&state, &headers, &session, &of) {
                Some(Kept::SignInTest(tested)) => Some(*tested),
                _ => None,
            };
            let said = Said {
                saved: shown.salvo == "sim" && tested.is_none(),
                offered: shown.salvo == "equipe",
                offered_to_patrons: shown.salvo == "leitores",
                tested,
                ..Said::default()
            };
            let typed = Typed::of(&provider);
            page(&state, &session, &login, Some(&provider), &typed, said).await
        }
        Ok(None) => gone(),
        Err(response) => *response,
    }
}

/// The list, saying that the provider is no longer in it.
fn gone() -> Response {
    Redirect::to(&format!("{LIST}?feito=sumiu")).into_response()
}

/// `POST /equipe/admin/login-da-instituicao/novo`.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    save(&state, &session, &login, None, typed).await
}

/// `POST /equipe/admin/login-da-instituicao/{id}`: writes everything about it again.
async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(typed): Form<Typed>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match find(&login, id).await {
        Ok(Some(stored)) => save(&state, &session, &login, Some(&stored), typed).await,
        Ok(None) => gone(),
        Err(response) => *response,
    }
}

/// Saves what was typed, as a new provider or over `stored`.
async fn save(
    state: &AppState,
    session: &ActiveSession,
    login: &InstitutionalLogin,
    stored: Option<&SignInProvider>,
    mut typed: Typed,
) -> Response {
    let t = &state.inner.i18n;
    let refused = async |stored: Option<&SignInProvider>, typed: &Typed, why: &str| {
        let said = Said {
            refused: Some(t.get_with("signin-not-saved", "why", why)),
            ..Said::default()
        };
        page(state, session, login, stored, typed, said).await
    };
    let (entry, secret) = match typed.entry(stored) {
        Ok(entry) => entry,
        Err(problem) => {
            let why = typed.refuse(t, problem);
            return refused(stored, &typed, &why).await;
        }
    };
    let entry = Box::new(entry);
    let command = match stored {
        None => ProviderCommand::Add(entry),
        Some(stored) => ProviderCommand::Edit {
            id: stored.id,
            row_version: typed.version(),
            entry,
        },
    };
    match change(login, session, command, secret).await {
        Ok(Ok(ProviderOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salvo=sim", page_of(id))).into_response()
        }
        Ok(Ok(ProviderOutput::Removed) | Err(ProviderRefusal::Gone)) => gone(),
        Ok(Err(ProviderRefusal::Stale { .. })) => {
            // What was typed stays, over the version kept now: saving again is a decision.
            let now = match stored {
                Some(stored) => match find(login, stored.id.0).await {
                    Ok(now) => now,
                    Err(response) => return *response,
                },
                None => None,
            };
            let Some(now) = now else {
                return gone();
            };
            typed.over(&now);
            refused(Some(&now), &typed, &form::since(t, &now, &typed)).await
        }
        Ok(Err(refusal)) => {
            let why = typed.refuse(t, Problem::Refused(refusal));
            refused(stored, &typed, &why).await
        }
        Err(response) => *response,
    }
}

/// The removal.
#[derive(Debug, Deserialize)]
struct Removal {
    csrf: String,
    row_version: i64,
}

/// `POST /equipe/admin/login-da-instituicao/{id}/remover`.
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(removal): Form<Removal>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &removal.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = ProviderCommand::Remove {
        id: ProviderId(id),
        row_version: removal.row_version,
    };
    match change(&login, &session, command, None).await {
        Ok(Ok(_)) => {
            // Its links went with it, and so do the sessions it opened (item 20).
            state.inner.sessions.end_of_provider(ProviderId(id));
            state.inner.patron_sessions.end_of_provider(ProviderId(id));
            Redirect::to(&format!("{LIST}?feito=removido")).into_response()
        }
        Ok(Err(ProviderRefusal::Stale { .. })) => match find(&login, id).await {
            Ok(Some(now)) => {
                let t = &state.inner.i18n;
                let said = Said {
                    refused: Some(t.get("signin-not-removed")),
                    ..Said::default()
                };
                let typed = Typed::of(&now);
                page(&state, &session, &login, Some(&now), &typed, said).await
            }
            Ok(None) => gone(),
            Err(response) => *response,
        },
        Ok(Err(_)) => gone(),
        Err(response) => *response,
    }
}

/// The offer to the staff, or its end.
#[derive(Debug, Deserialize)]
struct Offer {
    csrf: String,
    row_version: i64,
    /// `sim` or `nao`.
    equipe: String,
}

/// `POST /equipe/admin/login-da-instituicao/{id}/equipe` (item 15).
async fn offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(offer): Form<Offer>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &offer.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let offered = match offer.equipe.as_str() {
        "sim" => true,
        "nao" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let id = ProviderId(id);
    let command = ProviderCommand::OfferToStaff {
        id,
        row_version: offer.row_version,
        offered,
    };
    let why = match change(&login, &session, command, None).await {
        Ok(Ok(_)) => {
            return Redirect::to(&format!("{}?salvo=equipe#equipe", page_of(id))).into_response();
        }
        Ok(Err(ProviderRefusal::Gone)) => return gone(),
        Ok(Err(ProviderRefusal::NotTested)) => "signin-refused-not-tested",
        Ok(Err(_)) => "signin-not-offered",
        Err(response) => return *response,
    };
    match find(&login, id.0).await {
        Ok(Some(now)) => {
            let said = Said {
                refused: Some(state.inner.i18n.get(why)),
                ..Said::default()
            };
            page(&state, &session, &login, Some(&now), &Typed::of(&now), said).await
        }
        Ok(None) => gone(),
        Err(response) => *response,
    }
}

/// The words of a part of a provider that keeps a stored value, in the History.
pub(crate) fn part_value(
    t: &elzevir_web_templates::I18n,
    part: elzevir_app::trail::ProviderPart,
    value: &str,
) -> Option<String> {
    (part == elzevir_app::trail::ProviderPart::OwnNetwork).then(|| {
        t.get(match value {
            "true" => "trail-yes",
            _ => "trail-no",
        })
    })
}
