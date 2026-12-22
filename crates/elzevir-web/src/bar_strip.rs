// SPDX-License-Identifier: GPL-3.0-or-later
//! The header's result strip: with a script, a reading in an operation scope is sent as a
//! part of a page (`HX-Request`) and answered with one line of the strip, so the operator
//! stays on the screen they were on (interface §22 item 2; barcode-scan.md, item 20).
//! Without a script the same reading is answered with the desk (`staff_bar::submit`).

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::loans::LoanDesk;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{AsideForm, Notice, ReturnWhen, StaffBarLine};
use std::sync::Arc;

use crate::return_when::ReturnChoice;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the reading came from the strip's script, which reads one line.
pub(crate) fn wanted(headers: &HeaderMap) -> bool {
    headers.contains_key("hx-request")
}

/// The line for a check-in at `desk`.
pub(crate) async fn checked_in(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    code: &str,
    desk: BranchId,
    returns: &ReturnChoice,
) -> Response {
    let answer =
        match crate::circulation::checked_in(state, session, &loans, code, (desk, returns)).await {
            Ok(answer) => answer,
            Err(response) => return response,
        };
    // A mode that ended at midnight leaves the page with the control of the new day.
    let control = if answer.ended {
        match crate::circulation::return_control(state, &loans, Some(desk), returns).await {
            Ok(control) => control,
            Err(response) => return response,
        }
    } else {
        None
    };
    let done = Line {
        notices: answer.notices,
        aside: answer.aside,
        returns: control,
        ..Line::default()
    };
    line(state, session, code, done)
}

/// The line for a renewal.
pub(crate) async fn renewed(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    code: &str,
) -> Response {
    match crate::renewal_desk::renewed(state, session, loans, code).await {
        Ok(answer) => {
            let done = Line {
                notices: answer.notices,
                look_up: answer.look_up,
                ..Line::default()
            };
            line(state, session, code, done)
        }
        Err(response) => response,
    }
}

/// The line for a scope the account may not use: the refusal of its desk, with the fact,
/// the permission it asks for, where the account's permissions come from and the next step
/// (staff-profiles.md, items 27 to 30). It answers 403, like the page would.
pub(crate) async fn not_allowed(
    state: &AppState,
    session: &ActiveSession,
    code: &str,
    desk: &str,
) -> Response {
    let (fact, lines) = crate::refusal::sentences(state, session, desk).await;
    let notices = std::iter::once(Notice {
        refused: true,
        text: fact,
    })
    .chain(lines.into_iter().map(|text| Notice {
        refused: false,
        text,
    }))
    .collect();
    let told = Line {
        notices,
        ..Line::default()
    };
    let mut response = line(state, session, code, told);
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::FORBIDDEN;
    }
    response
}

/// Where the script goes instead of showing a line: the desk, which asks what the strip
/// cannot (a branch to return at, when the institution has none yet).
pub(crate) fn elsewhere(address: &str) -> Response {
    (
        StatusCode::OK,
        [(
            header::HeaderName::from_static("hx-redirect"),
            address.to_owned(),
        )],
    )
        .into_response()
}

/// What a line says besides its code.
#[derive(Default)]
struct Line {
    notices: Vec<Notice>,
    aside: Option<AsideForm>,
    look_up: Option<String>,
    returns: Option<ReturnWhen>,
}

fn line(state: &AppState, session: &ActiveSession, code: &str, line: Line) -> Response {
    render(&StaffBarLine {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        code: code.trim(),
        notices: line.notices,
        aside: line.aside,
        look_up: line.look_up,
        returns: line.returns,
    })
}
