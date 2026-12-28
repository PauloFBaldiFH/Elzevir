// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits in purchasing (docs/specs/acquisitions/fund-in-view.md, items 5 to 10): the
//! funds near their limit, the baskets left open and the lines of uncertain price, with
//! the counts the hub shows of them.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::purchase_overview::{
    BasketLeftOpen, FundNearLimit, PENDINGS_PER_PAGE, PurchaseOverview, UncertainPrice,
};
use elzevir_web_templates::{
    I18n, Notice, PendingCell, PendingColumn, PendingTab, StaffPurchasePendings,
};
use jiff::ToSpan;
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::{basket_page, blocking, keeps_baskets};
use crate::budgets::{amount_text, balance_text, keeps_budgets};
use crate::circulation::refused;
use crate::order_line_pages::line_page_of;
use crate::patrons::{shown, today};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's address.
const PATH: &str = "/equipe/aquisicao/pendencias";

/// A basket is left open after this many days, unless the page asks for others (item 6).
const DAYS: u16 = 30;

/// Most days the page asks for: ten years.
const MAX_DAYS: u16 = 3_650;

/// The page's route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(show))
}

impl AppState {
    /// Connects the money and the pending lists of purchasing
    /// (docs/specs/acquisitions/fund-in-view.md). Without them the page answers 404 and
    /// the line form shows no fund.
    #[must_use]
    pub fn with_purchase_overview(mut self, overview: Arc<dyn PurchaseOverview>) -> Self {
        self.purchases.overview = Some(overview);
        self
    }
}

/// The three lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    /// The funds near their limit.
    Funds,
    /// The baskets left open.
    Baskets,
    /// The lines of uncertain price.
    Prices,
}

impl List {
    const ALL: [Self; 3] = [Self::Funds, Self::Baskets, Self::Prices];

    /// Its name in the address.
    const fn name(self) -> &'static str {
        match self {
            Self::Funds => "verbas",
            Self::Baskets => "cestas",
            Self::Prices => "precos",
        }
    }

    /// Its name on the page.
    const fn title(self) -> &'static str {
        match self {
            Self::Funds => "purchase-pendings-funds",
            Self::Baskets => "purchase-pendings-baskets",
            Self::Prices => "purchase-pendings-prices",
        }
    }

    /// What it holds and why.
    const fn hint(self) -> &'static str {
        match self {
            Self::Funds => "purchase-pendings-funds-hint",
            Self::Baskets => "purchase-pendings-baskets-hint",
            Self::Prices => "purchase-pendings-prices-hint",
        }
    }

    /// In which order it comes.
    const fn order(self) -> &'static str {
        match self {
            Self::Funds => "list-order-funds",
            Self::Baskets | Self::Prices => "list-order-oldest",
        }
    }

    /// Whether the person may read it: the funds with the budgets, the others with the
    /// baskets (item 8).
    fn allowed(self, state: &AppState, session: &ActiveSession) -> bool {
        match self {
            Self::Funds => keeps_budgets(state, session),
            Self::Baskets | Self::Prices => keeps_baskets(state, session),
        }
    }
}

/// Whether the person may open the page, for at least one of its lists.
pub(crate) fn keeps_pendings(state: &AppState, session: &ActiveSession) -> bool {
    state.purchases.overview.is_some() && List::ALL.iter().any(|list| list.allowed(state, session))
}

/// Query string of the page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Asked {
    #[serde(default)]
    lista: String,
    #[serde(default)]
    dias: String,
    #[serde(default)]
    pagina: Option<usize>,
}

/// The day before which an open basket was left open for more than `days`.
fn before(today: Date, days: u16) -> Date {
    today
        .checked_sub(i64::from(days).days())
        .unwrap_or(Date::MIN)
}

