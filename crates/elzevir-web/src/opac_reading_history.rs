// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own reading history on the OPAC account
//! (docs/specs/opac/patron-account.md, items 54 to 58): shown only while the patron keeps
//! one, a page at a time, never stored by a cache.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{MethodRouter, get};
use elzevir_app::patron_account::{HistoryAsk, HistoryOrder, ReadLoan, ReadingHistoryPage};
use elzevir_web_templates::{HistoryLoan, HistoryOrderLink, I18n, OpacReadingHistory};
use jiff::Span;
use jiff::civil::Date;
use serde::Deserialize;

use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// Query string of `/conta/historico` and of the same list for the staff.
#[derive(Deserialize)]
pub(crate) struct HistoryParams {
    /// The page, from 1; anything else reads as the first.
    pagina: Option<String>,
    /// The order, as [`HistoryOrder::code`] names it.
    ordem: Option<String>,
    /// Words of the title or main author (spec, item 71).
    busca: Option<String>,
}

/// `/conta/historico`: reading the history, and the choice that keeps it or stops
/// keeping it (spec, items 26 and 54).
pub(crate) fn routes() -> MethodRouter<AppState> {
    get(page).post(crate::opac_holds::set_history)
}

/// The first day still inside a retention period of `days` that ends `today`; `None`
/// without a period, or when it reaches before the calendar.
pub(crate) fn kept_from(today: Date, days: Option<u32>) -> Option<Date> {
    let span = Span::new().try_days(i64::from(days?)).ok()?;
    today.checked_sub(span).ok()
}

/// The page the address asks for, inside the retention period in force.
pub(crate) fn ask_of(state: &AppState, params: HistoryParams) -> HistoryAsk {
    HistoryAsk {
        page: params
            .pagina
            .as_deref()
            .and_then(|page| page.parse().ok())
            .unwrap_or(1),
        order: HistoryOrder::from_code(params.ordem.as_deref().unwrap_or_default()),
        kept_from: kept_from(today(state), state.inner.config.reading_history_days),
        search: params
            .busca
            .map(|search| search.trim().to_owned())
            .filter(|search| !search.is_empty()),
    }
}

/// `GET /conta/historico`: the returned loans the library keeps for the patron signed in
/// (spec, items 54 to 58). Without the patron's consent the page does not exist.
///
/// Koha: `opac/opac-readingrecord.pl`.
async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<HistoryParams>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let patron = session.identity.id;
    let days = state.inner.config.reading_history_days;
    let ask = ask_of(&state, params);
    let shown = ask.clone();
    let read = tokio::task::spawn_blocking(move || accounts.reading_history(patron, ask)).await;
    match read {
        Ok(Ok(Some(history))) => {
            let savings =
                crate::opac_virtual_card::savings(&state, patron, |pages| pages.history).await;
            let page = view(&state.inner.i18n, &history, &shown, days);
            no_store(render(&OpacReadingHistory { savings, ..page }))
        }
        // No consent now, or the patron is gone: as any address the OPAC does not have.
        Ok(Ok(None)) => no_store(crate::opac::not_found(&state)),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `GET /conta/historico/exportar`: the whole history the page would list, as CSV, under
/// the same consent (spec, item 72). Not logged, as the page is not.
pub(crate) async fn export(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let patron = session.identity.id;
    let from = kept_from(today(&state), state.inner.config.reading_history_days);
    let read =
        tokio::task::spawn_blocking(move || accounts.whole_reading_history(patron, from)).await;
    match read {
        Ok(Ok(Some(loans))) => csv(&state.inner.i18n, &loans),
        Ok(Ok(None)) => no_store(crate::opac::not_found(&state)),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The loans as CSV, with the header in the page's language (item 72).
fn csv(t: &I18n, loans: &[ReadLoan]) -> Response {
    use crate::inventory::cell;
    let header_row = [
        "opac-history-column-title",
        "opac-history-column-author",
        "opac-history-column-issued",
        "opac-history-column-returned",
    ]
    .map(|key| cell(&t.get(key)))
    .join(",");
    let mut body = header_row;
    body.push_str("\r\n");
    for loan in loans {
        let title = loan
            .title
            .clone()
            .unwrap_or_else(|| t.get("opac-history-untitled"));
        let row = [
            cell(&title),
            cell(loan.author.as_deref().unwrap_or_default()),
            loan.issued.to_string(),
            loan.returned.to_string(),
        ]
        .join(",");
        body.push_str(&row);
        body.push_str("\r\n");
    }
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"historico-de-leitura.csv\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// The address of `page` in `order`, keeping the search (spec, item 71).
fn url(order: HistoryOrder, page: usize, search: Option<&str>) -> String {
    let search = search.map_or_else(String::new, |search| {
        format!("&busca={}", crate::staff_bar::query_value(search))
    });
    format!(
        "/conta/historico?ordem={}&pagina={page}{search}",
        order.code()
    )
}

fn view<'a>(
    t: &'a I18n,
    history: &ReadingHistoryPage,
    ask: &HistoryAsk,
    days: Option<u32>,
) -> OpacReadingHistory<'a> {
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let pages = history.pages();
    let page = history.page;
    let (order, search) = (ask.order, ask.search.as_deref());
    let count_key = if search.is_some() {
        "opac-history-found"
    } else {
        "opac-history-count"
    };
    OpacReadingHistory {
        t,
        count: t.get_numbers(count_key, &[("count", number(history.total))]),
        search: search.map(str::to_owned),
        page_text: t.get_numbers(
            "opac-history-page",
            &[("page", number(page)), ("pages", number(pages))],
        ),
        retention: days
            .map(|days| t.get_numbers("opac-history-retention", &[("days", u64::from(days))])),
        savings: None,
        orders: [
            (HistoryOrder::Returned, "opac-history-order-date"),
            (HistoryOrder::Title, "opac-history-order-title"),
            (HistoryOrder::Author, "opac-history-order-author"),
        ]
        .into_iter()
        .map(|(offered, key)| HistoryOrderLink {
            label: t.get(key),
            url: url(offered, 1, search),
            current: offered == order,
        })
        .collect(),
        first: (page - 1)
            .saturating_mul(elzevir_app::patron_account::HISTORY_PAGE)
            .saturating_add(1),
        loans: history.loans.iter().map(|loan| line(t, loan)).collect(),
        previous: (page > 1).then(|| url(order, page - 1, search)),
        next: (page < pages).then(|| url(order, page + 1, search)),
    }
}

fn line(t: &I18n, loan: &ReadLoan) -> HistoryLoan {
    HistoryLoan {
        title: loan
            .title
            .clone()
            .unwrap_or_else(|| t.get("opac-history-untitled")),
        author: loan.author.clone(),
        url: loan.record.map(|record| format!("/record/{}", record.0)),
        dates: t.get_texts(
            "opac-history-dates",
            &[
                ("issued", &shown(t, loan.issued)),
                ("returned", &shown(t, loan.returned)),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_retention_period_gives_the_first_day_still_kept() {
        let today = Date::constant(2026, 12, 20);
        assert_eq!(kept_from(today, None), None);
        assert_eq!(kept_from(today, Some(0)), Some(today));
        assert_eq!(
            kept_from(today, Some(730)),
            Some(Date::constant(2024, 12, 20))
        );
        assert_eq!(kept_from(today, Some(u32::MAX)), None);
    }
}
