// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons enter by the institution's sign-in
//! (docs/specs/operations/institutional-login.md, section 5): the offer on the page of a
//! provider, the way there and back from the public site, and the end of a link.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sign_in_providers::{
    Answer, Arrival, Attempt, Brings, FindBy, FlowFailure, Names, Newcomers, PatronLinkError,
    PatronLinkRefusal, PatronOffer, ProviderCommand, ProviderId, ProviderProblem, ProviderRefusal,
    SignInProvider, Unfit,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_web_templates::{
    FindByChoice, I18n, NewcomerPart, OpacLeaving, PatronOfferPart, PatronWay, PlaceChoice,
};
use jiff::Timestamp;
use serde::Deserialize;

use super::attempts::Of;
use super::confirming::{self, Act};
use super::door::{self, Back, NotProved, NotSent};
use super::form::Typed;
use super::{InstitutionalLogin, Said, change, find, gone, open, page, page_of, read};
use crate::patron_login::{current_patron, entered, login_page, return_path, visitor};
use crate::patron_registration::waiting_category;
use crate::security::tokens_match;
use crate::session::OpenedBy;
use crate::staff::{cookie, current_session, expired_cookie, session_cookie, set_cookie};
use crate::{AppState, render};

/// The cookie of the browser of a patron that began an attempt, apart from the staff's.
const COOKIE: &str = "elzevir_conta_entrar";

/// An attempt of a patron that waits for its answer. They wait apart from the staff's, so that
/// no visitor of the public site takes the place of the desk.
#[derive(Clone)]
pub(crate) struct PatronGoing {
    attempt: Attempt,
    purpose: Going,
}

/// What a patron goes to the provider for.
#[derive(Clone)]
pub(super) enum Going {
    /// Entering, to come back to this page.
    In(Option<String>),
    /// Proving again who they are, for an act of the account.
    Confirming(PatronId, Act),
}

/// The connection, when a patron can be sent to a provider and come back.
fn ready(state: &AppState) -> Option<(&InstitutionalLogin, &str)> {
    let login = state.institution.login.as_ref()?;
    let address = state.inner.config.public_address.as_deref()?;
    login.flow.is_some().then_some((login, address))
}

/// The providers the patrons enter by now. None when they cannot be read: the password kept
/// here goes on working.
pub(super) async fn providers(state: &AppState) -> Vec<SignInProvider> {
    let Some((login, _)) = ready(state) else {
        return Vec::new();
    };
    let mut providers = read(login).await.unwrap_or_default();
    providers.retain(SignInProvider::signs_patrons_in);
    providers
}

pub(super) async fn offered(state: &AppState, id: i64) -> Option<SignInProvider> {
    let mut providers = providers(state).await.into_iter();
    providers.find(|provider| provider.id.0 == id)
}

fn return_address(public_address: &str, id: ProviderId) -> String {
    format!("{public_address}/conta/entrar/{id}")
}

/// Where the way to provider `id` begins, leading to `back` in the end.
fn way_of(id: ProviderId, back: Option<&str>, more: &[(&str, &str)]) -> String {
    let asked: Vec<(&str, &str)> = back
        .map(|back| ("voltar", back))
        .into_iter()
        .chain(more.iter().copied())
        .collect();
    let query = serde_urlencoded::to_string(&asked).unwrap_or_default();
    let mark = if query.is_empty() { "" } else { "?" };
    format!("/conta/entrar/{id}/ir{mark}{query}")
}

/// The links of the patrons' sign-in: the name of each provider, and where it begins.
pub(crate) async fn patron_ways(state: &AppState, back: Option<&str>) -> Vec<(String, String)> {
    providers(state)
        .await
        .into_iter()
        .map(|one| (one.entry.name, way_of(one.id, back, &[])))
        .collect()
}

/// How the way there is asked for.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    voltar: String,
    /// Set once the browser was sent to the public address.
    daqui: String,
}

