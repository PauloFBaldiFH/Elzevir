// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons a staff account sees (docs/specs/operations/staff-profiles.md, item 42b), at
//! the web boundary: the gate in front of every address of a patron's record, and the words
//! that say whose patrons a search looked at. The rule itself is the store's.

use std::collections::{BTreeMap, BTreeSet};

use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{MatchedPath, RawPathParams, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::Named;
use elzevir_app::patrons::{PatronDesk, PatronDeskError};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::DeskOption;

use crate::AppState;
use crate::active_branch::{branches, institution_branches, refusal_page, within_reach};
use crate::patrons::sees_patrons;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// What an address of the staff interface asks of a patron's record.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// It is not of one patron's record.
    Nothing,
    /// The record of this patron, or a part of it.
    Record(PatronId),
    /// A patron's record, of no number that can be read.
    Unreadable,
}

/// Whose record the address of `route` is of, by `parameter`, the one the screen receives: the
/// gate and the screen speak of the same patron.
fn asked_of(route: &str, parameter: Option<&str>) -> Asked {
    if !route.starts_with("/equipe/leitores/{") {
        return Asked::Nothing;
    }
    parameter
        .and_then(|number| number.parse().ok())
        .map_or(Asked::Unreadable, |number| Asked::Record(PatronId(number)))
}

