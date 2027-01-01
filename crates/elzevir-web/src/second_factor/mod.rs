// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor of the staff (docs/specs/operations/second-factor.md): the code asked
//! before a session starts ([`door`]), one's own ([`own`]), and the part of an account's page
//! ([`account`]).

mod account;
mod door;
mod own;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use elzevir_app::second_factor::{
    CodeKey, CodeKeys, RecoveryCode, SecondFactorCommand, SecondFactorError, SecondFactorRefusal,
    SecondFactors, Standing, Step, code_typed,
};
use elzevir_app::sign_in_guard::{Origin, SignInGuard};
use elzevir_app::staff::{SignInRefused, StaffId};
use elzevir_domain::card_design::qr_symbol;
use elzevir_domain::staff_policy::{SecondFactorUse, StaffPolicy};
use elzevir_web_templates::KeyShown;
use jiff::Timestamp;

use crate::AppState;
use crate::institutional_login::Waiting;
use door::Halfway;

pub(crate) use account::part_of;
pub(crate) use door::asked_at_the_door;
pub(crate) use own::{done, part_of as own_part};

/// What the second factor is made of.
#[derive(Clone)]
pub struct SecondFactorLogin {
    /// What each account has, and what is asked of it.
    pub factors: Arc<dyn SecondFactors>,
    /// What makes and checks the codes.
    pub keys: Arc<dyn CodeKeys>,
}

/// The connection, and what waits for a code. It is in memory alone: a restart ends it, and
/// whoever was at the page of the code begins again.
#[derive(Clone, Default)]
pub(crate) struct CodePorts {
    login: Option<SecondFactorLogin>,
    /// Who proved who they are and still owes a code, by the browser.
    halfway: Arc<Waiting<Halfway>>,
    /// The keys shown under "My sign-in" that wait for their first code.
    drawn: Arc<Waiting<CodeKey>>,
    /// The wrong codes, apart from the wrong passwords (item 11).
    tries: Arc<SignInGuard>,
    /// The half minute of the last code each account used (item 10).
    used: Arc<Mutex<HashMap<StaffId, Step>>>,
    /// Whether the library uses it, for what the screens offer.
    in_use: Arc<AtomicBool>,
    /// Whether each profile says if it requires it.
    by_profile: Arc<AtomicBool>,
}

impl CodePorts {
    /// Puts the library's choices in force.
    pub(crate) fn set(&self, policy: &StaffPolicy) {
        self.tries.wait_after(policy.wrong_passwords());
        let chosen = policy.second_factor().value;
        let (used, by_profile) = (
            chosen != SecondFactorUse::Disabled,
            chosen == SecondFactorUse::Enabled,
        );
        self.in_use.store(used, Ordering::Relaxed);
        self.by_profile.store(by_profile, Ordering::Relaxed);
    }

    /// Whether the library uses it and it is connected.
    pub(crate) fn is_used(&self) -> bool {
        self.login.is_some() && self.in_use.load(Ordering::Relaxed)
    }

    /// Whether the page of a profile says if it requires it (item 2).
    pub(crate) fn goes_by_profile(&self) -> bool {
        self.login.is_some() && self.by_profile.load(Ordering::Relaxed)
    }
}

impl AppState {
    /// Connects the second factor. Without it, no code is asked and its pages answer 404.
    #[must_use]
    pub fn with_second_factor(mut self, login: SecondFactorLogin) -> Self {
        self.second_factor.login = Some(login);
        self
    }
}

/// The addresses of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/login/codigo", get(door::page).post(door::answer))
        .route(
            "/equipe/minha-entrada/codigo",
            get(own::new_key).post(own::change),
        )
        .route(
            "/equipe/admin/perfis/contas/{id}/codigo",
            post(account::remove),
        )
}

/// Why a code did not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotProved {
    /// Not looked at: earlier wrong ones still make this account wait.
    Waiting(Duration),
    /// It is no code of the account, with the wait it starts.
    Wrong(Option<Duration>),
    /// It is right, and opened something before.
    Used,
    /// The codes of the app cannot be checked at this server (item 20).
    KeysGone,
    /// The change it was for is refused.
    Refused(SecondFactorRefusal),
    /// The database did not answer.
    Unavailable,
}