/// `GET /conta/entrar/{id}/ir`: the link of the sign-in page. It changes nothing here.
pub(super) async fn enter_by(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
    parts: Parts,
) -> Response {
    let back = return_path(&asked.voltar).map(str::to_owned);
    if current_patron(&state, &parts.headers).is_some() {
        return Redirect::to(back.as_deref().unwrap_or("/conta")).into_response();
    }
    if let Some(address) = elsewhere(&state, &parts, &asked.daqui) {
        let way = way_of(ProviderId(id), back.as_deref(), &[("daqui", "1")]);
        return Redirect::to(&format!("{address}{way}")).into_response();
    }
    match go(&state, ProviderId(id), Going::In(back.clone()), &parts).await {
        Ok(response) => response,
        Err(key) => refused(&state, key, back).await,
    }
}

/// The public address, when the browser is at another. The provider sends the browser back to
/// that one, where it would come without its cookie, so it goes there first, once: `sent` is
/// set when it did.
pub(super) fn elsewhere<'a>(state: &'a AppState, parts: &Parts, sent: &str) -> Option<&'a str> {
    let (_, address) = ready(state)?;
    (sent.is_empty() && !door::is_at(&parts.headers, address)).then_some(address)
}

/// Sends the browser to provider `id`, for `purpose`; otherwise the words of why not.
pub(super) async fn go(
    state: &AppState,
    id: ProviderId,
    purpose: Going,
    parts: &Parts,
) -> Result<Response, &'static str> {
    let gone = "opac-by-provider-gone";
    let (login, address) = ready(state).ok_or(gone)?;
    let provider = offered(state, id.0).await.ok_or(gone)?;
    let returns_to = return_address(address, provider.id);
    let (begun, browser, now) = door::begun(login, provider, returns_to, false)
        .await
        .map_err(|why| match why {
            NotSent::Failed(failure) => words(&failure),
            NotSent::Broken => "opac-login-unavailable",
        })?;
    let key = begun.attempt.state.clone();
    let of = Of {
        key: &key,
        browser: &browser,
    };
    let until = begun.attempt.until;
    let going = PatronGoing {
        attempt: begun.attempt,
        purpose,
    };
    let attempts = &state.institution.patron_attempts;
    attempts.keep(of, going, visitor(parts), (now, until));
    let mut response = Redirect::to(&begun.address).into_response();
    let secure = state.inner.config.secure_cookies;
    set_cookie(&mut response, &session_cookie(COOKIE, &browser, secure));
    Ok(response)
}

/// The sign-in page of the public site, saying why the institution's sign-in opened nothing.
async fn refused(state: &AppState, key: &'static str, back: Option<String>) -> Response {
    let status = match key {
        "opac-login-unavailable" | "opac-by-provider-down" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNAUTHORIZED,
    };
    login_page(state, (String::new(), back), Some(key), status).await
}

/// The words of `failure` for a patron. What to correct is told by the test, to the library.
fn words(failure: &FlowFailure) -> &'static str {
    match failure {
        FlowFailure::Unreachable
        | FlowFailure::Untrusted
        | FlowFailure::NotPublic
        | FlowFailure::Configuration
        | FlowFailure::OtherIssuer(_)
        | FlowFailure::ClientRefused => "opac-by-provider-down",
        FlowFailure::Ended(code) if code == "access_denied" => "opac-by-provider-denied",
        FlowFailure::Unfit(Unfit::Organization) => "opac-by-provider-other-institution",
        FlowFailure::Ended(_) | FlowFailure::Unfit(_) => "opac-by-provider-unfit",
    }
}

/// `GET /conta/entrar/{id}`: where the provider sends the browser of a patron back to.
pub(super) async fn back(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(back): Query<Back>,
    parts: Parts,
) -> Response {
    let headers = &parts.headers;
    let browser = cookie(headers, COOKIE).unwrap_or_default();
    let now = Timestamp::now();
    let of = Of {
        key: &back.state,
        browser: &browser,
    };
    let going = state.institution.patron_attempts.take(of, now);
    let mut response = match going {
        Some(going) if going.attempt.provider.id.0 == id => {
            let PatronGoing { attempt, purpose } = going;
            match purpose {
                Going::In(page) => match arrive(&state, attempt, back, now).await {
                    Ok((identity, by)) => {
                        entered(&state, identity, Some(by), page.as_deref()).await
                    }
                    Err(key) => refused(&state, key, page).await,
                },
                Going::Confirming(patron, act) => {
                    let came = (back, now);
                    confirming::arrive(&state, headers, attempt, (patron, act), came).await
                }
            }
        }
        // It took too long, was used, or is of another browser.
        _ if current_patron(&state, headers).is_some() => Redirect::to("/conta").into_response(),
        _ => refused(&state, "opac-by-provider-lost", None).await,
    };
    set_cookie(&mut response, &expired_cookie(COOKIE));
    response
}

