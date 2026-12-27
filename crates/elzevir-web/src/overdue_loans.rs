// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/atrasados`: the loans overdue at the session's active branch, as a
//! work list that names Items and never a patron (docs/specs/circulation/overdue-list.md).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::overdue_loans::{OverdueLoan, OverdueOrder, OverduePage, ROWS_PER_PAGE};
use elzevir_web_templates::{I18n, OverdueRow, OverdueSort, StaffOverdueLoans, url_encode};
use jiff::civil::Date;
use serde::Deserialize;

use crate::return_when::moment;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PATH: &str = "/equipe/circulacao/atrasados";

/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// `ordem` of the list by due time, the default; any other value opens it too.
const BY_DUE: &str = "vencimento";

/// `ordem` of the list by title.
const BY_TITLE: &str = "titulo";

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct OverdueParams {
    #[serde(default)]
    ordem: String,
    #[serde(default)]
    pagina: String,
    /// The branch, when it is not the session's.
    #[serde(default)]
    biblioteca: String,
}

/// `GET /equipe/circulacao/atrasados?ordem=&pagina=&biblioteca=`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<OverdueParams>,
) -> Response {
    let (session, _) = match crate::patrons::open(&state, &headers, |session| {
        session
            .identity
            .can(elzevir_app::staff::Permission::OperateDesk)
    }) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(reader) = state.pending.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let order = if params.ordem == BY_TITLE {
        OverdueOrder::Title
    } else {
        OverdueOrder::Due
    };
    let page = params.pagina.trim().parse().unwrap_or(1).clamp(1, MAX_PAGE);
    let named = params.biblioteca.trim().parse().ok();
    let branch = crate::active_branch::named_or_active(&state, &session, named).await;
    let at = branch
        .as_ref()
        .map(|branch| elzevir_domain::catalog::BranchId(branch.id));
    let now = jiff::Timestamp::now();
    let read =
        tokio::task::spawn_blocking(move || reader.overdue_loans(now, at, order, page)).await;
    let Ok(Ok(read)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = pages(read.total);
    if page > last {
        return Redirect::to(&address(order, last, named)).into_response();
    }
    let opens_item = crate::item_status::marks_items(&state, &session);
    let today = now.to_zoned(state.inner.config.time_zone.clone()).date();
    let t = &state.inner.i18n;
    render(&StaffOverdueLoans {
        t,
        branch: branch.map(|branch| branch.name),
        status: status(t, &read, page),
        orders: [
            (OverdueOrder::Due, "overdue-by-due"),
            (OverdueOrder::Title, "overdue-by-title"),
        ]
        .into_iter()
        .map(|(one, key)| OverdueSort {
            text: t.get(key),
            href: address(one, 1, named),
            current: one == order,
        })
        .collect(),
        previous_url: (page > 1).then(|| address(order, page - 1, named)),
        next_url: (page < last).then(|| address(order, page + 1, named)),
        rows: read
            .rows
            .iter()
            .map(|loan| row(t, loan, today, opens_item))
            .collect(),
    })
}

/// How many pages a list of `total` rows has: at least one.
pub(crate) fn pages(total: u64) -> usize {
    usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(ROWS_PER_PAGE)
        .max(1)
}

/// The address of `page` of the list in `order`, at the branch `named`.
fn address(order: OverdueOrder, page: usize, named: Option<i64>) -> String {
    let order = match order {
        OverdueOrder::Due => BY_DUE,
        OverdueOrder::Title => BY_TITLE,
    };
    let named = crate::active_branch::naming(named);
    if page > 1 {
        format!("{PATH}?ordem={order}&pagina={page}{named}")
    } else {
        format!("{PATH}?ordem={order}{named}")
    }
}

fn status(t: &I18n, read: &OverduePage, page: usize) -> String {
    if read.rows.is_empty() {
        return t.get("overdue-empty");
    }
    range(t, page, ROWS_PER_PAGE, (read.rows.len(), read.total))
}

/// "Loans 51 to 100 of 120": the `shown` rows of `page` and the list's total.
pub(crate) fn range(
    t: &I18n,
    page: usize,
    per_page: usize,
    (shown, total): (usize, u64),
) -> String {
    let before = u64::try_from((page - 1).saturating_mul(per_page)).unwrap_or(u64::MAX);
    let shown = u64::try_from(shown).unwrap_or(u64::MAX);
    t.get_numbers(
        "loans-range",
        &[
            ("first", before.saturating_add(1)),
            ("last", before.saturating_add(shown)),
            ("total", total),
        ],
    )
}

fn row(t: &I18n, loan: &OverdueLoan, today: Date, opens_item: bool) -> OverdueRow {
    let days = u64::try_from(loan.days_late(today)).unwrap_or(0);
    OverdueRow {
        item_url: loan
            .barcode
            .as_deref()
            .filter(|_| opens_item)
            .map(|barcode| format!("/equipe/circulacao/exemplar?codigo={}", url_encode(barcode))),
        barcode: loan
            .barcode
            .clone()
            .unwrap_or_else(|| t.get("loans-no-barcode")),
        title: loan.title.clone(),
        due: moment(t, loan.due),
        late: t.get_numbers("overdue-days", &[("count", days)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_always_name_the_order() {
        assert_eq!(
            address(OverdueOrder::Due, 1, None),
            format!("{PATH}?ordem=vencimento")
        );
        assert_eq!(
            address(OverdueOrder::Due, 2, None),
            format!("{PATH}?ordem=vencimento&pagina=2")
        );
        assert_eq!(
            address(OverdueOrder::Title, 3, None),
            format!("{PATH}?ordem=titulo&pagina=3")
        );
        assert_eq!([0, 1, 50, 51].map(pages), [1, 1, 1, 2]);
    }
}
