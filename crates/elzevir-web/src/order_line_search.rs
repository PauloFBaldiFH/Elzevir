// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff search of order lines (docs/specs/acquisitions/orders.md, item 23; Koha:
//! `acqui/histsearch.pl`): a form of criteria over the acquisitions' index, each line
//! found linking its page, its vendor's baskets and its basket.

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::acquisition_search::{LineQuery, MAX_FOUND, MAX_LINE_QUERY_CHARS, StatusWanted};
use elzevir_app::budgets::{Budgets, BudgetsError};
use elzevir_app::order_lines::FoundLine;
use elzevir_app::suggestion_cost::FundChoice;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_web_templates::{BasketChoice, FoundLineRow, I18n, StaffOrderLineSearch};
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::{basket_page, baskets_of, blocking, open};
use crate::circulation::refused;
use crate::order_line_pages::{line_page_of, lines_of};
use crate::patrons::shown;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// The form's fields, as the address carries them.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct SearchParams {
    #[serde(default)]
    titulo: String,
    #[serde(default)]
    isbn: String,
    #[serde(default)]
    fornecedor: String,
    #[serde(default)]
    cesta: String,
    #[serde(default)]
    campos: String,
    #[serde(default)]
    fundo: String,
    #[serde(default)]
    situacao: String,
    #[serde(default)]
    de: String,
    #[serde(default)]
    ate: String,
}

/// `text` cut to the longest a field reads.
fn kept(text: &str) -> String {
    text.chars().take(MAX_LINE_QUERY_CHARS).collect()
}

/// The status the form names: `todas` for every status, a status's stored name for that
/// one, anything else every status but cancelled (Koha's default).
fn status_wanted(text: &str) -> StatusWanted {
    match text {
        "todas" => StatusWanted::Any,
        name => LineStatus::from_name(name).map_or(StatusWanted::NotCancelled, StatusWanted::Only),
    }
}

/// The value of `status` in the form.
fn status_value(status: StatusWanted) -> &'static str {
    match status {
        StatusWanted::NotCancelled => "",
        StatusWanted::Any => "todas",
        StatusWanted::Only(status) => status.as_str(),
    }
}

/// The statuses to choose, `chosen` selected.
fn status_choices(t: &I18n, chosen: StatusWanted) -> Vec<BasketChoice> {
    let plain = [
        (
            StatusWanted::NotCancelled,
            t.get("order-search-not-cancelled"),
        ),
        (StatusWanted::Any, t.get("order-search-any-status")),
    ];
    let each = LineStatus::ALL.into_iter().map(|status| {
        let label = t.get(&format!("order-line-status-{}", status.as_str()));
        (StatusWanted::Only(status), label)
    });
    plain
        .into_iter()
        .chain(each)
        .map(|(status, label)| BasketChoice {
            value: status_value(status).to_owned(),
            label,
            selected: status == chosen,
        })
        .collect()
}

/// A day typed in the form: `Ok(None)` when blank, `Err` when not a day.
fn day(text: &str) -> Result<Option<Date>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse().map(Some).map_err(|_| ())
}

/// The query the form asks, and whether a day typed was not understood.
fn query_of(params: &SearchParams) -> (LineQuery, bool) {
    let from = day(&params.de);
    let to = day(&params.ate);
    let bad_day = from.is_err() || to.is_err();
    let query = LineQuery {
        title: kept(&params.titulo),
        isbn: kept(&params.isbn),
        vendor: kept(&params.fornecedor),
        basket: kept(&params.cesta),
        own: kept(&params.campos),
        fund: params.fundo.trim().parse().ok().map(FundId),
        status: status_wanted(params.situacao.trim()),
        from: from.unwrap_or_default(),
        to: to.unwrap_or_default(),
    };
    (query, bad_day)
}

/// Every fund of every budget, active budgets first: a line is searched by the fund it was
/// ordered on, however old its budget.
pub(crate) fn every_fund(budgets: &dyn Budgets) -> Result<Vec<FundChoice>, BudgetsError> {
    let mut funds = Vec::new();
    for line in budgets.budgets()? {
        for fund in budgets.funds(line.id)? {
            funds.push(FundChoice {
                id: fund.id,
                code: fund.draft.fund.code.as_str().to_owned(),
                name: fund.draft.fund.name,
                budget: line.budget.description.clone(),
                active: line.budget.active,
            });
        }
    }
    Ok(funds)
}

