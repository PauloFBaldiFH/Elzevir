// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/alegacoes`: the books patrons say they already returned, to be looked
//! for on the shelves of the session's active branch, as a work list that names Items and
//! never a patron (docs/specs/circulation/return-claims.md, items 27 to 29).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::return_claims::{LOOKED_FOR_PER_PAGE, LookedFor};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{ClaimLookedFor, I18n, StaffClaimsToLookFor, url_encode};
use serde::Deserialize;

use crate::overdue_loans::pages;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/alegacoes";

/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct Params {
    #[serde(default)]
    pagina: String,
    /// The branch, when it is not the session's.
    #[serde(default)]
    biblioteca: String,
}

/// `GET /equipe/circulacao/alegacoes?pagina=&biblioteca=`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Response {
    let (session, _) = match crate::patrons::open(&state, &headers, |session| {
        session
            .identity
            .can(elzevir_app::staff::Permission::OperateDesk)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(claims) = state.loan_words.claims.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let page = params.pagina.trim().parse().unwrap_or(1).clamp(1, MAX_PAGE);
    let named = params.biblioteca.trim().parse().ok();
    let branch = crate::active_branch::named_or_active(&state, &session, named).await;
    let at = branch.as_ref().map(|branch| BranchId(branch.id));
    let read = tokio::task::spawn_blocking(move || claims.looked_for(at, page)).await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = pages(read.total);
    if page > last {
        return Redirect::to(&address(last, named)).into_response();
    }
    let opens_item = crate::item_status::marks_items(&state, &session);
    let t = &state.inner.i18n;
    render(&StaffClaimsToLookFor {
        t,
        branch: branch.map(|branch| branch.name),
        status: if read.rows.is_empty() {
            t.get("claims-list-empty")
        } else {
            range(t, page, read.rows.len(), read.total)
        },
        previous_url: (page > 1).then(|| address(page - 1, named)),
        next_url: (page < last).then(|| address(page + 1, named)),
        rows: read
            .rows
            .iter()
            .map(|looked| row(t, looked, opens_item))
            .collect(),
    })
}

/// The address of `page` of the list, at the branch `named`.
fn address(page: usize, named: Option<i64>) -> String {
    let branch = crate::active_branch::naming(named);
    if page > 1 || named.is_some() {
        format!("{PATH}?pagina={page}{branch}")
    } else {
        PATH.to_owned()
    }
}

/// "Books 51 to 100 of 120".
fn range(t: &I18n, page: usize, shown: usize, total: u64) -> String {
    let whole = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let before = whole((page - 1).saturating_mul(LOOKED_FOR_PER_PAGE));
    t.get_numbers(
        "claims-list-range",
        &[
            ("first", before.saturating_add(1)),
            ("last", before.saturating_add(whole(shown))),
            ("total", total),
        ],
    )
}

fn row(t: &I18n, looked: &LookedFor, opens_item: bool) -> ClaimLookedFor {
    let barcode = looked.book.barcode.as_deref();
    ClaimLookedFor {
        location: looked
            .location
            .clone()
            .unwrap_or_else(|| t.get("claims-list-no-location")),
        call_number: looked
            .book
            .call_number
            .clone()
            .unwrap_or_else(|| t.get("claims-list-no-call-number")),
        title: looked.book.title.clone(),
        item_url: barcode
            .filter(|_| opens_item)
            .map(|code| format!("/equipe/circulacao/exemplar?codigo={}", url_encode(code))),
        barcode: barcode.map_or_else(|| t.get("loans-no-barcode"), str::to_owned),
        made: looked.made.date().to_string(),
    }
}