impl From<SecondFactorError> for NotProved {
    fn from(error: SecondFactorError) -> Self {
        match error {
            SecondFactorError::Refused(SecondFactorRefusal::CodeEnded) => Self::Wrong(None),
            SecondFactorError::Refused(refusal) => Self::Refused(refusal),
            SecondFactorError::Denied => Self::Refused(SecondFactorRefusal::NoAccount),
            SecondFactorError::Unavailable => Self::Unavailable,
        }
    }
}

impl NotProved {
    /// What the page says of it.
    fn words(self, state: &AppState) -> (StatusCode, String) {
        let t = &state.inner.i18n;
        let wait =
            |key: &str, wait| format!("{} {}", t.get(key), crate::staff::wait_text(state, wait));
        match self {
            Self::Waiting(left) => (
                StatusCode::TOO_MANY_REQUESTS,
                wait("second-factor-waiting", left),
            ),
            Self::Wrong(Some(started)) => (
                StatusCode::UNAUTHORIZED,
                wait("second-factor-wrong", started),
            ),
            Self::Wrong(None) => (StatusCode::UNAUTHORIZED, t.get("second-factor-wrong")),
            Self::Used => (StatusCode::UNAUTHORIZED, t.get("second-factor-used")),
            Self::KeysGone => (
                StatusCode::SERVICE_UNAVAILABLE,
                t.get("second-factor-keys-gone"),
            ),
            Self::Refused(refusal) => (StatusCode::CONFLICT, t.get(refusal.message_key())),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                t.get("staff-login-unavailable"),
            ),
        }
    }
}

/// Where `staff` stands; `None` when the second factor is not connected.
async fn standing(state: &AppState, staff: StaffId) -> Result<Option<Standing>, SecondFactorError> {
    let Some(login) = &state.second_factor.login else {
        return Ok(None);
    };
    let factors = Arc::clone(&login.factors);
    tokio::task::spawn_blocking(move || factors.standing(staff))
        .await
        .map_err(|_| SecondFactorError::Unavailable)?
        .map(Some)
}

/// Whether the codes of the app of `staff` cannot be checked at this server (item 20).
async fn keys_gone(state: &AppState, staff: StaffId) -> bool {
    let Some(login) = state.second_factor.login.clone() else {
        return false;
    };
    let opened = tokio::task::spawn_blocking(move || {
        let on = login.factors.standing(staff).ok()?.on?;
        Some(login.keys.open(staff, &on.key).is_err())
    });
    matches!(opened.await, Ok(Some(true)))
}

/// `page`, which shows a key or recovery codes: no copy of it stays in the browser.
pub(crate) fn not_kept(mut page: Response) -> Response {
    let headers = page.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    page
}

async fn run(
    state: &AppState,
    by: StaffId,
    command: SecondFactorCommand,
) -> Result<(), SecondFactorError> {
    let login = (state.second_factor.login.as_ref()).ok_or(SecondFactorError::Unavailable)?;
    let factors = Arc::clone(&login.factors);
    tokio::task::spawn_blocking(move || factors.change_second_factor(Some(by), command))
        .await
        .map_err(|_| SecondFactorError::Unavailable)?
}

/// Keeps `step` as the last one `staff` used; `false` when it is not after the last.
fn is_new(used: &Mutex<HashMap<StaffId, Step>>, staff: StaffId, step: Step) -> bool {
    let mut used = used.lock().unwrap_or_else(PoisonError::into_inner);
    let last = used.entry(staff).or_insert(Step(i64::MIN));
    let new = step > *last;
    *last = step.max(*last);
    new
}

/// Whether `typed` is a code of the app of `staff` that was not used, or a recovery code,
/// which is used by this.
fn check(
    login: &SecondFactorLogin,
    used: &Mutex<HashMap<StaffId, Step>>,
    staff: StaffId,
    typed: &str,
) -> Result<(), NotProved> {
    let on = login.factors.standing(staff)?.on;
    let on = on.ok_or(NotProved::Refused(SecondFactorRefusal::NotOn))?;
    if let Some(code) = code_typed(typed) {
        let key = (login.keys.open(staff, &on.key)).map_err(|_| NotProved::KeysGone)?;
        let step = login.keys.step_of(&key, &code, Timestamp::now());
        let step = step.ok_or(NotProved::Wrong(None))?;
        return if is_new(used, staff, step) {
            Ok(())
        } else {
            Err(NotProved::Used)
        };
    }
    let code = RecoveryCode::typed(typed).ok_or(NotProved::Wrong(None))?;
    let command = SecondFactorCommand::Recover {
        staff,
        code: code.digest(),
    };
    Ok(login.factors.change_second_factor(Some(staff), command)?)
}