/// One line found, as the table shows it.
pub(crate) fn row(t: &I18n, line: FoundLine) -> FoundLineRow {
    FoundLineRow {
        id: line.id.0,
        href: line_page_of(line.id),
        title: line.title,
        vendor: line.vendor_name,
        vendor_href: baskets_of(line.vendor),
        basket: line.basket_name,
        basket_href: basket_page(line.basket),
        fund: line.fund_code,
        status: t.get(&format!("order-line-status-{}", line.status.as_str())),
        cancelled: line.status == LineStatus::Cancelled,
        copies: t.get_numbers(
            "order-search-copies",
            &[
                ("received", u64::from(line.received)),
                ("quantity", u64::from(line.quantity)),
            ],
        ),
        ordered_on: shown(t, line.ordered_on),
    }
}

/// `GET /equipe/aquisicao/linhas` (item 23): the form, and the lines it finds once it asks
/// for something, the newest first.
pub(crate) async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Response {
    // Only staff who work with baskets search their lines (item 4).
    if let Err(response) = open(&state, &headers) {
        return *response;
    }
    let lines = match lines_of(&state) {
        Ok(lines) => lines,
        Err(response) => return *response,
    };
    let (query, bad_day) = query_of(&params);
    let searched = query.asks_something() && !bad_day;
    let index = state.acquisitions.clone();
    let budgets = state.budgets.clone();
    let asked = query.clone();
    let read = blocking(move || {
        let funds = match &budgets {
            Some(budgets) => every_fund(budgets.as_ref()).map_err(|_| ())?,
            None => Vec::new(),
        };
        let found = match (&index, searched) {
            (Some(index), true) => {
                let ids = index.find_lines(&asked).map_err(|_| ())?;
                Some(lines.found_lines(&ids).map_err(|_| ())?)
            }
            _ => None,
        };
        Ok::<_, ()>((funds, found))
    })
    .await;
    let (funds, found) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let own_fields = match crate::purchase_fields::searches_baskets(&state).await {
        Ok(own_fields) => own_fields,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    if bad_day {
        notices.push(refused(t.get("order-search-bad-day")));
    }
    if searched && index_missing(&state) {
        notices.push(refused(t.get("order-search-unavailable")));
    }
    let found = found.unwrap_or_default();
    let count = u64::try_from(found.len()).unwrap_or(u64::MAX);
    let mut count_text = t.get_numbers("order-search-count", &[("count", count)]);
    if found.len() >= MAX_FOUND {
        count_text = format!(
            "{count_text} {}",
            t.get_numbers("order-search-capped", &[("count", count)])
        );
    }
    render(&StaffOrderLineSearch {
        t,
        notices,
        title: query.title,
        isbn: query.isbn,
        vendor: query.vendor,
        basket: query.basket,
        own_fields: own_fields || !query.own.is_empty(),
        own: query.own,
        funds: fund_groups(t, &funds, params.fundo.trim()),
        statuses: status_choices(t, query.status),
        from: kept(params.de.trim()),
        to: kept(params.ate.trim()),
        searched,
        count: count_text,
        rows: found.into_iter().map(|line| row(t, line)).collect(),
    })
}

/// Whether the server runs without the acquisitions' index.
fn index_missing(state: &AppState) -> bool {
    state.acquisitions.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_named_in_the_address_is_the_one_wanted() {
        assert_eq!(status_wanted(""), StatusWanted::NotCancelled);
        assert_eq!(status_wanted("todas"), StatusWanted::Any);
        assert_eq!(
            status_wanted("partial"),
            StatusWanted::Only(LineStatus::PartlyReceived)
        );
        assert_eq!(status_wanted("other"), StatusWanted::NotCancelled);
        for status in [StatusWanted::NotCancelled, StatusWanted::Any] {
            assert_eq!(status_wanted(status_value(status)), status);
        }
    }

    #[test]
    fn a_day_that_is_not_one_is_refused_and_a_blank_one_left_out() {
        let params = SearchParams {
            de: "2027-03-01".to_owned(),
            ate: "  ".to_owned(),
            fundo: "7".to_owned(),
            ..SearchParams::default()
        };
        let (query, bad_day) = query_of(&params);
        assert!(!bad_day);
        assert_eq!(query.from, Some(jiff::civil::date(2027, 3, 1)));
        assert_eq!((query.to, query.fund), (None, Some(FundId(7))));
        let wrong = SearchParams {
            de: "01/03/2027".to_owned(),
            ..SearchParams::default()
        };
        assert!(query_of(&wrong).1);
    }
}
