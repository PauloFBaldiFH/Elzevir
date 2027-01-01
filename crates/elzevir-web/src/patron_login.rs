// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron signing in to the OPAC, their session and their account page
//! (docs/specs/opac/patron-account.md, items 5 to 12).

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Form;
use axum::extract::{Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::identity::{IdentityProvider, Proof};
use elzevir_app::patron_account::{PatronIdentity, PatronLoginRefused};
use elzevir_app::sign_in_guard::Origin;
use elzevir_domain::opac_policy::SignInWith;
use elzevir_domain::patron::{Cpf, PatronId};
use elzevir_web_templates::{OpacLogin, PatronPanel};
use serde::Deserialize;

use crate::institutional_login::refuses_patron_password;
use crate::security::{random_token, tokens_match};
use crate::session::{Live, OpenedBy};
use crate::staff::{cookie, expired_cookie, session_cookie, set_cookie};
use crate::{AppState, render};

/// The patron's session cookie, apart from the staff's (spec, item 9).
const SESSION_COOKIE: &str = "elzevir_patron";
/// The anti-forgery cookie of the sign-in form.
const LOGIN_CSRF_COOKIE: &str = "elzevir_patron_csrf";

/// A patron session ends after this long without use (spec, item 9).
pub(crate) const PATRON_IDLE: Duration = Duration::from_mins(30);
/// An API token ends this long after it was given, however much it is used
/// (docs/specs/opac/api.md, item 9).
pub(crate) const TOKEN_LONGEST: Duration = Duration::from_hours(12);

/// Refusals in a row that lock a card for the place they come from (spec, item 7).
const MAX_FAILURES: u32 = 5;
/// How many places' worth of refusals lock a card for everybody (spec, item 7).
const PLACES: u32 = 4;
/// How long the refusals count, and how long a card stays locked.
pub(crate) const WINDOW: Duration = Duration::from_mins(15);
/// Most cards followed at once, so that random card numbers cannot fill memory.
const MAX_FOLLOWED: usize = 10_000;
/// Refusals from one address, for any card, that make the address wait (spec, item 7a). Many
/// people may share one, as in a school, so it is far above what they mistype in a window.
const MOST_FROM_AN_ADDRESS: u32 = 100;

/// The longest address the sign-in leads back to.
const MAX_RETURN: usize = 2_048;

/// `path` when the sign-in may lead back to it: a page of the patron's account or of a
/// catalog only for who signed in, written only with the characters our own addresses use,
/// so that the parameter cannot send the patron to another site
/// (docs/specs/opac/lists.md, item 19; docs/specs/opac/closed-catalog.md, item 4).
pub(crate) fn return_path(path: &str) -> Option<&str> {
    let ours = (path.starts_with("/conta/") || crate::opac_closed::is_catalog_page(path))
        && path.len() <= MAX_RETURN
        && path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/?=&%+._-".contains(&byte));
    ours.then_some(path)
}

/// The sign-in page, which leads back to `path` afterwards when it may (item 19).
pub(crate) fn sign_in_then(path: &str) -> Response {
    match return_path(path) {
        Some(path) => {
            let query = serde_urlencoded::to_string([("voltar", path)]).unwrap_or_default();
            Redirect::to(&format!("/conta/entrar?{query}")).into_response()
        }
        None => Redirect::to("/conta/entrar").into_response(),
    }
}

/// Refusals counted, and the moment they are remembered from.
type Tally = (u32, Instant);

/// Leaves room in `counts` for one more, when there are as many as are followed: what ended
/// goes first, and then the smallest count, the oldest of its size.
fn make_room<K: Clone + Eq + Hash>(counts: &mut HashMap<K, Tally>, now: Instant) {
    if counts.len() < MAX_FOLLOWED {
        return;
    }
    counts.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
    if counts.len() < MAX_FOLLOWED {
        return;
    }
    let least = counts
        .iter()
        .min_by_key(|(_, tally)| **tally)
        .map(|(key, _)| key.clone());
    if let Some(least) = least {
        counts.remove(&least);
    }
}

/// Takes one refusal back from the count of `key`.
fn take_back<K: Eq + Hash>(counts: &mut HashMap<K, Tally>, key: &K) {
    if let Some((count, _)) = counts.get_mut(key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            counts.remove(key);
        }
    }
}

