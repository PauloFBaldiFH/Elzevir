// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff sign-in, home and sign-out.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::Form;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::identity::{IdentityProvider, Proof};
use elzevir_app::sign_in_guard::Origin;
use elzevir_app::staff::{LoginRefused, Permission, SignInRefused, SignedIn, StaffIdentity};
use elzevir_app::staff_preferences::Preferences;
use elzevir_web_templates::{BarBranch, PendingChip, StaffHome, StaffLogin};
use serde::Deserialize;

use crate::active_branch::Start;
use crate::patron_card::forget_zooms;
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::{AppState, render};

pub(crate) const SESSION_COOKIE: &str = "elzevir_session";
const LOGIN_CSRF_COOKIE: &str = "elzevir_login_csrf";

/// What the address of the home says.
#[derive(Deserialize)]
pub(crate) struct HomeParams {
    /// The home opened in place of the first screen the account chose.
    inicial: Option<String>,
}

/// `GET /equipe`: the staff home, or a redirect to sign in.
pub(crate) async fn home(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<HomeParams>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let editor = session.identity.can(Permission::NewsAndPages);
    let shown = crate::contents_shown::staff_home(&state, editor).await;
    let notes = crate::board::staff_cards(&state, &session, shown.news.len()).await;
    let arrivals = crate::board::arrivals_card(&state, &session).await;
    let mut pending = pending_chips(&state, &session).await;
    pending.extend(crate::waiting_registrations::home_chips(&state, &session).await);
    pending.extend(crate::enrolments_ending::home_chip(&state, &session).await);
    pending.extend(crate::outside_ages::home_chip(&state, &session).await);
    pending.extend(crate::opac_maintenance::home_chip(&state, &session).await);
    pending.extend(crate::tasks::home_chip(&state, &session).await);
    pending.extend(crate::serials::expiry::home_chip(&state, &session).await);
    pending.extend(crate::importing::repositories::home_chips(&state, &session).await);
    let personal = crate::personal_nav::of(&state, &session).await;
    render(&StaffHome {
        t: &state.inner.i18n,
        instead: params
            .inicial
            .and_then(|_| crate::staff_preferences::why_home(&state, &session)),
        modules: crate::staff_bar::modules(&state, &session, &personal),
        pins: personal.pins,
        customize: crate::personal_nav::offered(&state, &session)
            .then_some(crate::personal_nav::PATH),
        notes,
        arrivals,
        changes: crate::what_changed::notice(&state, &session).await,
        csrf: &session.csrf,
        news: shown.news,
        pages: shown.pages,
        blocks: shown.blocks,
        wide: shown.wide,
        board: state.board.is_some(),
        pending,
    })
}

/// The desk's pending work for the Circulation card, for those who circulate; counts of
/// zero are left out, and a failed count shows none, since the home works without them.
async fn pending_chips(state: &AppState, session: &ActiveSession) -> Vec<PendingChip> {
    let Some(reader) = state.pending.clone() else {
        return Vec::new();
    };
    if !session.identity.can(Permission::OperateDesk) {
        return Vec::new();
    }
    let now = jiff::Timestamp::now();
    // At the session's active branch (interface §22 item 14).
    let branch = crate::active_branch::active(state, session).await;
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || reader.pending(actor, now, branch)).await;
    let Ok(Ok(counts)) = read else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    let opens_overdue = crate::staff_bar::circulates(state, session);
    let opens_waiting = state.loans.is_some() && crate::waiting_holds::sees_waiting_holds(session);
    [
        ("home-pending-overdue", counts.overdue),
        ("home-pending-holds", counts.waiting_holds),
        ("home-pending-cancellations", counts.cancellation_requests),
        ("home-pending-queued-requests", counts.queued_requests),
        ("home-pending-notices", counts.notices_to_print),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(key, count)| PendingChip {
        module: "hub-circulation",
        text: t.get_numbers(key, &[("count", count)]),
        href: match key {
            // The list is the active branch's, as the count is (overdue-list.md, item 2).
            "home-pending-overdue" if opens_overdue => Some(crate::overdue_loans::PATH.to_owned()),
            // The waiting holds, and those whose patrons asked to cancel, open their work list
            // for those who act on holds (holds.md, item 26).
            "home-pending-holds"
            | "home-pending-cancellations"
            | "home-pending-queued-requests"
                if opens_waiting =>
            {
                Some(match branch {
                    Some(branch) => {
                        format!("{}?biblioteca={}", crate::waiting_holds::PATH, branch.0)
                    }
                    None => crate::waiting_holds::PATH.to_owned(),
                })
            }
            _ => None,
        },
    })
    .collect()
}

