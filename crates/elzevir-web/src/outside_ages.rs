// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/idades`: how many patrons of the session's active branch are outside
//! the ages of their category, and the way to change them at once
//! (docs/specs/circulation/category-ages.md, items 10 to 14).

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::outside_ages::{AgesFilter, CategoryOutside};
use elzevir_app::pending::HubPending;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::AgeSide;
use elzevir_web_templates::{
    I18n, OutsideAgesCount, OutsideAgesRow, PendingChip, StaffOutsideAges,
};

use crate::category_ages::range_text;
use crate::patron_batches::Filled;
use crate::patron_form::manages;
use crate::patrons::{open, today};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/leitores/idades";

/// What the page reads: the port, whose ages, and the name of the branch.
struct Asked {
    reader: Arc<dyn HubPending>,
    filter: AgesFilter,
    branch: Option<String>,
}

/// The page as it opens for `session`: today, at the active branch.
async fn asked(state: &AppState, session: &ActiveSession) -> Option<Asked> {
    let reader = state.pending.clone()?;
    let branch = crate::active_branch::branches(state, session)
        .await
        .into_iter()
        .find(|branch| branch.selected);
    Some(Asked {
        reader,
        filter: AgesFilter {
            day: today(state),
            branch: branch.as_ref().map(|branch| BranchId(branch.id)),
            waiting: state
                .registration
                .as_ref()
                .map(|registration| registration.offer.category),
        },
        branch: branch.map(|branch| branch.name),
    })
}

/// `GET /equipe/leitores/idades`.
pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(asked) = asked(&state, &session).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (reader, filter) = (asked.reader, asked.filter);
    let Ok(Ok(categories)) = tokio::task::spawn_blocking(move || reader.outside_ages(filter)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let policy = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let changes = state.patron_batches.is_some();
    render(&StaffOutsideAges {
        t,
        intro: match asked.branch.as_deref() {
            Some(branch) => t.get_with("outside-ages-intro-branch", "branch", branch),
            None => t.get("outside-ages-intro"),
        },
        by_itself: policy.category_change_by_age().value,
        rows: categories
            .into_iter()
            .map(|category| row(t, filter.branch, category, changes))
            .collect(),
    })
}

fn row(
    t: &I18n,
    branch: Option<BranchId>,
    category: CategoryOutside,
    changes: bool,
) -> OutsideAgesRow {
    let side = |count: u64, side: AgeSide| {
        let next = category.next.as_ref().filter(|_| side == AgeSide::Over);
        let change = (changes && count > 0).then(|| {
            Filled {
                branch,
                category: Some(category.category),
                ages: Some(side),
                new_category: next.map(|(id, _)| *id),
                ..Filled::default()
            }
            .address()
        });
        OutsideAgesCount {
            count,
            change,
            text: match next {
                Some((_, name)) => t.get_with("outside-ages-change-to", "category", name),
                None => t.get("outside-ages-change"),
            },
        }
    };
    OutsideAgesRow {
        over: side(category.over, AgeSide::Over),
        under: side(category.under, AgeSide::Under),
        unknown: category.unknown,
        ages: range_text(t, category.range).unwrap_or_default(),
        category: category.name.clone(),
    }
}

/// How many patrons are over the greatest age of a category that has a next one (item 13);
/// `None` when it cannot be read.
pub(crate) async fn opening_count(state: &AppState, session: &ActiveSession) -> Option<u64> {
    let asked = asked(state, session).await?;
    tokio::task::spawn_blocking(move || asked.reader.grown_patrons(asked.filter).ok())
        .await
        .ok()
        .flatten()
}

/// The count on the Patrons card of the staff home, for those who may do the work; zero is
/// left out.
pub(crate) async fn home_chip(state: &AppState, session: &ActiveSession) -> Option<PendingChip> {
    if !crate::staff_bar::manages_patrons(state, session) {
        return None;
    }
    let count = opening_count(state, session)
        .await
        .filter(|count| *count > 0)?;
    Some(PendingChip {
        module: "hub-patrons",
        text: state
            .inner
            .i18n
            .get_numbers("hub-pending-grown-patrons", &[("count", count)]),
        href: Some(PATH.to_owned()),
    })
}