/// Where a try of a card comes from. Each place has its own count, so that who mistypes a
/// card on purpose does not keep its owner out (spec, item 7).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Place {
    /// The network address of the visitor, or nothing when it is not known.
    Network(Origin),
    /// A session of the card's owner, already open.
    Session,
    /// The request of a link to choose a new password.
    Recovery,
}

impl Place {
    /// What the tries of `card` from here are counted under, apart from the card's own count;
    /// `None` when they count for the card alone.
    fn of(self, card: &str) -> Option<Tried> {
        let here = match self {
            Self::Network(from) => Tries::Network(network(from)?),
            Self::Session => Tries::Session,
            Self::Recovery => Tries::Recovery,
        };
        Some((card.to_owned(), here))
    }
}

/// Whose tries of a card a count is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tries {
    Everybody,
    Network(IpAddr),
    Session,
    Recovery,
}

/// What a count of refusals is of.
type Tried = (String, Tries);

/// The count of `card` that sums every place.
fn everybody(card: &str) -> Tried {
    (card.to_owned(), Tries::Everybody)
}

/// Refused sign-ins by card number, in memory (spec, item 7).
pub(crate) struct Attempts {
    failures: Mutex<HashMap<Tried, Tally>>,
    /// Refusals that start the wait.
    most: AtomicU32,
}

impl Default for Attempts {
    fn default() -> Self {
        Self {
            failures: Mutex::default(),
            most: AtomicU32::new(MAX_FAILURES),
        }
    }
}

impl Attempts {
    /// Counts that start the wait at the `wrong`th refusal.
    pub(crate) fn of(wrong: u32) -> Self {
        let attempts = Self::default();
        attempts.wait_after(wrong);
        attempts
    }