/// The patron that `attempt` proved, and what opens the session; otherwise the words of why
/// nobody enters.
async fn arrive(
    state: &AppState,
    attempt: Attempt,
    back: Back,
    now: Timestamp,
) -> Result<(elzevir_app::patron_account::PatronIdentity, OpenedBy), &'static str> {
    let unavailable = "opac-login-unavailable";
    let gone = "opac-by-provider-gone";
    let before = attempt.provider.clone();
    let answer = door::end(state, attempt, back, now)
        .await
        .map_err(|why| match why {
            NotProved::Failed(failure) => words(&failure),
            NotProved::Changed => gone,
            NotProved::Broken => unavailable,
        })?;
    // What was changed meanwhile counts: the provider may no longer be offered, or be another.
    let still = offered(state, before.id.0).await;
    if !still.is_some_and(|one| one.entry.proves_as(&before.entry)) {
        return Err(gone);
    }
    let offer = before.for_patrons.clone().ok_or(gone)?;
    let links = Arc::clone(&state.institution.login.as_ref().ok_or(unavailable)?.patrons);
    let by = OpenedBy {
        provider: before.id,
        leaves_at: leave_address(&answer, &before),
    };
    let waiting = match offer.newcomers {
        Newcomers::Ask { .. } => waiting_category(state).await,
        Newcomers::Refuse | Newcomers::Register { .. } => None,
    };
    let arrival = Arrival {
        provider: before.named(),
        offer,
        names: Names::of(&answer.person),
        subject: answer.person.subject,
        number: answer.person.number,
        verified_email: Arrival::verified(answer.person.email),
        at: now,
        waiting,
        today: crate::patrons::today(state),
    };
    match tokio::task::spawn_blocking(move || links.sign_in(arrival)).await {
        Ok(Ok(identity)) => Ok((identity, by)),
        Ok(Err(PatronLinkError::Refused(PatronLinkRefusal::NotFound))) => {
            Err("opac-by-provider-nobody")
        }
        Ok(Err(PatronLinkError::Refused(
            PatronLinkRefusal::ProviderChanged | PatronLinkRefusal::OnlyWay,
        ))) => Err(gone),
        Ok(Err(PatronLinkError::Denied | PatronLinkError::Unavailable)) | Err(_) => {
            Err(unavailable)
        }
    }
}

/// Where the patron also leaves the provider (RP-Initiated Logout 1.0, section 2). No address
/// to come back to goes with it: a provider where that one is not registered would refuse the
/// whole request, and leave the session open.
pub(super) fn leave_address(answer: &Answer, provider: &SignInProvider) -> Option<String> {
    let address = answer.offers.leaves_at.as_deref()?;
    let client = [("client_id", provider.entry.client_id.as_str())];
    let query = serde_urlencoded::to_string(client).ok()?;
    let mark = if address.contains('?') { '&' } else { '?' };
    Some(format!("{address}{mark}{query}"))
}

/// The page after leaving, which goes on to `address` to leave the provider too. A form of
/// this site may not be answered with an address of another, and a page may lead to it.
pub(crate) fn leaving(state: &AppState, address: &str) -> Option<Response> {
    let goes_on = HeaderValue::try_from(format!("0; url={address}")).ok()?;
    let mut response = render(&OpacLeaving {
        t: &state.inner.i18n,
        address,
    });
    response.headers_mut().insert(header::REFRESH, goes_on);
    Some(response)
}

/// The providers that `patron` enters by; none when they cannot be read.
pub(crate) async fn ways_of(state: &AppState, patron: PatronId) -> Vec<PatronWay> {
    let Some(login) = state.institution.login.as_ref() else {
        return Vec::new();
    };
    let links = Arc::clone(&login.patrons);
    let Ok(Ok(links)) = tokio::task::spawn_blocking(move || links.of_patron(patron)).await else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    links
        .into_iter()
        .map(|link| {
            let when = crate::patrons::logged_text(t, &link.linked_at.to_string());
            PatronWay {
                id: link.provider.id.0,
                name: link.provider.name,
                since: t.get_with("staff-link-since", "when", &when),
            }
        })
        .collect()
}

