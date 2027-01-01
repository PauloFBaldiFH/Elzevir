// SPDX-License-Identifier: GPL-3.0-or-later
//! A desk exception that someone else authorizes at the desk of the operator, with their own
//! password and for that operation alone (docs/specs/circulation/desk-exceptions.md, items
//! 39 to 43).

use std::time::Instant;

use elzevir_app::desk_exceptions::{Authorizer, DeskException, ExceptionReasonId, GivenReason};
use elzevir_app::sign_in_guard::Origin;
use elzevir_app::staff::{Permission, StaffIdentity};
use elzevir_domain::catalog::BranchId;

use crate::session::{ActiveSession, ProvedAgain};
use crate::staff::{PasswordRefused, check_password, wait_text};
use crate::{AppState, institutional_login};

/// What a form of an exception sends.
#[derive(Default)]
pub(crate) struct PostedException {
    /// The reason as `{id}|{name}`, empty when none was picked.
    pub(crate) reason: String,
    /// The free text.
    pub(crate) note: String,
    /// The login of who authorizes it.
    pub(crate) login: String,
    /// Their password, which is checked and goes nowhere else.
    pub(crate) password: String,
}

impl PostedException {
    /// The exception of the first two fields. A reason that does not read as `{id}|{name}`
    /// is one the register does not offer, so the server refuses it (item 12).
    pub(crate) fn exception(&self) -> DeskException {
        let reason = match self.reason.split_once('|') {
            Some((id, name)) => Some(GivenReason {
                id: ExceptionReasonId(id.trim().parse().unwrap_or(0)),
                name: name.to_owned(),
            }),
            None if self.reason.trim().is_empty() => None,
            None => Some(GivenReason {
                id: ExceptionReasonId(0),
                name: self.reason.clone(),
            }),
        };
        DeskException {
            reason,
            note: self.note.trim().to_owned(),
            authorized_by: None,
        }
    }

    /// The fields of the form shown again after a refusal: what was typed, but the password.
    /// The login has a field only for an account without the permission.
    pub(crate) fn fields(
        &self,
        state: &AppState,
        session: &ActiveSession,
        reasons: Vec<(i64, String)>,
    ) -> elzevir_web_templates::ExceptionFields {
        if opens(session) {
            return self.why(reasons);
        }
        elzevir_web_templates::ExceptionFields {
            authorizer: Some(self.login.trim().to_owned()),
            authorizer_ways: institutional_login::ways_to_authorize(state),
            authorized: waiting(state, session).map(|authorizer| authorizer.login),
            ..self.why(reasons)
        }
    }

    /// The fields of the reason and the note alone, for what asks why and needs nobody to
    /// authorize it.
    pub(crate) fn why(
        &self,
        reasons: Vec<(i64, String)>,
    ) -> elzevir_web_templates::ExceptionFields {
        let reason = self.reason.split_once('|');
        elzevir_web_templates::ExceptionFields {
            chosen: reason
                .and_then(|(id, _)| id.trim().parse().ok())
                .unwrap_or(0),
            reasons,
            note: self.note.clone(),
            ..elzevir_web_templates::ExceptionFields::default()
        }
    }
}

/// Whether the account opens an exception by itself.
fn opens(session: &ActiveSession) -> bool {
    session.identity.can(Permission::DeskException)
}

/// Who authorized the next exception of this session at the institution's sign-in, still in
/// time (docs/specs/operations/institutional-login.md, item 38).
fn waiting(state: &AppState, session: &ActiveSession) -> Option<Authorizer> {
    let sessions = &state.inner.sessions;
    match sessions.proved_again(&session.csrf, Instant::now())? {
        ProvedAgain::Exception(authorizer) => Some(authorizer),
        ProvedAgain::Download | ProvedAgain::Erasure => None,
    }
}

/// The same, once.
fn taken(state: &AppState, session: &ActiveSession) -> Option<Authorizer> {
    let sessions = &state.inner.sessions;
    sessions.take_proved_again(&session.csrf, Instant::now(), |what| match what {
        ProvedAgain::Exception(authorizer) => Some(authorizer.clone()),
        ProvedAgain::Download | ProvedAgain::Erasure => None,
    })
}

/// The exception as posted. When the account that operates may not open one, it names who
/// authorized it, whose password is checked here as at a sign-in.
///
/// # Errors
/// What to tell the desk when nobody authorized it: nothing is written then.
pub(crate) async fn given(
    state: &AppState,
    session: &ActiveSession,
    (origin, desk): (Origin, Option<BranchId>),
    posted: &PostedException,
) -> Result<DeskException, String> {
    let mut exception = posted.exception();
    if opens(session) {
        return Ok(exception);
    }
    let t = &state.inner.i18n;
    let login = posted.login.trim();
    let typed = !login.is_empty() || !posted.password.is_empty();
    // What was typed counts before what waits: it says who is at the desk now.
    let authorizer = match (typed, posted.password.is_empty()) {
        (false, _) => taken(state, session),
        (true, true) => None,
        (true, false) if login.is_empty() => None,
        (true, false) => {
            let password = posted.password.clone();
            let identity = check_password(state, (login, password), origin)
                .await
                .map_err(|refused| refusal(state, refused))?;
            Some(authorizer(state, identity)?)
        }
    };
    let authorizer = authorizer.ok_or_else(|| t.get("desk-exception-authorize-missing"))?;
    if let Some(desk) = desk
        && !crate::active_branch::covers(state, authorizer.id, desk).await
    {
        return Err(t.get_with(
            "desk-exception-authorize-beyond",
            "login",
            &authorizer.login,
        ));
    }
    exception.authorized_by = Some(authorizer);
    Ok(exception)
}

/// The account proved, when it may authorize an exception; otherwise the words of the refusal.
/// The store reads the permission again before writing.
pub(crate) fn authorizer(state: &AppState, identity: StaffIdentity) -> Result<Authorizer, String> {
    if !identity.can(Permission::DeskException) {
        let t = &state.inner.i18n;
        return Err(t.get_with("desk-exception-authorize-lacks", "login", &identity.login));
    }
    Ok(Authorizer {
        id: identity.id,
        login: identity.login,
    })
}

/// The words of a refused password, those of the sign-in page.
pub(crate) fn refusal(state: &AppState, refused: PasswordRefused) -> String {
    let t = &state.inner.i18n;
    let (key, wait) = match refused {
        PasswordRefused::Waiting(left) => ("staff-login-waiting", Some(left)),
        PasswordRefused::Wrong(wait) => ("staff-login-invalid", wait),
        PasswordRefused::NotStaff => ("staff-login-not-staff", None),
        PasswordRefused::Disabled => ("staff-login-disabled", None),
        PasswordRefused::ByInstitution => ("staff-login-by-institution", None),
        PasswordRefused::Unavailable => ("staff-login-unavailable", None),
    };
    match wait {
        Some(wait) => format!("{} {}", t.get(key), wait_text(state, wait)),
        None => t.get(key),
    }
}