    /// Starts the wait at the `wrong`th refusal; the counts already kept go on.
    pub(crate) fn wait_after(&self, wrong: u32) {
        self.most.store(wrong, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Tried, Tally>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn locks(&self, (count, last): &Tally, now: Instant) -> bool {
        *count >= self.most.load(Ordering::Relaxed) && now.duration_since(*last) < WINDOW
    }

    /// Whether `card` is locked at `now`.
    pub(crate) fn locked(&self, card: &str, now: Instant) -> bool {
        self.lock()
            .get(&everybody(card))
            .is_some_and(|tally| self.locks(tally, now))
    }

    /// Counts a try of `card` at `now`, before its password is checked; `false`, and nothing
    /// counted, when the card is locked. A try that was not refused is taken back with
    /// [`Self::succeeded_from`] or [`Self::unjudged`].
    pub(crate) fn begin(&self, card: &str, now: Instant) -> bool {
        let card = everybody(card);
        let mut failures = self.lock();
        if failures
            .get(&card)
            .is_some_and(|tally| self.locks(tally, now))
        {
            return false;
        }
        Self::count(&mut failures, card, now);
        true
    }

    /// The try counted for `card` had no answer about its password.
    #[cfg(test)]
    fn unjudged(&self, card: &str) {
        take_back(&mut self.lock(), &everybody(card));
    }

    /// Counts a try of `card` from `place` at `now`, as [`Self::begin`] does: for the place,
    /// which waits by itself, and for the card, which waits for everybody only after the
    /// refusals of several places. A place that is not known counts for the card alone.
    pub(crate) fn begin_from(&self, card: &str, place: Place, now: Instant) -> bool {
        let Some(here) = place.of(card) else {
            return self.begin(card, now);
        };
        let most = self.most.load(Ordering::Relaxed);
        let mut failures = self.lock();
        let card = everybody(card);
        let waits = |key: &Tried, most: u32| {
            failures
                .get(key)
                .is_some_and(|(count, last)| *count >= most && now.duration_since(*last) < WINDOW)
        };
        if waits(&here, most) || waits(&card, most.saturating_mul(PLACES)) {
            return false;
        }
        Self::count(&mut failures, here, now);
        Self::count(&mut failures, card, now);
        true
    }

    /// The try counted for `card` from `place` had no answer about its password.
    pub(crate) fn unjudged_from(&self, card: &str, place: Place) {
        let mut failures = self.lock();
        for key in place.of(card).into_iter().chain([everybody(card)]) {
            take_back(&mut failures, &key);
        }
    }

    /// Clears the refusals of `card`, its own and those from `place`, after a sign-in there.
    pub(crate) fn succeeded_from(&self, card: &str, place: Place) {
        let mut failures = self.lock();
        if let Some(here) = place.of(card) {
            failures.remove(&here);
        }
        failures.remove(&everybody(card));
    }

    /// Counts one refusal of `card` at `now`.
    pub(crate) fn failed(&self, card: &str, now: Instant) {
        Self::count(&mut self.lock(), everybody(card), now);
    }

    fn count(failures: &mut HashMap<Tried, Tally>, tried: Tried, now: Instant) {
        if !failures.contains_key(&tried) {
            make_room(failures, now);
        }
        let entry = failures.entry(tried).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        *entry = (entry.0.saturating_add(1), now);
    }
}

/// What `from` is counted under: a home has a whole range of IPv6 addresses, which count as
/// one.
pub(crate) fn network(from: Origin) -> Option<IpAddr> {
    Some(match from? {
        IpAddr::V6(address) => IpAddr::V6(Ipv6Addr::from(u128::from(address) >> 64 << 64)),
        address @ IpAddr::V4(_) => address,
    })
}

/// Refused sign-ins of patrons by the network address they come from, whatever the card
/// (spec, item 7a), beside the count of each card.
#[derive(Default)]
pub(crate) struct Addresses(Mutex<HashMap<IpAddr, Tally>>);

impl Addresses {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, Tally>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a try that comes `from` an address at `now`, before it is checked; `false`, and
    /// nothing counted, while the address waits. A count is of one window, from its first
    /// refusal on, so the mistakes of a day in a busy place do not add up.
    fn begin(&self, from: Origin, now: Instant) -> bool {
        let Some(place) = network(from) else {
            return true;
        };
        let mut counts = self.lock();
        if !counts.contains_key(&place) {
            make_room(&mut counts, now);
        }
        let entry = counts.entry(place).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        if entry.0 >= MOST_FROM_AN_ADDRESS {
            return false;
        }
        entry.0 = entry.0.saturating_add(1);
        true
    }

    /// The try counted for `from` was not refused.
    fn not_refused(&self, from: Origin) {
        if let Some(place) = network(from) {
            take_back(&mut self.lock(), &place);
        }
    }
}

/// Whether `address` is of this computer or of a network of its own, and not of the internet.
fn is_local(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            // The range the carriers and the private networks over the internet share.
            let [first, second, ..] = address.octets();
            let is_shared = first == 100 && second & 0xC0 == 64;
            address.is_loopback() || address.is_private() || address.is_link_local() || is_shared
        }
        IpAddr::V6(address) => {
            address.is_loopback() || address.is_unique_local() || address.is_unicast_link_local()
        }
    }
}

/// Where a visitor is, for counts alone; `None` when it is not known, and then nothing is
/// counted (spec, item 7a).
///
/// It is the address of the connection. When the connection is of a local network and says
/// that it passes the visit on, it is a tunnel or a server of the library, shared by everyone,
/// and the visitor is the last address it wrote in `X-Forwarded-For`: what comes before that
/// one the visitor may have written. The header is believed only here, where the worst that a
/// false one does is a count under another address, and never from the internet.
pub(crate) fn visitor(parts: &Parts) -> Origin {
    let peer = crate::staff::origin(parts)?;
    if !is_local(peer) {
        return Some(peer);
    }
    let said = parts.headers.get_all("x-forwarded-for").iter().next_back();
    match said {
        Some(said) => {
            let last = said.to_str().ok()?.rsplit(',').next()?.trim();
            last.parse::<IpAddr>().ok().map(|last| last.to_canonical())
        }
        None if peer.is_loopback() || crate::opac_closed::passed_on(&parts.headers) => None,
        None => Some(peer),
    }
}

