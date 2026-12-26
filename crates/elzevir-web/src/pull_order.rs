// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/ordem-de-separacao`: the order in which the branches of a network are
//! asked for the copy of a hold (docs/specs/circulation/holds-to-pull.md, item 21).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::holds_to_pull::{PullBy, PullOrderChange};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{Notice, PullOrderRow, StaffPullOrder};

use crate::circulation::{Opened, ok, open_for, refusal_notices, refused};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/ordem-de-separacao";

/// How the name of the field of a branch begins; its number follows.
const PLACE: &str = "place-";

async fn page(state: &AppState, (session, _, loans): Opened, notices: Vec<Notice>) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().map_err(|_| ())?;
        let order = loans.pull_order().map_err(|_| ())?;
        Ok::<_, ()>((codes, order))
    })
    .await;
    let Ok(Ok((codes, order))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let policy = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let unused = if policy.pull_by().value == PullBy::EveryBranch {
        Some(t.get("pull-order-unused"))
    } else {
        let shuffled = policy.pull_shuffled().value;
        shuffled.then(|| t.get("pull-order-shuffled"))
    };
    let rows = order
        .iter()
        .filter_map(|id| codes.branches.iter().find(|branch| branch.id == *id))
        .enumerate()
        .map(|(index, branch)| PullOrderRow {
            id: branch.id.0,
            name: branch.name.clone(),
            place: index + 1,
            label: t.get_with("pull-order-place", "branch", &branch.name),
        })
        .collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPullOrder {
        t,
        csrf: &session.csrf,
        unused,
        rows,
        notices,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/ordem-de-separacao`: every branch with its place.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => page(&state, opened, Vec::new()).await,
        Err(response) => *response,
    }
}

/// The token and the branches in the order of their numbers, the ones without a number left
/// out; of two with the same number, the first of the page comes first. `None` when the form
/// is malformed.
fn read_form(fields: &[(String, String)]) -> Option<(String, Vec<BranchId>)> {
    let mut csrf = String::new();
    let mut places: Vec<(u32, BranchId)> = Vec::new();
    for (name, value) in fields {
        if name == "csrf" {
            csrf.clone_from(value);
            continue;
        }
        let branch = BranchId(name.strip_prefix(PLACE)?.parse().ok()?);
        let value = value.trim();
        if !value.is_empty() {
            places.push((value.parse().ok()?, branch));
        }
    }
    places.sort_by_key(|(place, _)| *place);
    Some((csrf, places.into_iter().map(|(_, branch)| branch).collect()))
}

/// `POST /equipe/circulacao/ordem-de-separacao`: stores the order.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, order)) = read_form(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.0.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = CirculationCommand::SetPullOrder(PullOrderChange { order });
    let (actor, loans) = (opened.0.identity.id, Arc::clone(&opened.2));
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(_)) => vec![ok(t.get("pull-order-saved"))],
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(&state, opened, notices).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_give_the_order_and_a_branch_without_one_is_left_out() {
        let fields = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let read = read_form(&fields(&[
            ("csrf", "x"),
            ("place-4", "2"),
            ("place-7", " 1 "),
            ("place-5", ""),
            ("place-9", "2"),
        ]));
        let order = [7, 4, 9].map(BranchId).to_vec();
        assert_eq!(read, Some(("x".to_owned(), order)));
        assert_eq!(read_form(&fields(&[("place-4", "first")])), None);
        assert_eq!(read_form(&fields(&[("other", "1")])), None);
    }
}
