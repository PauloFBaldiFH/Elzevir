// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/vencimentos`: the patrons of the session's active branch whose
//! enrolment is about to end, as a work list
//! (docs/specs/circulation/expiry-notices.md, items 17 to 22).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::enrolments_ending::{
    ENDING_PAGE, EndingEnrolment, EndingFilter, EndingOrder, EndingPage,
};
use elzevir_app::pending::HubPending;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_web_templates::{EndingRow, I18n, OverdueSort, PendingChip, StaffEnrolmentsEnding};
use serde::Deserialize;

use crate::desk_registration::{opens_record, patron_url};
use crate::patron_form::manages;
use crate::patrons::{full_name, open, shown, today};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/leitores/vencimentos";

/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// `ordem` of the list by the last day, the default; any other value opens it too.
const BY_DAY: &str = "dia";

/// `ordem` of the list by name.
const BY_NAME: &str = "nome";

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct EndingParams {
    #[serde(default)]
    ordem: String,
    #[serde(default)]
    pagina: String,
    /// The branch, when it is not the session's.
    #[serde(default)]
    biblioteca: String,
}

/// What the list reads: the port, the filter, or none while the library asks for no
/// warning, and the name of the branch.
struct Asked {
    reader: Arc<dyn HubPending>,
    filter: Option<EndingFilter>,
    branch: Option<String>,
}

/// The enrolments the screens warn about today, at every branch; `None` while the library
/// asks for no warning.
pub(crate) async fn warned(state: &AppState, policy: &CirculationPolicy) -> Option<EndingFilter> {
    let days = policy.notify_borrower_departure().value;
    let waiting = crate::patron_registration::waiting_category(state).await;
    EndingFilter::warned(today(state), days).map(|filter| EndingFilter { waiting, ..filter })
}

/// The list as it opens for `session`: the days of the choice and the active branch
/// (items 17 and 18). `None` when they cannot be read.
async fn asked(state: &AppState, session: &ActiveSession, named: Option<i64>) -> Option<Asked> {
    let reader = state.pending.clone()?;
    let settings = state.circulation_settings.clone()?;
    let policy = tokio::task::spawn_blocking(move || settings.policy_in_force())
        .await
        .ok()?
        .ok()?;
    let branch = crate::active_branch::named_or_active(state, session, named).await;
    let filter = warned(state, &policy).await.map(|filter| EndingFilter {
        branch: branch.as_ref().map(|branch| BranchId(branch.id)),
        ..filter
    });
    Some(Asked {
        reader,
        filter,
        branch: branch.map(|branch| branch.name),
    })
}

/// `GET /equipe/leitores/vencimentos?ordem=&pagina=&biblioteca=`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<EndingParams>,
) -> Response {
    let (session, _) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let named = params.biblioteca.trim().parse().ok();
    if let Some(branch) = named
        && let Err(refusal) = crate::patron_sight::work_at(
            &state,
            &session,
            Some(BranchId(branch)),
            Permission::EditPatrons,
        )
        .await
    {
        return refusal;
    }
    let Some(asked) = asked(&state, &session, named).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let Some(filter) = asked.filter else {
        return render(&StaffEnrolmentsEnding {
            t,
            intro: t.get("ending-never"),
            status: None,
            orders: Vec::new(),
            rows: Vec::new(),
            change_url: None,
            previous_url: None,
            next_url: None,
        });
    };
    let order = if params.ordem == BY_NAME {
        EndingOrder::Name
    } else {
        EndingOrder::Day
    };
    let page = params.pagina.trim().parse().unwrap_or(1).clamp(1, MAX_PAGE);
    let reader = asked.reader;
    let read =
        tokio::task::spawn_blocking(move || reader.enrolments_ending(filter, order, page)).await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = pages(read.total);
    if page > last {
        return Redirect::to(&address(order, last, named)).into_response();
    }
    let opens_record = opens_record(&state, &session);
    render(&StaffEnrolmentsEnding {
        t,
        intro: intro(t, filter, asked.branch.as_deref()),
        status: Some(status(t, &read, page)),
        orders: [
            (EndingOrder::Day, "ending-by-day"),
            (EndingOrder::Name, "ending-by-name"),
        ]
        .into_iter()
        .map(|(one, key)| OverdueSort {
            text: t.get(key),
            href: address(one, 1, named),
            current: one == order,
        })
        .collect(),
        change_url: (read.total > 0 && state.batches.patrons.is_some()).then(|| {
            crate::patron_batches::Filled {
                branch: filter.branch,
                ends: Some((filter.from, filter.to)),
                ..Default::default()
            }
            .address()
        }),
        previous_url: (page > 1).then(|| address(order, page - 1, named)),
        next_url: (page < last).then(|| address(order, page + 1, named)),
        rows: read
            .rows
            .into_iter()
            .map(|patron| row(t, patron, opens_record))
            .collect(),
    })
}