/// The signed-in patron of this request, if any.
pub(crate) fn current_patron(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<Live<PatronIdentity>> {
    let id = cookie(headers, SESSION_COOKIE)?;
    state.inner.patron_sessions.touch(&id)
}

/// The id of the patron session the request carries, live or not.
pub(crate) fn session_id(headers: &HeaderMap) -> Option<String> {
    cookie(headers, SESSION_COOKIE)
}

/// Ends what the password of `patron` opened, on the site and in applications, after another
/// one took its place; `keep` is the session on the site that changed it (item 63). Without a
/// patron, everybody signs in again.
pub(crate) fn password_replaced(state: &AppState, patron: Option<PatronId>, keep: Option<&str>) {
    state.inner.patron_sessions.end_of(patron, keep);
    state.inner.api_tokens.end_of(patron, None);
}

/// Pages with a patron's data are never stored by a cache (spec, item 11).
pub(crate) fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The "Patron account" panel for this request, and the sign-in cookie it needs.
pub(crate) async fn panel(state: &AppState, headers: &HeaderMap) -> (PatronPanel, Option<String>) {
    if !state.inner.i18n.portal().accounts {
        return (PatronPanel::Absent, None);
    }
    if state.accounts.is_none() {
        return (PatronPanel::Soon, None);
    }
    if let Some(session) = current_patron(state, headers) {
        let panel = PatronPanel::SignedIn {
            greeting: session.identity.greeting,
            csrf: session.csrf,
            savings: None,
        };
        return (panel, None);
    }
    sign_in_panel(state, String::new(), None, None).await
}

async fn sign_in_panel(
    state: &AppState,
    card: String,
    error: Option<&'static str>,
    back: Option<String>,
) -> (PatronPanel, Option<String>) {
    match random_token() {
        Ok(csrf) => (
            PatronPanel::SignIn {
                csrf: csrf.clone(),
                card,
                error,
                ways: crate::institutional_login::patron_ways(state, back.as_deref()).await,
                back,
                recovery: crate::patron_recovery::recovery(state).is_some(),
                registration: crate::patron_registration::offered(state),
            },
            Some(csrf),
        ),
        Err(_) => (PatronPanel::Soon, None),
    }
}

/// A new token for a patron form without a session, which [`with_panel_cookie`] sets.
pub(crate) fn form_token() -> Option<String> {
    random_token().ok()
}

/// Whether `csrf` is the token of the patron form cookie.
pub(crate) fn form_token_matches(headers: &HeaderMap, csrf: &str) -> bool {
    let expected = cookie(headers, LOGIN_CSRF_COOKIE).unwrap_or_default();
    !expected.is_empty() && tokens_match(&expected, csrf)
}

/// Sends the panel's page with its cookie and no caching.
pub(crate) fn with_panel_cookie(
    state: &AppState,
    response: Response,
    csrf: Option<&str>,
) -> Response {
    let mut response = no_store(response);
    if let Some(csrf) = csrf {
        set_cookie(
            &mut response,
            &session_cookie(LOGIN_CSRF_COOKIE, csrf, state.inner.config.secure_cookies),
        );
    }
    response
}

/// The sign-in page, with what was typed and where it leads back to, saying why nobody
/// entered.
pub(crate) async fn login_page(
    state: &AppState,
    (card, back): (String, Option<String>),
    error: Option<&'static str>,
    status: StatusCode,
) -> Response {
    let (panel, csrf) = sign_in_panel(state, card, error, back).await;
    let mut response = render(&OpacLogin {
        t: &state.inner.i18n,
        panel,
    });
    *response.status_mut() = status;
    with_panel_cookie(state, response, csrf.as_deref())
}

/// Query string of the sign-in page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LoginParams {
    /// The page of the account to come back to (item 19).
    #[serde(default)]
    voltar: String,
}

/// `GET /conta/entrar`.
pub(crate) async fn login_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<LoginParams>,
) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let back = return_path(&params.voltar).map(str::to_owned);
    if current_patron(&state, &headers).is_some() {
        return Redirect::to(back.as_deref().unwrap_or("/conta")).into_response();
    }
    login_page(&state, (String::new(), back), None, StatusCode::OK).await
}

