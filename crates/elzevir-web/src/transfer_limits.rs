// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/limites`: between which branches the Items of each policy may
//! travel (docs/specs/circulation/transfers.md, item 10).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::Permission;
use elzevir_app::transfers::{MAX_LIMIT_PAIRS, TransferLimitsChange, limits_mark};
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_web_templates::{DeskOption, LimitCell, LimitRow, Notice, StaffTransferLimits};
use serde::Deserialize;

use crate::circulation::{Opened, ok, open_for, refusal_notices, refused};
use crate::security::tokens_match;
use crate::{AppState, render};

/// Whether the operator may set the transfer limits, as [`open_policy`] checks it.
pub(crate) fn sets_limits(state: &AppState, session: &crate::session::ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && session.identity.can(Permission::CirculationPolicy)
}

/// Query string of the page: the policy shown.
#[derive(Deserialize)]
pub(crate) struct LimitsParams {
    politica: Option<i64>,
}

/// The desks, for who changes the library's circulation policy
/// (docs/specs/operations/staff-profiles.md, item 43d).
fn open_policy(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    open_for(state, headers, Permission::CirculationPolicy)
}

async fn codes(state: &AppState) -> Result<CodeLists, Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.codes()).await {
        Ok(Ok(codes)) => Ok(codes),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The grid of one policy: a row per branch it leaves from, a column per branch it goes to.
fn rows(codes: &CodeLists, blocked: &BTreeSet<(BranchId, BranchId)>) -> Vec<LimitRow> {
    codes
        .branches
        .iter()
        .map(|from| LimitRow {
            from: from.name.clone(),
            cells: codes
                .branches
                .iter()
                .map(|to| {
                    if to.id == from.id {
                        LimitCell::Same
                    } else {
                        LimitCell::Pair {
                            key: format!("{}-{}", from.id.0, to.id.0),
                            allowed: !blocked.contains(&(from.id, to.id)),
                            label: format!("{} → {}", from.name, to.name),
                        }
                    }
                })
                .collect(),
        })
        .collect()
}

/// The pairs left unticked in a form that was refused, and the mark it was read with.
struct Typed {
    blocked: Vec<(BranchId, BranchId)>,
    read: String,
}

async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    policy: Option<PolicyId>,
    notices: Vec<Notice>,
    typed: Option<Typed>,
) -> Response {
    let codes = match codes(state).await {
        Ok(codes) => codes,
        Err(response) => return response,
    };
    // Without any policy the page still answers, saying why it has no grid: it is an entry
    // of the Administration hub page, which may not lead to a missing page (§22 item 19).
    if policy.is_none() && codes.policies.is_empty() {
        return render(&StaffTransferLimits {
            t: &state.inner.i18n,
            csrf: &session.csrf,
            policies: Vec::new(),
            policy: 0,
            destinations: Vec::new(),
            rows: Vec::new(),
            read: String::new(),
            notices: vec![ok(state.inner.i18n.get("transfer-limits-no-policy"))],
        });
    }
    let Some(policy) = policy.or_else(|| codes.policies.first().map(|policy| policy.id)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !codes.policies.iter().any(|known| known.id == policy) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(Ok(blocked)) = tokio::task::spawn_blocking(move || loans.transfer_limits(policy)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (blocked, read) = match typed {
        Some(typed) => (typed.blocked, typed.read),
        None => {
            let read = limits_mark(&blocked).as_str().to_owned();
            (blocked, read)
        }
    };
    let blocked: BTreeSet<_> = blocked.into_iter().collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffTransferLimits {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        policies: codes
            .policies
            .iter()
            .map(|known| DeskOption {
                id: known.id.0,
                name: known.name.clone(),
                selected: known.id == policy,
            })
            .collect(),
        policy: policy.0,
        destinations: codes.branches.iter().map(|b| b.name.clone()).collect(),
        rows: rows(&codes, &blocked),
        read,
        notices,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/limites`: the grid of the chosen policy, else the first.
pub(crate) async fn limits(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<LimitsParams>,
) -> Response {
    match open_policy(&state, &headers) {
        Ok(opened) => {
            let policy = params.politica.map(PolicyId);
            page(&state, opened, policy, Vec::new(), None).await
        }
        Err(response) => *response,
    }
}

/// What the form sent: the token, the policy and the pairs left ticked.
struct LimitsForm {
    csrf: String,
    policy: Option<PolicyId>,
    allowed: BTreeSet<(BranchId, BranchId)>,
    /// The mark of the limits as the form showed them; empty when it sent none.
    read: String,
}

fn pair(value: &str) -> Option<(BranchId, BranchId)> {
    let (from, to) = value.split_once('-')?;
    Some((BranchId(from.parse().ok()?), BranchId(to.parse().ok()?)))
}

/// Reads the form, which repeats `allowed`; `None` when it is malformed or too large.
fn read_form(fields: &[(String, String)]) -> Option<LimitsForm> {
    let mut form = LimitsForm {
        csrf: String::new(),
        policy: None,
        allowed: BTreeSet::new(),
        read: String::new(),
    };
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => form.csrf.clone_from(value),
            "read" => form.read.clone_from(value),
            "policy" => form.policy = Some(PolicyId(value.parse().ok()?)),
            "allowed" if form.allowed.len() < MAX_LIMIT_PAIRS => {
                form.allowed.insert(pair(value)?);
            }
            _ => return None,
        }
    }
    Some(form)
}

/// `POST /equipe/circulacao/limites`: every pair left unticked becomes a limit of the
/// policy, as in Koha's page, where a ticked box lets the Items go.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open_policy(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(form) = read_form(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(policy) = form.policy else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let codes = match codes(&state).await {
        Ok(codes) => codes,
        Err(response) => return response,
    };
    let blocked: Vec<_> = codes
        .branches
        .iter()
        .flat_map(|from| codes.branches.iter().map(move |to| (from.id, to.id)))
        .filter(|(from, to)| from != to && !form.allowed.contains(&(*from, *to)))
        .collect();
    let command = CirculationCommand::SetTransferLimits(TransferLimitsChange {
        policy,
        blocked: blocked.clone(),
        read: ReadMark::sent(&form.read),
    });
    let (actor, loans) = (opened.0.identity.id, Arc::clone(&opened.2));
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let mut typed = None;
    let notices = match done {
        Ok(Ok(_)) => vec![ok(t.get("transfer-limits-saved"))],
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            typed = Some(Typed {
                blocked,
                read: form.read,
            });
            refusal_notices(t, &refusal)
        }
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(&state, opened, Some(policy), notices, typed).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_reads_the_ticked_pairs_and_refuses_anything_else() {
        let form = read_form(&fields(&[
            ("csrf", "x"),
            ("policy", "3"),
            ("allowed", "1-2"),
            ("allowed", "2-1"),
            ("read", "seen"),
        ]))
        .unwrap();
        assert_eq!(form.policy, Some(PolicyId(3)));
        assert_eq!(form.read, "seen");
        assert_eq!(
            form.allowed,
            [(BranchId(1), BranchId(2)), (BranchId(2), BranchId(1))].into()
        );
        assert!(read_form(&fields(&[("policy", "3"), ("allowed", "1")])).is_none());
        assert!(read_form(&fields(&[("other", "1")])).is_none());
    }
}