/// Which link to undo.
#[derive(Deserialize)]
pub(super) struct Undoing {
    csrf: String,
    provider: i64,
}

/// `POST /conta/entradas`: the patron undoes their own link (item 30).
pub(super) async fn undo_own(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<Undoing>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match undo(&state, None, session.identity.id, form.provider).await {
        // When this session was opened by it, the page asks to sign in.
        Ok(()) => Redirect::to("/conta?aviso=entrada_desfeita").into_response(),
        Err(response) => *response,
    }
}

/// `POST /equipe/leitores/{id}/entrada`: whoever changes patrons undoes a link (item 30).
pub(super) async fn undo_at_desk(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Undoing>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::EditPatrons) {
        return crate::refusal::lacks(&[Permission::EditPatrons]);
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match undo(
        &state,
        Some(session.identity.id),
        PatronId(id),
        form.provider,
    )
    .await
    {
        Ok(()) => Redirect::to(&format!(
            "/equipe/leitores/{id}/editar?senha=entrada#password-title"
        ))
        .into_response(),
        Err(response) => *response,
    }
}

/// Undoes the links of `patron` at provider `id`, and ends the sessions it opened.
async fn undo(
    state: &AppState,
    staff: Option<StaffId>,
    patron: PatronId,
    id: i64,
) -> Result<(), Box<Response>> {
    let Some(login) = state.institution.login.as_ref() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let links = Arc::clone(&login.patrons);
    let done = tokio::task::spawn_blocking(move || {
        // One that is linked nowhere there was undone before.
        let of = links
            .of_patron(patron)
            .map_err(|_| PatronLinkError::Unavailable)?
            .into_iter()
            .find(|link| link.provider.id.0 == id);
        match of {
            Some(link) => links.unlink(staff, patron, link.provider),
            None => Ok(()),
        }
    })
    .await;
    match done {
        Ok(Ok(())) => {
            state
                .inner
                .patron_sessions
                .end_linked(patron, ProviderId(id));
            Ok(())
        }
        Ok(Err(PatronLinkError::Denied)) => {
            Err(Box::new(crate::refusal::lacks(&[Permission::EditPatrons])))
        }
        Ok(Err(PatronLinkError::Refused(PatronLinkRefusal::OnlyWay))) => Err(Box::new(
            Redirect::to("/conta?aviso=entrada_unica").into_response(),
        )),
        // Renamed at this very moment: asking again does it.
        Ok(Err(PatronLinkError::Refused(_))) => Err(Box::new(StatusCode::CONFLICT.into_response())),
        Ok(Err(PatronLinkError::Unavailable)) | Err(_) => {
            Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))
        }
    }
}

/// What the page of `provider` says of its offer to the patrons, with the form as `typed`.
pub(super) async fn part_of(
    state: &AppState,
    login: &InstitutionalLogin,
    provider: &SignInProvider,
    typed: Option<OfferTyped>,
) -> PatronOfferPart {
    let t = &state.inner.i18n;
    let (links, id) = (Arc::clone(&login.patrons), provider.id);
    let counts = tokio::task::spawn_blocking(move || {
        let found = FindBy::ALL.map(|way| (way, links.found_by(way).unwrap_or(0)));
        (links.patrons_at(id).unwrap_or(0), found)
    })
    .await;
    let (linked, found) = counts.unwrap_or((0, FindBy::ALL.map(|way| (way, 0))));
    let refused = typed.is_some();
    let typed = typed.unwrap_or_else(|| OfferTyped::of(provider.for_patrons.as_ref()));
    let newcomers = newcomer_part(state, &typed).await;
    let address = state.inner.config.public_address.as_deref();
    let only = crate::policy_in_force::read_opac(state)
        .await
        .is_ok_and(|policy| policy.patrons_by_institution_only().value);
    PatronOfferPart {
        only,
        action: format!("{}/leitores", page_of(id)),
        offered: provider.for_patrons.is_some(),
        in_force: provider.signs_patrons_in() && address.is_some(),
        tested: provider.tested_at.is_some(),
        return_address: address.map(|address| return_address(address, id)),
        choices: found
            .into_iter()
            .map(|(way, count)| FindByChoice {
                value: way.as_str(),
                name: t.get(name_of(way)),
                found: t.get_numbers("signin-patrons-found", &[("count", u64::from(count))]),
                chosen: typed.achar == way.as_str(),
            })
            .collect(),
        field: typed.campo,
        wrong_field: refused && typed.wrong == Wrong::Field,
        newcomers,
        linked: (linked > 0)
            .then(|| t.get_numbers("signin-patrons-linked", &[("count", u64::from(linked))])),
    }
}