/// Fields of the sign-in form.
#[derive(Deserialize)]
pub(crate) struct LoginFields {
    csrf: String,
    card: String,
    password: String,
    /// The page of the account to come back to (item 19).
    #[serde(default)]
    voltar: String,
}

/// Why a sign-in failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotSignedIn {
    /// Too many refusals of what was typed, or from the address (spec, items 7 and 7a).
    Locked,
    /// The pair is wrong, or stands for a card that is locked (item 5a).
    Invalid,
    /// The accounts did not answer.
    Unavailable,
}

/// What the refusals of `typed` are counted under: one text for the ways of writing the same
/// address or ID number (item 5a).
fn counted_as(typed: &str, with: SignInWith) -> String {
    if with.email() && typed.contains('@') {
        return typed.to_lowercase();
    }
    match Cpf::parse(typed) {
        Ok(cpf) if with.id_number() => cpf.digits().to_owned(),
        _ => typed.to_owned(),
    }
}

/// The patron of the pair, by the page of the OPAC or by the API (items 5a, 6, 7 and 7a).
///
/// The refusals count for what was typed and for the card it stands for, so an address and
/// an ID number give no more tries than the card. A card locked by another way of writing it
/// answers as a wrong pair: "locked" at the first try would tell that the address has a card.
///
/// Koha: `C4::Auth::checkpw`, which counts in `borrowers.login_attempts` and locks the card
/// for good after `FailedLoginAttempts`, off unless the library sets it. It has no count by
/// address.
pub(crate) async fn checked(
    state: &AppState,
    typed: &str,
    password: String,
    from: Origin,
) -> Result<PatronIdentity, NotSignedIn> {
    let with = state.inner.i18n.portal().sign_in_with;
    let (attempts, addresses) = (&state.inner.attempts, &state.inner.patron_addresses);
    let counted = counted_as(typed, with);
    let place = Place::Network(from);
    // The address first: while it waits, it adds no card to the ones followed.
    if !addresses.begin(from, Instant::now()) {
        return Err(NotSignedIn::Locked);
    }
    if !attempts.begin_from(&counted, place, Instant::now()) {
        addresses.not_refused(from);
        return Err(NotSignedIn::Locked);
    }
    // Argon2 and the lookups are blocking work.
    let (accounts, identities) = (state.accounts.clone(), state.identities());
    let (name, shared) = (typed.to_owned(), Arc::clone(&state.inner));
    let answer = tokio::task::spawn_blocking(move || {
        let behind = match accounts {
            Some(accounts) if with != SignInWith::CardNumber => {
                accounts.card_behind(&name, with).map_err(drop)?
            }
            _ => None,
        };
        // The password is checked even for a locked card, which would answer sooner.
        let open = behind
            .as_ref()
            .is_none_or(|card| shared.attempts.begin_from(card, place, Instant::now()));
        let found = identities.patron(Proof::Password {
            name: behind.as_deref().unwrap_or(&name),
            password: &password,
        });
        Ok::<_, ()>((behind.filter(|_| open), open, found))
    })
    .await;
    let unjudged = |card: Option<&String>| {
        addresses.not_refused(from);
        attempts.unjudged_from(&counted, place);
        if let Some(card) = card {
            attempts.unjudged_from(card, place);
        }
        Err(NotSignedIn::Unavailable)
    };
    match answer {
        Ok(Ok((card, true, Ok(identity)))) => {
            addresses.not_refused(from);
            attempts.succeeded_from(&counted, place);
            if let Some(card) = &card {
                attempts.succeeded_from(card, place);
            }
            Ok(identity)
        }
        Ok(Ok((card, _, Err(PatronLoginRefused::Unavailable(_))))) => unjudged(card.as_ref()),
        Ok(Ok(_)) => Err(NotSignedIn::Invalid),
        Ok(Err(())) | Err(_) => unjudged(None),
    }
}