/// How many entries `list` has as it opens, with the address that opens it, for the hub;
/// `None` when it cannot be read or is not the person's.
pub(crate) async fn opening_count(
    state: &AppState,
    session: &ActiveSession,
    list: List,
) -> Option<(u64, Option<String>)> {
    if !list.allowed(state, session) {
        return None;
    }
    let overview = state.purchases.overview.clone()?;
    let values = state.technical().fund_values();
    let day = before(today(state), DAYS);
    let count = tokio::task::spawn_blocking(move || {
        Ok::<_, elzevir_app::order_lines::LinesError>(match list {
            List::Funds => overview.funds_near_limit(values)?.len() as u64,
            List::Baskets => u64::from(overview.baskets_left_open(day, 0)?.total),
            List::Prices => u64::from(overview.uncertain_prices(0)?.total),
        })
    });
    let count = count.await.ok()?.ok()?;
    Some((count, Some(format!("{PATH}?lista={}", list.name()))))
}

/// A column named by `key`.
fn column(t: &I18n, key: &str, number: bool) -> PendingColumn {
    PendingColumn {
        label: t.get(key),
        number,
    }
}

/// A cell that says `text`.
fn text(text: impl Into<String>) -> PendingCell {
    PendingCell {
        text: text.into(),
        href: None,
    }
}

/// A cell that opens `href`.
fn link(text: impl Into<String>, href: String) -> PendingCell {
    PendingCell {
        text: text.into(),
        href: Some(href),
    }
}

/// The columns and rows of one list.
struct Table {
    columns: Vec<PendingColumn>,
    rows: Vec<Vec<PendingCell>>,
    total: u64,
}

