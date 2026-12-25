// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons a staff account sees (docs/specs/operations/staff-profiles.md, item 42b), at
//! the web boundary: the gate in front of every address of a patron's record, and the words
//! that say whose patrons a search looked at. The rule itself is the store's.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;

use crate::AppState;
use crate::active_branch::{branches, institution_branches, refusal_page};
use crate::patrons::sees_patrons;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// The patron whose record `path` is of, or a part of it.
fn patron_of(path: &str) -> Option<PatronId> {
    path.strip_prefix("/equipe/leitores/")?
        .split('/')
        .next()?
        .parse()
        .ok()
        .map(PatronId)
}

/// Answers for a patron the account does not see, whatever the address asks of their record:
/// nothing is read or done, and the page says which branch they are of. Who may not open
/// records at all gets the refusal of the screen itself, which says nothing of the patron.
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let asked = patron_of(request.uri().path())
        .zip(current_session(&state, request.headers()))
        .zip(state.patrons.clone());
    let Some(((patron, session), desk)) = asked else {
        return next.run(request).await;
    };
    if !sees_patrons(&session) && !session.identity.can(Permission::EditPatrons) {
        return next.run(request).await;
    }
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || desk.out_of_sight(actor, patron)).await {
        Ok(Ok(None)) => next.run(request).await,
        Ok(Ok(Some(branch))) => {
            let part = request.headers().contains_key("hx-request");
            let name = institution_branches(&state)
                .await
                .remove(&branch.0)
                .unwrap_or_default();
            refused(&state, &session, &name, part).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The refusal: the patron's branch, whose patrons the account sees, and what to do.
async fn refused(state: &AppState, session: &ActiveSession, branch: &str, part: bool) -> Response {
    let t = &state.inner.i18n;
    let fact = t.get_with("patron-sight-refused", "branch", branch);
    if part {
        let alert = axum::response::Html(crate::refusal::alert(&fact));
        return (StatusCode::FORBIDDEN, alert).into_response();
    }
    let lines = sees_only(state, session)
        .await
        .into_iter()
        .chain([t.get("patron-sight-next")])
        .collect();
    refusal_page(
        state,
        StatusCode::FORBIDDEN,
        t.get("patron-sight-refused-title"),
        fact,
        lines,
        "/equipe/leitores",
    )
}

/// Whose patrons the account sees, in words; `None` when it sees every branch's. It is said
/// beside a search whether or not it found anybody, so it tells nothing of who is elsewhere.
pub(crate) async fn sees_only(state: &AppState, session: &ActiveSession) -> Option<String> {
    if session.identity.can(Permission::SeeOtherBranchPatrons) {
        return None;
    }
    let within = branches(state, session).await;
    if within.len() == institution_branches(state).await.len() {
        return None;
    }
    let t = &state.inner.i18n;
    if within.is_empty() {
        return Some(t.get("patron-sight-nobody"));
    }
    let names: Vec<&str> = within.iter().map(|branch| branch.name.as_str()).collect();
    Some(t.get_with("patron-sight-only", "branches", &names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_reads_the_patron_of_a_record_and_of_its_parts() {
        assert_eq!(patron_of("/equipe/leitores/7"), Some(PatronId(7)));
        assert_eq!(patron_of("/equipe/leitores/7/conta/3"), Some(PatronId(7)));
        assert_eq!(patron_of("/equipe/leitores"), None);
        assert_eq!(patron_of("/equipe/leitores/alteracoes"), None);
        assert_eq!(patron_of("/equipe/acervo/7"), None);
    }
}