/// `GET /equipe/admin/memory`: allocator report as JSON, for administrators.
pub(crate) async fn memory(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::System) {
        return crate::refusal::lacks(&[Permission::System]);
    }
    axum::Json(state.inner.memory.report()).into_response()
}

/// `GET /equipe/login`: the sign-in form with a fresh anti-forgery token.
pub(crate) async fn login_form(State(state): State<AppState>) -> Response {
    let asked = crate::active_branch::asked(&state).await;
    login_page(&state, ("", &asked), None, StatusCode::OK)
}

/// The address of the computer that made the request. No forwarding header is trusted: it is
/// the connection's own address.
pub(crate) fn origin(parts: &Parts) -> Origin {
    let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>()?;
    Some(peer.0.ip().to_canonical())
}

/// Fields posted by the sign-in form.
#[derive(Deserialize)]
pub(crate) struct LoginForm {
    login: String,
    password: String,
    csrf: String,
    /// The branch chosen, where the library asks for it (staff-profiles.md, item 59).
    #[serde(default)]
    unidade: String,
}

/// `POST /equipe/login`.
///
/// Counts refused passwords and answers with a growing wait
/// (docs/specs/operations/staff-profiles.md, items 21 to 26).
pub(crate) async fn log_in(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<LoginForm>,
) -> Response {
    let expected = cookie(&parts.headers, LOGIN_CSRF_COOKIE).unwrap_or_default();
    if expected.is_empty() || !tokens_match(&expected, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let mut asked = crate::active_branch::asked(&state).await;
    for branch in &mut asked {
        branch.selected = branch.id.to_string() == form.unidade;
    }
    let chosen = asked.iter().find(|branch| branch.selected).map(|b| b.id);
    let fields = (form.login.as_str(), asked.as_slice());
    if chosen.is_none() && !asked.is_empty() {
        let error = Some(("staff-login-branch-needed", None));
        return login_page(&state, fields, error, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let origin = origin(&parts);
    let refused = match check_password(&state, (&form.login, form.password), origin).await {
        Ok(identity) => return signed_in(&state, identity, (chosen, fields), origin).await,
        Err(refused) => refused,
    };
    let (key, wait) = match refused {
        PasswordRefused::Waiting(left) => return wait_page(&state, fields, left),
        PasswordRefused::Wrong(wait) => ("staff-login-invalid", wait),
        PasswordRefused::NotStaff => ("staff-login-not-staff", None),
        PasswordRefused::Disabled => ("staff-login-disabled", None),
        PasswordRefused::Unavailable => ("staff-login-unavailable", None),
    };
    let wait = wait.map(|wait| wait_text(&state, wait));
    login_page(
        &state,
        fields,
        Some((key, wait.as_deref())),
        StatusCode::UNAUTHORIZED,
    )
}

/// Starts the session of an account whose password was accepted, at the branch `chosen` in
/// the form, or says why it does not start there (item 58).
async fn signed_in(
    state: &AppState,
    identity: StaffIdentity,
    (chosen, fields): (Option<i64>, (&str, &[BarBranch])),
    origin: Origin,
) -> Response {
    // Brings what another process saved, such as the switch from Koha.
    crate::access_limits::refresh(state).await;
    let staff = identity.id;
    let start = crate::active_branch::starting(state, staff, chosen, origin).await;
    let branch = match start {
        Start::At(branch) => branch,
        Start::BeyondReach => {
            let error = Some(("staff-login-branch-beyond", None));
            return login_page(state, fields, error, StatusCode::FORBIDDEN);
        }
        Start::OtherNetwork => {
            let error = Some(("staff-login-other-network", None));
            return login_page(state, fields, error, StatusCode::FORBIDDEN);
        }
    };
    record_accepted(state, SignedIn { staff, origin }).await;
    let preferences = crate::staff_preferences::starting(state, staff).await;
    let response = start_session(state, identity, branch, &preferences);
    crate::list_views::load(state, staff).await;
    response
}

/// Why a login and its password were not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PasswordRefused {
    /// Not checked: earlier refusals still make this login or origin wait.
    Waiting(Duration),
    /// No such login, or another password; with the wait this refusal starts.
    Wrong(Option<Duration>),
    /// The account may not use the staff interface.
    NotStaff,
    /// The account is disabled.
    Disabled,
    /// The accounts could not be read.
    Unavailable,
}

/// Checks a staff password typed at `origin`, for a sign-in or to authorize one operation.
/// Refused passwords count for both, start the same waits and go to the audit log
/// (docs/specs/operations/staff-profiles.md, items 21 to 26).
pub(crate) async fn check_password(
    state: &AppState,
    (login, password): (&str, String),
    origin: Origin,
) -> Result<StaffIdentity, PasswordRefused> {
    let guard = &state.sign_ins;
    let counted = guard
        .attempt(login, origin, Instant::now())
        .map_err(PasswordRefused::Waiting)?;

    // Argon2 and the directory lookup are blocking work.
    let identities = state.identities();
    let directory = std::sync::Arc::clone(&state.inner.staff);
    let name = login.to_owned();
    let checked = tokio::task::spawn_blocking(move || {
        let checked = identities.staff(Proof::Password {
            name: &name,
            password: &password,
        });
        // The same lookup whether the login exists or not, so both take as long.
        let known = match checked {
            Err(LoginRefused::InvalidCredentials) => directory
                .by_login(&name)
                .ok()
                .flatten()
                .map(|account| account.id),
            _ => None,
        };
        (checked, known)
    })
    .await;

    let refused = match checked {
        Ok((Ok(identity), _)) => {
            guard.signed_in(login, origin, Instant::now());
            return Ok(identity);
        }
        Ok((Err(LoginRefused::InvalidCredentials), staff)) => {
            let refusal = SignInRefused {
                staff,
                origin,
                refusals: counted.refusals,
                wait_seconds: counted.wait.map_or(0, |wait| wait.as_secs()),
                unchecked: counted.unchecked,
            };
            record(state, refusal).await;
            return Err(PasswordRefused::Wrong(counted.wait));
        }
        Ok((Err(LoginRefused::NotStaff), _)) => PasswordRefused::NotStaff,
        Ok((Err(LoginRefused::Disabled), _)) => PasswordRefused::Disabled,
        Ok((Err(LoginRefused::Unavailable(_)), _)) | Err(_) => PasswordRefused::Unavailable,
    };
    // The password was right, or was never judged: this attempt does not count.
    guard.not_refused(login, origin, Instant::now());
    Err(refused)
}

/// Writes a sign-in that worked to the audit log, when the library chose to record them.
async fn record_accepted(state: &AppState, signed_in: SignedIn) {
    let Some(journal) = state.sign_in_journal.clone() else {
        return;
    };
    // As with a refusal: a full queue does not close the staff door.
    let _unwritten = tokio::task::spawn_blocking(move || journal.accepted(signed_in)).await;
}

/// Writes a refused sign-in to the audit log, when the log is connected.
async fn record(state: &AppState, refusal: SignInRefused) {
    let Some(journal) = state.sign_in_journal.clone() else {
        return;
    };
    // A row that cannot be written (the writer's queue is full, or the store is closing)
    // is given up: the refusal was already counted in memory and the wait still holds,
    // and refusing to answer would turn a full queue into a closed staff door.
    let _unwritten = tokio::task::spawn_blocking(move || journal.refused(refusal)).await;
}

/// "Wait 30 seconds before trying again", in whole seconds under a minute and whole
/// minutes from there on, both rounded up so that the page never promises too early.
pub(crate) fn wait_text(state: &AppState, wait: Duration) -> String {
    let seconds = wait_seconds(wait);
    if seconds < 60 {
        state
            .inner
            .i18n
            .get_numbers("staff-login-wait-seconds", &[("seconds", seconds)])
    } else {
        state.inner.i18n.get_numbers(
            "staff-login-wait-minutes",
            &[("minutes", seconds.div_ceil(60))],
        )
    }
}

/// `wait` in whole seconds, rounded up, and at least one.
fn wait_seconds(wait: Duration) -> u64 {
    let whole = wait.as_secs();
    if wait.subsec_nanos() > 0 {
        whole.saturating_add(1)
    } else {
        whole.max(1)
    }
}

/// The answer to an attempt refused without checking the password (spec, item 22).
fn wait_page(state: &AppState, fields: (&str, &[BarBranch]), left: Duration) -> Response {
    let wait = wait_text(state, left);
    let mut response = login_page(
        state,
        fields,
        Some(("staff-login-waiting", Some(&wait))),
        StatusCode::TOO_MANY_REQUESTS,
    );
    if let Ok(seconds) = HeaderValue::from_str(&wait_seconds(left).to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, seconds);
    }
    response
}

/// Fields posted by the sign-out form.
#[derive(Deserialize)]
pub(crate) struct LogoutForm {
    csrf: String,
}

/// `POST /equipe/logout`.
pub(crate) async fn log_out(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LogoutForm>,
) -> Response {
    let Some(id) = cookie(&headers, SESSION_COOKIE) else {
        return Redirect::to("/equipe/login").into_response();
    };
    match state.inner.sessions.touch(&id) {
        Some(session) if tokens_match(&session.csrf, &form.csrf) => {
            state.inner.sessions.end(&id);
            let mut response = Redirect::to("/equipe/login").into_response();
            set_cookie(&mut response, &expired_cookie(SESSION_COOKIE));
            response
        }
        Some(_) => (StatusCode::FORBIDDEN, "invalid form token").into_response(),
        None => Redirect::to("/equipe/login").into_response(),
    }
}

fn start_session(
    state: &AppState,
    identity: StaffIdentity,
    branch: Option<i64>,
    preferences: &Preferences,
) -> Response {
    let staff = identity.id;
    let Ok(id) = state.inner.sessions.start_at(identity, branch) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    };
    state.inner.sessions.prefer(staff, preferences);
    let first = state
        .inner
        .sessions
        .touch(&id)
        .map_or("/equipe", |session| {
            crate::staff_preferences::first_page(state, &session)
        });
    let mut response = Redirect::to(first).into_response();
    if preferences.opening_view.is_some() {
        // What the browser remembers may be of who used it before.
        forget_zooms(&mut response);
    }
    set_cookie(
        &mut response,
        &session_cookie(SESSION_COOKIE, &id, state.inner.config.secure_cookies),
    );
    set_cookie(&mut response, &expired_cookie(LOGIN_CSRF_COOKIE));
    response
}

