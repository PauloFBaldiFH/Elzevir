// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of whoever is signed in, under "My sign-in"
//! (docs/specs/operations/second-factor.md, items 4 to 8 and 15).

use axum::Form;
use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::second_factor::{
    Asked, CodeKey, FEW_RECOVERY_CODES, RecoveryCode, SecondFactorCommand, SecondFactorRefusal,
    Standing, WAITS_FOR_CODE,
};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{I18n, NewKeyPage, Notice, OwnCode};
use jiff::Timestamp;
use serde::Deserialize;

use super::{NotProved, not_kept, prove, run, shown, standing, turn_on};
use crate::after_post::{Kept, see_other};
use crate::circulation::{ok, refused};
use crate::institutional_login::{OWN, Of, own_page, refuses_password_of};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, check_password, cookie, current_session, origin};
use crate::{AppState, render};

/// Where one's own is changed.
const PAGE: &str = "/equipe/minha-entrada/codigo";

/// What the last change did, in words.
pub(crate) fn done(t: &I18n, word: &str) -> Option<Notice> {
    Some(match word {
        "codigo-ligado" => ok(t.get("second-factor-turned-on")),
        "codigo-desligado" => ok(t.get("second-factor-turned-off")),
        "codigos-novos" => ok(t.get("second-factor-codes-made")),
        "codigo-perdido" => refused(t.get("second-factor-key-lost")),
        _ => return None,
    })
}

/// The part of the page about it, with the recovery codes just made; `None` when the library
/// asks nobody for one.
pub(crate) async fn part_of(
    state: &AppState,
    session: &ActiveSession,
    codes: &[RecoveryCode],
) -> Result<Option<OwnCode>, Box<Response>> {
    let staff = session.identity.id;
    let unavailable = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
    let standing = standing(state, staff).await.map_err(|_| unavailable())?;
    let Some(standing) = standing.filter(|one| one.asked != Asked::Nothing) else {
        return Ok(None);
    };
    let by_password = !refuses_password_of(state, staff)
        .await
        .ok_or_else(unavailable)?;
    let t = &state.inner.i18n;
    Ok(Some(OwnCode {
        page: PAGE,
        required: standing.asked == Asked::Always,
        since: standing.on.as_ref().map(|on| since(t, on.since)),
        left: standing.on.as_ref().map(|on| left(t, on.codes_left)),
        few: (standing.on.as_ref()).is_some_and(|on| on.codes_left <= FEW_RECOVERY_CODES),
        by_password,
        codes: codes.iter().map(RecoveryCode::shown).collect(),
    }))
}

/// Since when it is on.
pub(super) fn since(t: &I18n, at: Timestamp) -> String {
    let when = crate::patrons::logged_text(t, &at.to_string());
    t.get_with("second-factor-since", "when", &when)
}

/// How many recovery codes were not used.
pub(super) fn left(t: &I18n, codes: u32) -> String {
    t.get_numbers("second-factor-codes-left", &[("codes", codes.into())])
}

/// What names the key that waits for its first code: the account, in this browser.
struct Drawn {
    staff: String,
    browser: String,
}

impl Drawn {
    fn of(staff: StaffId, headers: &HeaderMap) -> Self {
        Self {
            staff: staff.0.to_string(),
            browser: cookie(headers, SESSION_COOKIE).unwrap_or_default(),
        }
    }

    fn named(&self) -> Of<'_> {
        Of {
            key: &self.staff,
            browser: &self.browser,
        }
    }
}