fn funds_table(t: &I18n, funds: &[FundNearLimit], page: usize) -> Table {
    let row = |found: &FundNearLimit| {
        vec![
            link(
                format!("{} – {}", found.code, found.name),
                format!("/equipe/aquisicao/orcamentos/{}", found.budget.0),
            ),
            text(&found.budget_name),
            text(amount_text(t, found.allocated)),
            text(balance_text(t, found.own.ordered)),
            text(balance_text(t, found.own.spent)),
            text(balance_text(t, found.own.available(found.allocated))),
            text(
                found
                    .warnings
                    .iter()
                    .map(|warning| crate::fund_uses::warning_text(t, *warning))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        ]
    };
    Table {
        columns: vec![
            column(t, "order-line-fund", false),
            column(t, "late-orders-budget", false),
            column(t, "funds-allocated", true),
            column(t, "funds-ordered", true),
            column(t, "funds-spent", true),
            column(t, "funds-available", true),
            column(t, "purchase-pendings-why", false),
        ],
        rows: funds
            .iter()
            .skip(page.saturating_mul(PENDINGS_PER_PAGE))
            .take(PENDINGS_PER_PAGE)
            .map(row)
            .collect(),
        total: funds.len() as u64,
    }
}

fn baskets_table(t: &I18n, baskets: &[BasketLeftOpen], total: u64, today: Date) -> Table {
    let row = |found: &BasketLeftOpen| {
        let days = today
            .since(found.created_on)
            .map_or(0, |span| span.get_days());
        vec![
            link(&found.name, basket_page(found.basket)),
            text(&found.vendor),
            text(shown(t, found.created_on)),
            text(days.to_string()),
            text(found.lines.to_string()),
        ]
    };
    Table {
        columns: vec![
            column(t, "late-orders-basket", false),
            column(t, "late-orders-vendor", false),
            column(t, "late-orders-basket-created", false),
            column(t, "purchase-pendings-days-open", true),
            column(t, "purchase-pendings-lines", true),
        ],
        rows: baskets.iter().map(row).collect(),
        total,
    }
}

fn prices_table(t: &I18n, lines: &[UncertainPrice], total: u64) -> Table {
    let row = |found: &UncertainPrice| {
        let title = found
            .title
            .clone()
            .unwrap_or_else(|| t.get("purchase-pendings-no-record"));
        vec![
            link(title, line_page_of(found.line)),
            link(&found.basket_name, basket_page(found.basket)),
            text(&found.vendor),
            text(&found.fund),
            text(found.quantity.to_string()),
            text(amount_text(t, found.estimated)),
        ]
    };
    Table {
        columns: vec![
            column(t, "order-line-record", false),
            column(t, "late-orders-basket", false),
            column(t, "late-orders-vendor", false),
            column(t, "order-line-fund", false),
            column(t, "order-line-quantity", true),
            column(t, "order-line-estimated", true),
        ],
        rows: lines.iter().map(row).collect(),
        total,
    }
}

/// Reads page `page` of `list`; `days` is for the baskets.
async fn read(
    state: &AppState,
    overview: Arc<dyn PurchaseOverview>,
    list: List,
    days: u16,
    page: usize,
) -> Result<Table, Box<Response>> {
    let t = &state.inner.i18n;
    let today = today(state);
    match list {
        List::Funds => {
            let values = state.technical().fund_values();
            let funds = blocking(move || overview.funds_near_limit(values)).await?;
            Ok(funds_table(t, &funds, page))
        }
        List::Baskets => {
            let day = before(today, days);
            let found = blocking(move || overview.baskets_left_open(day, page)).await?;
            Ok(baskets_table(t, &found.entries, found.total.into(), today))
        }
        List::Prices => {
            let found = blocking(move || overview.uncertain_prices(page)).await?;
            Ok(prices_table(t, &found.entries, found.total.into()))
        }
    }
}

/// The days asked, and whether what was typed could be read.
fn days_asked(typed: &str) -> (u16, bool) {
    match typed.trim() {
        "" => (DAYS, true),
        typed => match typed.parse::<u16>() {
            Ok(days) if days <= MAX_DAYS => (days, true),
            _ => (DAYS, false),
        },
    }
}

/// `GET /equipe/aquisicao/pendencias` (items 8 and 9).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(overview) = state.purchases.overview.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let lists: Vec<List> = List::ALL
        .into_iter()
        .filter(|list| list.allowed(&state, &session))
        .collect();
    let wanted = lists.iter().find(|list| list.name() == asked.lista);
    let Some(list) = wanted.or_else(|| lists.first()).copied() else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let t = &state.inner.i18n;
    let (days, read_well) = days_asked(&asked.dias);
    let page = asked.pagina.unwrap_or(1).max(1);
    let table = match read(&state, overview, list, days, page - 1).await {
        Ok(table) => table,
        Err(response) => return *response,
    };
    let address = |page: usize| match list {
        List::Baskets => format!("{PATH}?lista={}&dias={days}&pagina={page}", list.name()),
        List::Funds | List::Prices => format!("{PATH}?lista={}&pagina={page}", list.name()),
    };
    let pages = usize::try_from(table.total)
        .unwrap_or(usize::MAX)
        .div_ceil(PENDINGS_PER_PAGE);
    render(&StaffPurchasePendings {
        t,
        notices: (!read_well)
            .then(|| {
                refused(t.get_numbers(
                    "purchase-pendings-days-refused",
                    &[("most", u64::from(MAX_DAYS)), ("days", u64::from(DAYS))],
                ))
            })
            .into_iter()
            .collect::<Vec<Notice>>(),
        tabs: lists
            .iter()
            .map(|other| PendingTab {
                href: format!("{PATH}?lista={}", other.name()),
                title: t.get(other.title()),
                current: *other == list,
            })
            .collect(),
        title: t.get(list.title()),
        hint: t.get(list.hint()),
        days: (list == List::Baskets).then(|| days.to_string()),
        list: list.name(),
        count: t.get_numbers("purchase-pendings-count", &[("count", table.total)]),
        order: t.get(list.order()),
        columns: table.columns,
        rows: table.rows,
        previous: (page > 1).then(|| address(page - 1)),
        next: (page < pages).then(|| address(page + 1)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_days_are_thirty_unless_a_number_up_to_ten_years_is_typed() {
        assert_eq!(days_asked(""), (30, true));
        assert_eq!(days_asked(" 0 "), (0, true));
        assert_eq!(days_asked("3650"), (3_650, true));
        for typed in ["3651", "-1", "ten", "99999999"] {
            assert_eq!(days_asked(typed), (30, false), "{typed}");
        }
        let today = jiff::civil::date(2027, 3, 31);
        assert_eq!(before(today, 30), jiff::civil::date(2027, 3, 1));
    }
}