/// Answers for a patron the account does not see, whatever the address asks of their record:
/// nothing is read or done, and the page says which branch they are of. Who may not open
/// records at all gets the refusal of the screen itself, which says nothing of the patron.
///
/// Koha: `C4::Output::output_and_exit_if_error`, which each script calls with the patron it
/// read, not with the address.
pub(crate) async fn gate(
    State(state): State<AppState>,
    parameters: Result<RawPathParams, RawPathParamsRejection>,
    request: Request,
    next: Next,
) -> Response {
    let route = request.extensions().get::<MatchedPath>();
    let first = parameters
        .as_ref()
        .ok()
        .and_then(|parameters| parameters.iter().next().map(|(_, value)| value));
    let patron = match route.map_or(Asked::Nothing, |route| asked_of(route.as_str(), first)) {
        Asked::Nothing => return next.run(request).await,
        Asked::Record(patron) => patron,
        // No patron has it, so there is nothing to open.
        Asked::Unreadable => return StatusCode::NOT_FOUND.into_response(),
    };
    let asked = current_session(&state, request.headers()).zip(state.patrons.clone());
    let Some((session, desk)) = asked else {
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

/// The patrons of a list whom the account does not see, each with the words that stand in
/// the person's place (item 42c). The row stays: the Item, the hold or the suggestion is
/// work of a branch of the account.
#[derive(Default)]
pub(crate) struct Elsewhere(BTreeMap<PatronId, String>);

impl Elsewhere {
    /// Those of `patrons` out of the account's sight; the answer that ends the request when
    /// it cannot be asked, so that no name leaves the server unasked.
    pub(crate) async fn among(
        state: &AppState,
        session: &ActiveSession,
        patrons: Vec<PatronId>,
    ) -> Result<Self, StatusCode> {
        let Some(desk) = state.patrons.clone().filter(|_| !patrons.is_empty()) else {
            return Ok(Self::default());
        };
        let actor = session.identity.id;
        let read = tokio::task::spawn_blocking(move || desk.elsewhere(actor, &patrons)).await;
        let Ok(Ok(found)) = read else {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        };
        Ok(Self::said(state, found).await)
    }

    /// The patrons `found` out of sight, in words.
    pub(crate) async fn said(state: &AppState, found: BTreeMap<PatronId, BranchId>) -> Self {
        if found.is_empty() {
            return Self::default();
        }
        let names = institution_branches(state).await;
        let t = &state.inner.i18n;
        let said = |(patron, branch): (PatronId, BranchId)| {
            let name = names.get(&branch.0).map_or("", String::as_str);
            (patron, t.get_with("patron-sight-elsewhere", "branch", name))
        };
        Self(found.into_iter().map(said).collect())
    }

    /// The words in the place of `patron`; `None` for a patron the account sees.
    pub(crate) fn words(&self, patron: PatronId) -> Option<&str> {
        self.0.get(&patron).map(String::as_str)
    }

    /// The name and the address of `patron` as a row shows them.
    pub(crate) fn person(
        &self,
        patron: PatronId,
        name: String,
        url: String,
    ) -> (String, Option<String>) {
        match self.words(patron) {
            Some(words) => (words.to_owned(), None),
            None => (name, Some(url)),
        }
    }

    /// The card number of `patron` as a row shows it.
    pub(crate) fn card(&self, patron: PatronId, card: String) -> String {
        self.words(patron).map_or(card, |_| "—".to_owned())
    }
}

/// The branch whose work a list shows, and the ones it offers (item 42c).
pub(crate) struct WorkAt {
    /// The branch; none for every branch, which only an account that sees every branch's
    /// patrons may ask for.
    pub(crate) branch: Option<BranchId>,
    /// The branches offered when they are not all.
    only: Option<Vec<i64>>,
}

impl WorkAt {
    /// Whether the list offers "every branch".
    pub(crate) fn every(&self) -> bool {
        self.only.is_none()
    }

    /// The branches the list offers, with the one it shows chosen.
    pub(crate) fn options(&self, branches: Vec<Named<BranchId>>) -> Vec<DeskOption> {
        branches
            .into_iter()
            .filter(|branch| (self.only.as_ref()).is_none_or(|only| only.contains(&branch.id.0)))
            .map(|branch| DeskOption {
                id: branch.id.0,
                selected: Some(branch.id) == self.branch,
                name: branch.name,
            })
            .collect()
    }
}

/// Where a list of a branch's work opens when the address asks for `chosen`: an account that
/// does not see the patrons of every branch starts at the branch it is at, and one of another
/// branch is refused, as a command there is.
pub(crate) async fn work_at(
    state: &AppState,
    session: &ActiveSession,
    chosen: Option<BranchId>,
    permission: Permission,
) -> Result<WorkAt, Response> {
    let Some(seen) = seen(state, session).await else {
        return Ok(WorkAt {
            branch: chosen,
            only: None,
        });
    };
    let at = || async {
        let within = branches(state, session).await;
        let at = within.iter().find(|branch| branch.selected);
        at.or(within.first()).map(|branch| BranchId(branch.id))
    };
    let open = match chosen {
        Some(chosen) => Some(chosen),
        None => at().await,
    };
    let Some(branch) = open else {
        let t = &state.inner.i18n;
        return Err(refusal_page(
            state,
            StatusCode::FORBIDDEN,
            t.get("staff-reach-refused-title"),
            t.get("patron-sight-nobody"),
            Vec::new(),
            "/equipe",
        ));
    };
    if !seen.contains_key(&branch.0) {
        within_reach(state, session, branch, permission).await?;
    }
    Ok(WorkAt {
        branch: Some(branch),
        only: Some(seen.into_keys().collect()),
    })
}

/// The branches whose patrons the account sees, by id; `None` for every one. What cannot be
/// read is none.
pub(crate) async fn seen(
    state: &AppState,
    session: &ActiveSession,
) -> Option<BTreeMap<i64, String>> {
    let profiles = state.staff_profiles.clone()?;
    let staff = session.identity.id;
    let sight = tokio::task::spawn_blocking(move || profiles.patrons_seen(staff)).await;
    let sight = match sight {
        Ok(Ok(sight)) => sight,
        Ok(Err(_)) | Err(_) => Reach::Only(BTreeSet::new()),
    };
    if sight == Reach::Everywhere {
        return None;
    }
    let mut names = institution_branches(state).await;
    let all = names.len();
    names.retain(|branch, _| sight.covers(BranchId(*branch)));
    (names.len() < all).then_some(names)
}

/// Of the patrons `named` on a list, those `actor` sees, whose names the list shows and its
/// History line keeps, and the others.
pub(crate) fn split(
    desk: &dyn PatronDesk,
    actor: StaffId,
    named: Vec<PatronId>,
) -> Result<(Vec<PatronId>, BTreeMap<PatronId, BranchId>), PatronDeskError> {
    let elsewhere = desk.elsewhere(actor, &named)?;
    let seen = named
        .into_iter()
        .filter(|patron| !elsewhere.contains_key(patron))
        .collect();
    Ok((seen, elsewhere))
}

/// Whose patrons the account sees, in words; `None` when it sees every branch's. It is said
/// beside a search whether or not it found anybody, so it tells nothing of who is elsewhere.
pub(crate) async fn sees_only(state: &AppState, session: &ActiveSession) -> Option<String> {
    let within = seen(state, session).await?;
    let t = &state.inner.i18n;
    if within.is_empty() {
        return Some(t.get("patron-sight-nobody"));
    }
    let names: Vec<&str> = within.values().map(String::as_str).collect();
    Some(t.get_with("patron-sight-only", "branches", &names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_reads_the_patron_of_a_record_and_of_its_parts() {
        let record = Asked::Record(PatronId(7));
        assert_eq!(asked_of("/equipe/leitores/{id}", Some("7")), record);
        let part = "/equipe/leitores/{id}/conta/{line}/recibo";
        assert_eq!(asked_of(part, Some("7")), record);
        for (route, parameter) in [
            ("/equipe/leitores", None),
            ("/equipe/leitores/alteracoes", None),
            ("/equipe/acervo/{id}", Some("7")),
        ] {
            assert_eq!(asked_of(route, parameter), Asked::Nothing, "{route}");
        }
        for unreadable in [None, Some(""), Some("sete"), Some("7 ")] {
            let asked = asked_of("/equipe/leitores/{id}", unreadable);
            assert_eq!(asked, Asked::Unreadable, "{unreadable:?}");
        }
    }
}