/// The lines of the History about an offer, from what [`PatronOffer::told`] put apart; an
/// offer taken back tells nothing more.
pub(crate) fn offer_said(t: &I18n, told: &str, said: impl Fn(&[(&str, &str)]) -> String) -> String {
    let mut parts = told.splitn(4, ' ');
    let mut part = || parts.next().unwrap_or_default();
    let (how, newcomers, brings, field) = (part(), part(), part(), part());
    if how.is_empty() {
        return said(&[("how", "off"), ("field", "")]);
    }
    let offered = said(&[("how", how), ("field", field)]);
    let newcomers = t.get_with("trail-sign-in-newcomers", "newcomers", newcomers);
    let brings = t.get_with("trail-sign-in-brings", "brings", brings);
    format!("{offered}. {newcomers} {brings}")
}

/// The part of the form about who has no record, and about what each sign-in brings.
async fn newcomer_part(state: &AppState, typed: &OfferTyped) -> NewcomerPart {
    let (catalog, desk) = (Arc::clone(&state.inner.opac.catalog), state.patrons.clone());
    let places = tokio::task::spawn_blocking(move || {
        let branches = catalog.codes().map(|codes| codes.branches);
        let categories = desk.map(|desk| desk.categories().unwrap_or_default());
        (branches.unwrap_or_default(), categories.unwrap_or_default())
    })
    .await;
    let (branches, categories) = places.unwrap_or_default();
    let place = |id: i64, name: String, chosen: &str| PlaceChoice {
        id,
        name,
        chosen: chosen == id.to_string(),
    };
    NewcomerPart {
        chosen: typed.sem_cadastro.clone(),
        branches: branches
            .into_iter()
            .map(|branch| place(branch.id.0, branch.name, &typed.unidade))
            .collect(),
        categories: categories
            .into_iter()
            .map(|category| place(category.id.0, category.name, &typed.categoria))
            .collect(),
        waiting: waiting_category(state).await.is_some(),
        wrong: typed.wrong == Wrong::Place,
        names: !typed.traz_nomes.is_empty(),
        email: !typed.traz_email.is_empty(),
    }
}

/// The key of what a way of finding a patron is called.
const fn name_of(way: FindBy) -> &'static str {
    match way {
        FindBy::ExternalId => "signin-find-external-id",
        FindBy::CardNumber => "signin-find-card-number",
        FindBy::Email => "signin-find-email",
    }
}

/// The offer to the patrons as the form sends it.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub(super) struct OfferTyped {
    csrf: String,
    row_version: i64,
    /// `sim`, or `nao` to take it back.
    leitores: String,
    /// The name of a [`FindBy`].
    achar: String,
    /// The field of the provider that has the number.
    campo: String,
    /// The name of a [`Newcomers`].
    sem_cadastro: String,
    /// The branch and the category of the new records, blank where none is chosen.
    unidade: String,
    categoria: String,
    /// What each sign-in brings, when it is ticked.
    traz_nomes: String,
    traz_email: String,
    /// What was refused of it.
    #[serde(skip)]
    wrong: Wrong,
}

/// The part of the form of an offer that was refused.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    #[default]
    Nothing,
    Field,
    Place,
}