/// Checks a code typed at `origin` for an account that already proved who it is. The wrong
/// ones are counted, start a wait and go to the History (item 11).
async fn prove(
    state: &AppState,
    (staff, name): (StaffId, &str),
    typed: String,
    origin: Origin,
) -> Result<(), NotProved> {
    let ports = &state.second_factor;
    let login = ports.login.clone().ok_or(NotProved::Unavailable)?;
    let counted =
        (ports.tries.attempt(name, origin, Instant::now())).map_err(NotProved::Waiting)?;
    let used = Arc::clone(&ports.used);
    let checked = tokio::task::spawn_blocking(move || check(&login, &used, staff, &typed))
        .await
        .unwrap_or(Err(NotProved::Unavailable));
    match checked {
        Ok(()) => ports.tries.signed_in(name, origin, Instant::now()),
        Err(NotProved::Wrong(_)) => {
            let refusal = SignInRefused {
                staff: Some(staff),
                origin,
                refusals: counted.refusals,
                wait_seconds: counted.wait.map_or(0, |wait| wait.as_secs()),
                unchecked: counted.unchecked,
                after_proof: true,
            };
            crate::staff::record(state, refusal).await;
            return Err(NotProved::Wrong(counted.wait));
        }
        // It was right, or was never judged.
        Err(_) => ports.tries.not_refused(name, origin, Instant::now()),
    }
    checked
}

/// Turns it on for `staff`, by the first code of the app that has `key` (item 6), and gives
/// the recovery codes to show (item 7).
async fn turn_on(
    state: &AppState,
    staff: StaffId,
    key: CodeKey,
    typed: String,
) -> Result<Vec<RecoveryCode>, NotProved> {
    let ports = &state.second_factor;
    let login = ports.login.clone().ok_or(NotProved::Unavailable)?;
    let used = Arc::clone(&ports.used);
    tokio::task::spawn_blocking(move || {
        let now = Timestamp::now();
        let step = code_typed(&typed).and_then(|code| login.keys.step_of(&key, &code, now));
        let step = step.ok_or(NotProved::Wrong(None))?;
        let sealed = (login.keys.seal(staff, &key)).map_err(|_| NotProved::KeysGone)?;
        let codes = (login.keys.draw_recovery()).map_err(|_| NotProved::Unavailable)?;
        let command = SecondFactorCommand::TurnOn {
            staff,
            key: sealed,
            codes: codes.iter().map(RecoveryCode::digest).collect(),
            at: now,
        };
        login.factors.change_second_factor(Some(staff), command)?;
        // This code does not open a session too.
        is_new(&used, staff, step);
        Ok(codes)
    })
    .await
    .unwrap_or(Err(NotProved::Unavailable))
}

/// The key as the page shows it: the square, and the letters in groups of four.
fn shown(state: &AppState, login: &str, key: &CodeKey) -> Option<KeyShown> {
    /// The light border a reader needs around the square, in modules.
    const BORDER: u32 = 4;
    let address = key.address(&state.inner.i18n.site_name(), login);
    let square = qr_symbol(&address).ok()?;
    let mut path = String::new();
    for (row, column, modules) in square.runs() {
        let (x, y) = (column + BORDER, row + BORDER);
        write!(path, "M{x} {y}h{modules}v1h-{modules}z").ok()?;
    }
    let letters: Vec<char> = key.in_letters().chars().collect();
    let groups: Vec<String> = letters
        .chunks(4)
        .map(|four| four.iter().collect())
        .collect();
    Some(KeyShown {
        side: square.side + 2 * BORDER,
        path,
        letters: groups.join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_counts_once_and_an_earlier_one_no_more() {
        let used = Mutex::default();
        let (ana, bruno) = (StaffId(1), StaffId(2));
        assert!(is_new(&used, ana, Step(100)));
        assert!(!is_new(&used, ana, Step(100)));
        assert!(!is_new(&used, ana, Step(99)));
        assert!(is_new(&used, bruno, Step(99)));
        assert!(is_new(&used, ana, Step(101)));
    }
}