fn key_page(
    state: &AppState,
    session: &ActiveSession,
    key: &CodeKey,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let login = &session.identity.login;
    let Some(key) = shown(state, login, key) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (status, refused) = refused.map_or((StatusCode::OK, None), |(status, text)| {
        (status, Some(text))
    });
    let mut response = render(&NewKeyPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        page: PAGE,
        back: OWN,
        key,
        refused,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    not_kept(response)
}

/// `GET /equipe/minha-entrada/codigo`: the key to give to the app (item 5).
pub(super) async fn new_key(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let drawn = Drawn::of(session.identity.id, &headers);
    match (state.second_factor.drawn).see(drawn.named(), Timestamp::now()) {
        Some(key) => key_page(&state, &session, &key, None),
        None => Redirect::to(OWN).into_response(),
    }
}

/// What is asked for.
#[derive(Deserialize)]
pub(super) struct Asking {
    csrf: String,
    /// `comecar`, `ligar`, `novos` or `desligar`.
    action: String,
    /// The password, when it is turned on; otherwise a code of what is on.
    #[serde(default)]
    proof: String,
    /// The first code of the app, for `ligar`.
    #[serde(default)]
    code: String,
}

/// Whether whoever asks is the person of the account: by a code of what it has, or by the
/// password (items 4 and 8). An open session left at a desk is not enough.
async fn is_the_person(
    state: &AppState,
    session: &ActiveSession,
    standing: &Standing,
    (proof, parts): (String, &Parts),
) -> Result<(), (StatusCode, String)> {
    let (staff, login) = (session.identity.id, session.identity.login.as_str());
    let origin = origin(parts);
    if standing.on.is_some() {
        let proved = prove(state, (staff, login), proof, origin).await;
        return proved.map_err(|refused| refused.words(state));
    }
    let t = &state.inner.i18n;
    match refuses_password_of(state, staff).await {
        // The account has no password that opens it: the session is what there is.
        Some(true) => return Ok(()),
        Some(false) => {}
        None => {
            let text = t.get("staff-login-unavailable");
            return Err((StatusCode::SERVICE_UNAVAILABLE, text));
        }
    }
    match check_password(state, (login, proof), origin).await {
        Ok(identity) if identity.id == staff => Ok(()),
        Ok(_) => Err((StatusCode::UNAUTHORIZED, t.get("staff-login-invalid"))),
        Err(refused) => Err((
            StatusCode::UNAUTHORIZED,
            crate::on_the_spot::refusal(state, refused),
        )),
    }
}

/// `POST /equipe/minha-entrada/codigo`.
pub(super) async fn change(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<Asking>,
) -> Response {
    let headers = &parts.headers;
    let Some(session) = current_session(&state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = session.identity.id;
    let standing = match standing(&state, staff).await {
        Ok(Some(standing)) => standing,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if form.action == "ligar" {
        return finish(&state, &session, headers, form.code).await;
    }
    let refusal = match form.action.as_str() {
        "comecar" => (standing.asked == Asked::Nothing).then_some(SecondFactorRefusal::NotUsed),
        "desligar" => (standing.asked == Asked::Always).then_some(SecondFactorRefusal::Required),
        "novos" => None,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    // Before the proof, so that no recovery code is spent on what is refused.
    let refusal = refusal.or_else(|| {
        let on = form.action == "comecar" || standing.on.is_some();
        (!on).then_some(SecondFactorRefusal::NotOn)
    });
    if let Some(refusal) = refusal {
        return not_done(&state, &session, NotProved::Refused(refusal).words(&state)).await;
    }
    let proof = (form.proof, &parts);
    if let Err(words) = is_the_person(&state, &session, &standing, proof).await {
        return not_done(&state, &session, words).await;
    }
    match form.action.as_str() {
        "comecar" => begin(&state, &session, &parts),
        "novos" => new_codes(&state, &session, headers).await,
        _ => match run(&state, staff, SecondFactorCommand::TurnOff(staff)).await {
            Ok(()) => Redirect::to(&format!("{OWN}?feito=codigo-desligado")).into_response(),
            Err(error) => not_done(&state, &session, NotProved::from(error).words(&state)).await,
        },
    }
}

async fn not_done(
    state: &AppState,
    session: &ActiveSession,
    (status, text): (StatusCode, String),
) -> Response {
    own_page(state, session, Some(refused(text)), status).await
}

/// Draws a key, which counts only after its first code (item 6).
fn begin(state: &AppState, session: &ActiveSession, parts: &Parts) -> Response {
    let Some(Ok(key)) = state
        .second_factor
        .login
        .as_ref()
        .map(|login| login.keys.draw())
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let drawn = Drawn::of(session.identity.id, &parts.headers);
    let now = Timestamp::now();
    // The one of another page of this browser gives way.
    let _ = state.second_factor.drawn.take(drawn.named(), now);
    let times = (now, now + WAITS_FOR_CODE);
    let waiting = &state.second_factor.drawn;
    waiting.keep(drawn.named(), key, origin(parts), times);
    Redirect::to(PAGE).into_response()
}

/// Turns it on by the first code of the app.
async fn finish(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    typed: String,
) -> Response {
    let staff = session.identity.id;
    let drawn = Drawn::of(staff, headers);
    let key = state
        .second_factor
        .drawn
        .see(drawn.named(), Timestamp::now());
    let Some(key) = key else {
        return Redirect::to(&format!("{OWN}?feito=codigo-perdido")).into_response();
    };
    match turn_on(state, staff, key.clone(), typed).await {
        Ok(codes) => {
            let _ = state
                .second_factor
                .drawn
                .take(drawn.named(), Timestamp::now());
            tell(state, session, headers, ("codigo-ligado", codes))
        }
        Err(refused) => key_page(state, session, &key, Some(refused.words(state))),
    }
}

async fn new_codes(state: &AppState, session: &ActiveSession, headers: &HeaderMap) -> Response {
    let staff = session.identity.id;
    let login = state.second_factor.login.as_ref();
    let Some(Ok(codes)) = login.map(|login| login.keys.draw_recovery()) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let command = SecondFactorCommand::NewCodes {
        staff,
        codes: codes.iter().map(RecoveryCode::digest).collect(),
    };
    match run(state, staff, command).await {
        Ok(()) => tell(state, session, headers, ("codigos-novos", codes)),
        Err(error) => not_done(state, session, NotProved::from(error).words(state)).await,
    }
}

/// Shows the recovery codes on the page of one's own sign-in, once.
fn tell(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    (done, codes): (&str, Vec<RecoveryCode>),
) -> Response {
    see_other(
        state,
        (headers, session),
        (OWN, &format!("{OWN}?feito={done}#second-factor")),
        Kept::RecoveryCodes(codes),
    )
    // The session ended meanwhile, and nobody else is told them.
    .unwrap_or_else(|_| Redirect::to("/equipe/login").into_response())
}
