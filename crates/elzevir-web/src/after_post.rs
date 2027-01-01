// SPDX-License-Identifier: GPL-3.0-or-later
//! The answer to an operation, shown by the page it sends the browser to
//! (docs/specs/catalog/barcode-scan.md, item 31).
//!
//! An operation that was done answers `303` to its page, so reloading that page asks for
//! the page again and never for the operation. What the operation said waits in the
//! session, on the server, and the page shows it once: the address carries nothing of it.
//! A refusal did nothing, so it answers directly and keeps its status.

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{Notice, ReadingLine};

use crate::AppState;
use crate::circulation::Outcome;
use crate::institutional_login::Tested;
use crate::renewal_desk::Answer;
use crate::return_when::ReturnChoice;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie};

/// The check-in desk.
pub(crate) const CHECKIN_DESK: &str = "/equipe/circulacao/devolucao";

/// The renewal desk.
pub(crate) const RENEWAL_DESK: &str = "/equipe/circulacao/renovacao";

/// What an operation left for its page.
pub(crate) enum Kept {
    /// For a patron's record.
    Record(Box<Outcome>),
    /// For the check-in desk: the reading's line, at which branch, and the return date
    /// mode the readings are in.
    Checkin(Box<(ReadingLine, Option<BranchId>, ReturnChoice)>),
    /// For the renewal desk.
    Renewal(Answer),
    /// For a page that only says what was done: what a patron says they already returned, and
    /// the list of holds to pull.
    Notices(Vec<Notice>),
    /// For the page of a provider of the institution's sign-in: how its test ended.
    SignInTest(Box<Tested>),
    /// For the page of a staff account: the address of an invitation, told once
    /// (docs/specs/operations/institutional-login.md, item 18).
    Invitation(String),
    /// For the page of one's own sign-in: recovery codes just made, told once
    /// (docs/specs/operations/second-factor.md, item 7).
    RecoveryCodes(Vec<elzevir_app::second_factor::RecoveryCode>),
    /// For the page of an account of another system: the identifier and the secret of a key
    /// just made, told once (docs/specs/operations/staff-api.md, item 5).
    SystemKey(String, String),
}

/// The address of a patron's record.
pub(crate) fn record_page(id: PatronId) -> String {
    format!("/equipe/leitores/{}", id.0)
}

/// Leaves `kept` for `page` and sends the browser to `address`, which is that page; gives
/// `kept` back when the session ended meanwhile, to be answered directly.
pub(crate) fn see_other(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    (page, address): (&str, &str),
    kept: Kept,
) -> Result<Response, Kept> {
    let Some(id) = cookie(headers, SESSION_COOKIE) else {
        return Err(kept);
    };
    state
        .inner
        .sessions
        .keep_answer(&id, &session.identity, page, kept)?;
    Ok((StatusCode::SEE_OTHER, [("location", address.to_owned())]).into_response())
}

/// What the last operation left for `page`, once.
pub(crate) fn take(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Kept> {
    let id = cookie(headers, SESSION_COOKIE)?;
    state
        .inner
        .sessions
        .take_answer(&id, &session.identity, page)
}