/// `POST /conta/entrar`.
pub(crate) async fn log_in_patron(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<LoginFields>,
) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !form_token_matches(&parts.headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let card = form.card.trim().to_owned();
    let back = return_path(&form.voltar).map(str::to_owned);
    let from = visitor(&parts);
    let identity = match checked(&state, &card, form.password, from).await {
        Ok(identity) => {
            // Told only to who has the password, so nobody learns of a patron by it.
            let refused = match refuses_patron_password(&state, identity.id).await {
                Some(false) => None,
                Some(true) => Some(("opac-login-by-institution", StatusCode::UNAUTHORIZED)),
                None => Some(("opac-login-unavailable", StatusCode::SERVICE_UNAVAILABLE)),
            };
            if let Some((error, status)) = refused {
                return login_page(&state, (card, back), Some(error), status).await;
            }
            identity
        }
        Err(refused) => {
            let (error, status) = match refused {
                NotSignedIn::Locked => ("opac-login-locked", StatusCode::TOO_MANY_REQUESTS),
                NotSignedIn::Invalid => (
                    state.inner.i18n.portal().sign_in_refused(),
                    StatusCode::UNAUTHORIZED,
                ),
                NotSignedIn::Unavailable => {
                    ("opac-login-unavailable", StatusCode::SERVICE_UNAVAILABLE)
                }
            };
            return login_page(&state, (card, back), Some(error), status).await;
        }
    };
    entered(&state, identity, None, back.as_deref()).await
}

/// Opens the session of `identity`, by the institution's sign-in or by a password, and leads
/// to the page asked for before.
pub(crate) async fn entered(
    state: &AppState,
    identity: PatronIdentity,
    by: Option<OpenedBy>,
    back: Option<&str>,
) -> Response {
    let patron = identity.id;
    let Ok(id) = state.inner.patron_sessions.start_by(identity, None, by) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    };
    count(state, patron).await;
    let mut response = Redirect::to(back.unwrap_or("/conta")).into_response();
    set_cookie(
        &mut response,
        &session_cookie(SESSION_COOKIE, &id, state.inner.config.secure_cookies),
    );
    set_cookie(&mut response, &expired_cookie(LOGIN_CSRF_COOKIE));
    response
}

/// Counts the sign-in for the reports of the library, without keeping who.
async fn count(state: &AppState, patron: PatronId) {
    let (Some(accounts), day) = (state.accounts.clone(), crate::patrons::today(state)) else {
        return;
    };
    // A count that cannot be written is given up: a busy store does not keep a patron out.
    let _uncounted = tokio::task::spawn_blocking(move || accounts.count_sign_in(patron, day)).await;
}

/// Fields of the sign-out button.
#[derive(Deserialize)]
pub(crate) struct LogoutFields {
    csrf: String,
}

/// Ends the session of the request and goes to the public search; or to the institution's
/// sign-in that opened it, when that one ends its own session too.
pub(crate) fn signed_out(state: &AppState, headers: &HeaderMap) -> Response {
    let leaves_at =
        cookie(headers, SESSION_COOKIE).and_then(|id| state.inner.patron_sessions.leave(&id));
    let mut response = leaves_at
        .and_then(|address| crate::institutional_login::leaving(state, &address))
        .unwrap_or_else(|| Redirect::to("/").into_response());
    set_cookie(&mut response, &expired_cookie(SESSION_COOKIE));
    response
}