/// How many pages a list of `total` patrons has: at least one.
fn pages(total: u64) -> usize {
    usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(ENDING_PAGE)
        .max(1)
}

/// The address of `page` of the list in `order`, at the branch `named`.
fn address(order: EndingOrder, page: usize, named: Option<i64>) -> String {
    let order = match order {
        EndingOrder::Day => BY_DAY,
        EndingOrder::Name => BY_NAME,
    };
    let named = crate::active_branch::naming(named);
    if page > 1 {
        format!("{PATH}?ordem={order}&pagina={page}{named}")
    } else {
        format!("{PATH}?ordem={order}{named}")
    }
}

fn intro(t: &I18n, filter: EndingFilter, branch: Option<&str>) -> String {
    let date = shown(t, filter.to);
    match branch {
        Some(branch) => t.get_texts(
            "ending-intro-branch",
            &[("branch", branch), ("date", &date)],
        ),
        None => t.get_with("ending-intro", "date", &date),
    }
}

fn status(t: &I18n, read: &EndingPage, page: usize) -> String {
    if read.rows.is_empty() {
        return t.get("ending-empty");
    }
    let before = u64::try_from((page - 1).saturating_mul(ENDING_PAGE)).unwrap_or(u64::MAX);
    let shown = u64::try_from(read.rows.len()).unwrap_or(u64::MAX);
    t.get_numbers(
        "ending-range",
        &[
            ("first", before.saturating_add(1)),
            ("last", before.saturating_add(shown)),
            ("total", read.total),
        ],
    )
}

fn row(t: &I18n, patron: EndingEnrolment, opens_record: bool) -> EndingRow {
    EndingRow {
        url: patron_url(patron.patron, opens_record),
        name: full_name(&patron.surname, patron.first_name.as_deref()),
        cardnumber: patron.cardnumber,
        category: patron.category,
        expires: shown(t, patron.expires),
    }
}

/// How many patrons the list has as it opens for `session` (item 21); `None` when it
/// cannot be read, or the library asks for no warning.
pub(crate) async fn opening_count(state: &AppState, session: &ActiveSession) -> Option<u64> {
    let asked = asked(state, session, None).await?;
    let filter = asked.filter?;
    tokio::task::spawn_blocking(move || asked.reader.enrolments_ending_count(filter).ok())
        .await
        .ok()
        .flatten()
}

/// The count on the Patrons card of the staff home, for those who may open the list; zero
/// is left out.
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
            .get_numbers("hub-pending-enrolments-ending", &[("count", count)]),
        href: Some(PATH.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_always_name_the_order() {
        assert_eq!(
            address(EndingOrder::Day, 1, None),
            format!("{PATH}?ordem=dia")
        );
        assert_eq!(
            address(EndingOrder::Day, 2, None),
            format!("{PATH}?ordem=dia&pagina=2")
        );
        assert_eq!(
            address(EndingOrder::Name, 1, None),
            format!("{PATH}?ordem=nome")
        );
        assert_eq!(
            address(EndingOrder::Name, 3, Some(4)),
            format!("{PATH}?ordem=nome&pagina=3&biblioteca=4")
        );
        assert_eq!([0, 1, 50, 51].map(pages), [1, 1, 1, 2]);
    }
}