/// The sign-in page with the login typed and, where the library asks, the branches.
fn login_page(
    state: &AppState,
    (login, branches): (&str, &[BarBranch]),
    error: Option<(&'static str, Option<&str>)>,
    status: StatusCode,
) -> Response {
    let Ok(csrf) = random_token() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    };
    let mut response = render(&StaffLogin {
        t: &state.inner.i18n,
        csrf: &csrf,
        login,
        branches,
        error: error.map(|(key, _)| key),
        wait: error.and_then(|(_, wait)| wait),
    });
    *response.status_mut() = status;
    set_cookie(
        &mut response,
        &session_cookie(LOGIN_CSRF_COOKIE, &csrf, state.inner.config.secure_cookies),
    );
    response
}

pub(crate) fn current_session(state: &AppState, headers: &HeaderMap) -> Option<ActiveSession> {
    let id = cookie(headers, SESSION_COOKIE)?;
    let session = state.inner.sessions.touch(&id)?;
    Some(ActiveSession {
        desk: crate::branch_desks::of_browser(headers),
        ..session
    })
}

/// The value of cookie `name` in the request, if present.
pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

pub(crate) fn session_cookie(name: &str, value: &str, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax{secure}")
}

pub(crate) fn expired_cookie(name: &str) -> String {
    format!("{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

pub(crate) fn set_cookie(response: &mut Response, cookie: &str) {
    if let Ok(value) = HeaderValue::from_str(cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}