/// `POST /conta/sair`.
pub(crate) async fn log_out_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LogoutFields>,
) -> Response {
    let Some(id) = cookie(&headers, SESSION_COOKIE) else {
        return Redirect::to("/").into_response();
    };
    match state.inner.patron_sessions.touch(&id) {
        Some(session) if tokens_match(&session.csrf, &form.csrf) => signed_out(&state, &headers),
        Some(_) => (StatusCode::FORBIDDEN, "invalid form token").into_response(),
        None => Redirect::to("/").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_refusals_lock_a_card_for_the_window_and_a_sign_in_clears_them() {
        let attempts = Attempts::default();
        let start = Instant::now();
        for _ in 0..4 {
            attempts.failed("0042", start);
        }
        assert!(!attempts.locked("0042", start));
        attempts.failed("0042", start);
        assert!(attempts.locked("0042", start));
        assert!(!attempts.locked("0043", start));
        assert!(!attempts.locked("0042", start + WINDOW));
        attempts.succeeded_from("0042", Place::Network(None));
        assert!(!attempts.locked("0042", start));
        // Refusals older than the window start the count again.
        for _ in 0..4 {
            attempts.failed("0044", start);
        }
        attempts.failed("0044", start + WINDOW);
        assert!(!attempts.locked("0044", start + WINDOW));

        // The library chose two.
        attempts.wait_after(2);
        attempts.failed("0045", start);
        assert!(!attempts.locked("0045", start));
        attempts.failed("0045", start);
        assert!(attempts.locked("0045", start));
    }

    #[test]
    fn who_mistypes_a_card_on_purpose_does_not_keep_its_owner_out() {
        let attempts = Attempts::default();
        let start = Instant::now();
        let from = |last: u8| Place::Network(Some(IpAddr::from([192, 0, 2, last])));
        let tries = |place, times: u32| {
            (0..times)
                .filter(|_| attempts.begin_from("0042", place, start))
                .count()
        };
        assert_eq!(tries(from(1), 50), 5);
        // The owner, at home, in an open session, and asking for a new password.
        assert_eq!(tries(from(2), 1), 1);
        assert_eq!(tries(Place::Session, 1), 1);
        assert_eq!(tries(Place::Recovery, 1), 1);
        // A guess spread over many places still ends, for everybody.
        let spread: usize = (3..100).map(|last| tries(from(last), 5)).sum();
        assert_eq!(spread, 12);
        assert_eq!(tries(from(200), 1), 0);
        assert!(attempts.begin_from("0042", from(200), start + WINDOW));
        // Where the place is not known, the card waits as it always did.
        assert_eq!(
            (0..50)
                .filter(|_| attempts.begin_from("0043", Place::Network(None), start))
                .count(),
            5
        );
    }

    #[test]
    fn a_sign_in_clears_the_place_and_a_try_without_an_answer_gives_both_back() {
        let attempts = Attempts::default();
        let start = Instant::now();
        let home = Place::Network(Some(IpAddr::from([192, 0, 2, 1])));
        for _ in 0..4 {
            assert!(attempts.begin_from("0042", home, start));
        }
        attempts.unjudged_from("0042", home);
        assert_eq!(attempts.lock()[&everybody("0042")].0, 3);
        attempts.succeeded_from("0042", home);
        assert!(attempts.lock().is_empty());
    }

    #[test]
    fn the_counts_near_the_limit_are_the_last_to_be_forgotten() {
        let attempts = Attempts::default();
        let start = Instant::now();
        for number in 0..MAX_FOLLOWED {
            attempts.failed(&format!("one-{number}"), start);
        }
        for _ in 0..5 {
            assert!(attempts.begin("0042", start));
        }
        assert!(!attempts.begin("0042", start));
        for number in 0..MAX_FOLLOWED {
            attempts.failed(&format!("another-{number}"), start);
        }
        assert!(attempts.locked("0042", start));
        assert_eq!(attempts.lock().len(), MAX_FOLLOWED);
        assert!(!attempts.locked("0042", start + WINDOW));
    }

    #[test]
    fn a_try_counts_before_its_answer() {
        let attempts = Attempts::default();
        let start = Instant::now();
        // None of them has an answer yet.
        let checked = (0..50).filter(|_| attempts.begin("0042", start)).count();
        assert_eq!(checked, 5);
        // One that had no answer about the password gives its place back.
        attempts.unjudged("0042");
        assert!(attempts.begin("0042", start));
        assert!(!attempts.begin("0042", start));
        attempts.succeeded_from("0042", Place::Network(None));
        attempts.unjudged("0042");
        assert!(attempts.lock().is_empty());
    }

    #[test]
    fn an_address_waits_after_a_hundred_refusals_in_one_window() {
        let addresses = Addresses::default();
        let start = Instant::now();
        let from = |address: &str| Some(address.parse().unwrap());
        let refused = |address: &str, times: u32, at: Instant| {
            (0..times)
                .filter(|_| addresses.begin(from(address), at))
                .count()
        };
        assert_eq!(refused("192.0.2.7", 150, start), 100);
        assert!(addresses.begin(from("192.0.2.8"), start));
        assert!(addresses.begin(from("192.0.2.7"), start + WINDOW));
        // Sign-ins that work take nothing.
        for _ in 0..150 {
            assert!(addresses.begin(from("192.0.2.9"), start));
            addresses.not_refused(from("192.0.2.9"));
        }
        // A few mistakes at a time never add up to a wait.
        for quarter in 0..12 {
            let at = start + WINDOW * quarter;
            assert_eq!(refused("198.51.100.1", 40, at), 40);
        }
        // One home, one count; the next home, another.
        assert_eq!(refused("2001:db8:0:1::1", 60, start), 60);
        assert_eq!(refused("2001:db8:0:1:ffff::2", 60, start), 40);
        assert_eq!(refused("2001:db8:0:2::1", 60, start), 60);
        // A visitor whose address is not known is not counted.
        assert_eq!(
            (0..150).filter(|_| addresses.begin(None, start)).count(),
            150
        );
    }

    #[test]
    fn a_visitor_is_where_the_connection_or_the_librarys_own_tunnel_says() {
        let at = |peer: &str, headers: &[(&str, &str)]| {
            let mut request = axum::http::Request::post("/conta/entrar");
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let (mut parts, ()) = request.body(()).unwrap().into_parts();
            let peer: std::net::SocketAddr = peer.parse().unwrap();
            parts.extensions.insert(axum::extract::ConnectInfo(peer));
            visitor(&parts).map(|address| address.to_string())
        };
        let said = |address: &str| Some(address.to_owned());
        let forwarded = |by: &'static str| [("x-forwarded-for", by)];
        // From the internet nothing else is believed.
        assert_eq!(at("192.0.2.7:9000", &[]), said("192.0.2.7"));
        assert_eq!(
            at("192.0.2.7:9000", &forwarded("198.51.100.9")),
            said("192.0.2.7")
        );
        // A computer of the library, and what its tunnel or server passes on, which writes the
        // visitor last.
        assert_eq!(at("10.0.0.5:9000", &[]), said("10.0.0.5"));
        for local in [
            "127.0.0.1:9",
            "10.0.0.1:9",
            "100.100.1.1:9",
            "[::1]:9",
            "[fd00::1]:9",
        ] {
            let through = at(local, &forwarded("203.0.113.1, 198.51.100.9"));
            assert_eq!(through, said("198.51.100.9"), "{local}");
        }
        // Who passes the visit on without saying whose it is.
        assert_eq!(at("127.0.0.1:9000", &[]), None);
        assert_eq!(at("10.0.0.1:9000", &[("via", "1.1 proxy")]), None);
        assert_eq!(at("10.0.0.1:9000", &forwarded("unknown")), None);
    }

    #[test]
    fn the_sign_in_leads_back_only_to_pages_for_readers() {
        let adding = "/conta/listas/adicionar?registro=12&registro=7";
        assert_eq!(return_path(adding), Some(adding));
        assert_eq!(return_path("/conta/listas/3"), Some("/conta/listas/3"));
        // A catalog only for who signed in asks for it before its own pages too.
        for page in ["/", "/search?q=farol+antigo", "/record/7", "/page/horarios"] {
            assert_eq!(return_path(page), Some(page));
        }
        for elsewhere in [
            "",
            "/conta",
            "https://example.org/conta/",
            "//example.org/conta/",
            "//example.org/record/7",
            "/\\example.org",
            "/equipe",
            "/equipe/leitores/3",
            "/api/v1/search?q=x",
            "/conta/\\example.org",
            "/conta/x y",
            "/conta/\"\u{e9}",
        ] {
            assert_eq!(return_path(elsewhere), None, "{elsewhere}");
        }
        assert_eq!(
            return_path(&format!("/conta/{}", "a".repeat(MAX_RETURN))),
            None
        );
    }
}
