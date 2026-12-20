// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's own reading history on the OPAC account
//! (docs/specs/opac/patron-account.md, items 54 to 58): shown only while the patron keeps
//! one, a page at a time, never stored by a cache.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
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

/// Query string of `/conta/historico`.
#[derive(Deserialize)]
pub(crate) struct HistoryParams {
    /// The page, from 1; anything else reads as the first.
    pagina: Option<String>,
    /// The order, as [`HistoryOrder::code`] names it.
    ordem: Option<String>,
}

/// `/conta/historico`: reading the history, and the choice that keeps it or stops
/// keeping it (spec, items 26 and 54).
pub(crate) fn routes() -> MethodRouter<AppState> {
    get(page).post(crate::opac_holds::set_history)
}

/// The first day still inside a retention period of `days` that ends `today`; `None`
/// without a period, or when it reaches before the calendar.
fn kept_from(today: Date, days: Option<u32>) -> Option<Date> {
    let span = Span::new().try_days(i64::from(days?)).ok()?;
    today.checked_sub(span).ok()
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
    let ask = HistoryAsk {
        page: params
            .pagina
            .as_deref()
            .and_then(|page| page.parse().ok())
            .unwrap_or(1),
        order: HistoryOrder::from_code(params.ordem.as_deref().unwrap_or_default()),
        kept_from: kept_from(today(&state), days),
    };
    let read = tokio::task::spawn_blocking(move || accounts.reading_history(patron, ask)).await;
    match read {
        Ok(Ok(Some(history))) => {
            no_store(render(&view(&state.inner.i18n, &history, ask.order, days)))
        }
        // No consent now, or the patron is gone: as any address the OPAC does not have.
        Ok(Ok(None)) => no_store(crate::opac::not_found(&state)),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The address of `page` in `order`.
fn url(order: HistoryOrder, page: usize) -> String {
    format!("/conta/historico?ordem={}&pagina={page}", order.code())
}

fn view<'a>(
    t: &'a I18n,
    history: &ReadingHistoryPage,
    order: HistoryOrder,
    days: Option<u32>,
) -> OpacReadingHistory<'a> {
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let pages = history.pages();
    let page = history.page;
    OpacReadingHistory {
        t,
        count: t.get_numbers("opac-history-count", &[("count", number(history.total))]),
        page_text: t.get_numbers(
            "opac-history-page",
            &[("page", number(page)), ("pages", number(pages))],
        ),
        retention: days
            .map(|days| t.get_numbers("opac-history-retention", &[("days", u64::from(days))])),
        orders: [
            (HistoryOrder::Returned, "opac-history-order-date"),
            (HistoryOrder::Title, "opac-history-order-title"),
            (HistoryOrder::Author, "opac-history-order-author"),
        ]
        .into_iter()
        .map(|(offered, key)| HistoryOrderLink {
            label: t.get(key),
            url: url(offered, 1),
            current: offered == order,
        })
        .collect(),
        first: (page - 1)
            .saturating_mul(elzevir_app::patron_account::HISTORY_PAGE)
            .saturating_add(1),
        loans: history.loans.iter().map(|loan| line(t, loan)).collect(),
        previous: (page > 1).then(|| url(order, page - 1)),
        next: (page < pages).then(|| url(order, page + 1)),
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