impl OfferTyped {
    fn of(offer: Option<&PatronOffer>) -> Self {
        let recommended = FindBy::ExternalId.as_str();
        let newcomers = offer.map_or(Newcomers::Refuse, |offer| offer.newcomers);
        let brings = offer.map_or_else(Brings::default, |offer| offer.brings);
        let ticked = |on: bool| if on { "sim" } else { "" }.to_owned();
        Self {
            sem_cadastro: newcomers.as_str().to_owned(),
            unidade: newcomers
                .branch()
                .map_or_else(String::new, |branch| branch.0.to_string()),
            categoria: newcomers
                .category()
                .map_or_else(String::new, |category| category.0.to_string()),
            traz_nomes: ticked(brings.names),
            traz_email: ticked(brings.email),
            achar: offer
                .map_or(recommended, |offer| offer.find_by.as_str())
                .to_owned(),
            campo: offer
                .and_then(|offer| offer.field.clone())
                .unwrap_or_default(),
            ..Self::default()
        }
    }
}

impl OfferTyped {
    /// The offer that the form makes; what is wrong with it otherwise, and `None` for a form
    /// that no page of this server has.
    fn offer(&self, waits: bool) -> Option<Result<Option<PatronOffer>, (&'static str, Wrong)>> {
        match self.leitores.as_str() {
            "nao" => return Some(Ok(None)),
            "sim" => {}
            _ => return None,
        }
        let find_by = FindBy::parse(&self.achar)?;
        // Whoever leaves it out says nothing of who has no record, which is to refuse them.
        let chosen = match self.sem_cadastro.as_str() {
            "" => Newcomers::Refuse.as_str(),
            chosen @ ("refuse" | "ask" | "register") => chosen,
            _ => return None,
        };
        let branch = self.unidade.parse().ok().map(BranchId);
        let category = self.categoria.parse().ok().map(PatronCategoryId);
        let newcomers = Newcomers::of(chosen, branch, category);
        Some(match newcomers {
            None => Err(("signin-refused-newcomer-place", Wrong::Place)),
            Some(Newcomers::Ask { .. }) if !waits => {
                Err(("signin-refused-no-waiting-category", Wrong::Place))
            }
            Some(newcomers) => Ok(Some(PatronOffer {
                find_by,
                field: Some(self.campo.clone()),
                newcomers,
                brings: Brings {
                    names: !self.traz_nomes.is_empty(),
                    email: !self.traz_email.is_empty(),
                },
            })),
        })
    }
}

/// `POST /equipe/admin/login-da-instituicao/{id}/leitores` (items 26, 39 and 43).
pub(super) async fn offer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(typed): Form<OfferTyped>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let waits = waiting_category(&state).await.is_some();
    let Some(offer) = typed.offer(waits) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = ProviderId(id);
    let mistaken = |wrong| {
        Some(OfferTyped {
            wrong,
            ..typed.clone()
        })
    };
    let (why, kept) = match offer {
        Err((why, wrong)) => (why, mistaken(wrong)),
        Ok(offer) => {
            let command = ProviderCommand::OfferToPatrons {
                id,
                row_version: typed.row_version,
                offer,
            };
            match change(&login, &session, command, None).await {
                Ok(Ok(_)) => {
                    let done = format!("{}?salvo=leitores#leitores", page_of(id));
                    return Redirect::to(&done).into_response();
                }
                Ok(Err(ProviderRefusal::Gone)) => return gone(),
                Ok(Err(ProviderRefusal::NotTested)) => ("signin-patrons-refused-not-tested", None),
                Ok(Err(ProviderRefusal::Invalid(ProviderProblem::PatronField))) => {
                    ("signin-refused-patron-field", mistaken(Wrong::Field))
                }
                Ok(Err(ProviderRefusal::Invalid(ProviderProblem::NewcomerPlace))) => {
                    ("signin-refused-newcomer-place", mistaken(Wrong::Place))
                }
                Ok(Err(_)) => ("signin-not-offered", None),
                Err(response) => return *response,
            }
        }
    };
    match find(&login, id.0).await {
        Ok(Some(now)) => {
            let said = Said {
                refused: Some(state.inner.i18n.get(why)),
                patron_offer: kept,
                ..Said::default()
            };
            page(&state, &session, &login, Some(&now), &Typed::of(&now), said).await
        }
        Ok(None) => gone(),
        Err(response) => *response,
    }
}
