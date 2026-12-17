// SPDX-License-Identifier: GPL-3.0-or-later
//! The page that copies order lines chosen in the search into an open basket
//! (docs/specs/acquisitions/orders.md, item 21; Koha: `acqui/duplicate_orders.pl`): the
//! lines chosen, a vendor with an open basket, then its open baskets, the fund and the
//! notes given once for every copy.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::baskets::BasketId;
use elzevir_app::order_duplicates::{LineDuplication, MAX_DUPLICATED_LINES};
use elzevir_app::order_lines::{LineChangeRefusal, LineId, LineOutput, OrderLines};
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::MAX_LINE_NOTE;
use elzevir_web_templates::{Notice, StaffOrderLineCopy, TransferBasket, TransferVendor};

use crate::baskets::{Opened, basket_page, blocking, open};
use crate::circulation::refused;
use crate::order_line_pages::{lines_of, send};
use crate::order_line_search::{every_fund, row};
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// Where the search is.
const SEARCH: &str = "/equipe/aquisicao/linhas";

/// Most fields the page reads: the lines chosen and the form's own.
const MAX_FIELDS: usize = MAX_DUPLICATED_LINES + 10;

/// What the page and its form carry.
#[derive(Debug, Default)]
struct Asked {
    csrf: String,
    lines: Vec<LineId>,
    vendor: Option<i64>,
    basket: Option<i64>,
    fund: String,
    note: String,
    vendor_note: String,
}

impl Asked {
    /// The fields of `pairs`, each line once in the order chosen; a page names at most
    /// [`MAX_FIELDS`] fields.
    fn of(pairs: Vec<(String, String)>) -> Self {
        let mut asked = Self::default();
        for (name, value) in pairs.into_iter().take(MAX_FIELDS) {
            match name.as_str() {
                "linha" => {
                    if let Ok(line) = value.trim().parse() {
                        let line = LineId(line);
                        if !asked.lines.contains(&line) {
                            asked.lines.push(line);
                        }
                    }
                }
                "fornecedor" => asked.vendor = value.trim().parse().ok(),
                "cesta" => asked.basket = value.trim().parse().ok(),
                "fundo" => asked.fund = value,
                "nota" => asked.note = value.chars().take(MAX_LINE_NOTE + 1).collect(),
                "nota_fornecedor" => {
                    asked.vendor_note = value.chars().take(MAX_LINE_NOTE + 1).collect();
                }
                "csrf" => asked.csrf = value,
                _ => {}
            }
        }
        asked
    }
}

/// A note given for every copy, `None` when left empty so each copy keeps its own.
fn given(note: &str) -> Option<String> {
    (!note.trim().is_empty()).then(|| note.to_owned())
}

/// `GET /equipe/aquisicao/linhas/copiar` (item 21): the lines chosen in the search, with
/// a vendor's open baskets once one is chosen. Without a line it goes back to the search.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let lines = match lines_of(&state) {
        Ok(lines) => lines,
        Err(response) => return *response,
    };
    let asked = Asked::of(pairs);
    page(&state, &opened, &lines, &asked, Vec::new()).await
}

/// `POST /equipe/aquisicao/linhas/copiar` (item 21): copies the lines into the basket
/// chosen, then shows that basket.
pub(crate) async fn copy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let lines = match lines_of(&state) {
        Ok(lines) => lines,
        Err(response) => return *response,
    };
    let asked = Asked::of(pairs);
    if !tokens_match(&opened.session.csrf, &asked.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(basket) = asked.basket else {
        let notices = vec![refused(t.get("order-copy-no-basket"))];
        return page(&state, &opened, &lines, &asked, notices).await;
    };
    let command = elzevir_app::order_lines::LineCommand::Duplicate(LineDuplication {
        lines: asked.lines.clone(),
        basket: BasketId(basket),
        fund: asked.fund.trim().parse().ok().map(FundId),
        note: given(&asked.note),
        vendor_note: given(&asked.vendor_note),
        today: today(&state),
    });
    match send(&opened, &lines, command).await {
        Ok(Ok(LineOutput::Duplicated(copies))) => {
            let count = copies.len();
            Redirect::to(&format!(
                "{}?copiadas={count}",
                basket_page(BasketId(basket))
            ))
            .into_response()
        }
        Ok(Err(LineChangeRefusal::NoLinesChosen)) => Redirect::to(SEARCH).into_response(),
        Ok(Err(refusal)) => {
            let notices = vec![refused(t.get(refusal.message_key()))];
            page(&state, &opened, &lines, &asked, notices).await
        }
        Ok(Ok(_)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// The page of the lines `asked` names, with `notices`.
async fn page(
    state: &AppState,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    asked: &Asked,
    notices: Vec<Notice>,
) -> Response {
    let reader = Arc::clone(lines);
    let ids = asked.lines.clone();
    let found = match blocking(move || reader.found_lines(&ids)).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    if found.is_empty() {
        return Redirect::to(SEARCH).into_response();
    }
    let (vendors, baskets) = match choices(opened, asked.vendor).await {
        Ok(choices) => choices,
        Err(response) => return *response,
    };
    let budgets = state.budgets.clone();
    let funds = match blocking(move || match &budgets {
        Some(budgets) => every_fund(budgets.as_ref()).map_err(|_| ()),
        None => Ok(Vec::new()),
    })
    .await
    {
        Ok(funds) => funds,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    render(&StaffOrderLineCopy {
        t,
        notices,
        csrf: opened.session.csrf.clone(),
        rows: found.into_iter().map(|line| row(t, line)).collect(),
        vendors,
        chosen: asked.vendor,
        baskets,
        funds: fund_groups(t, &funds, asked.fund.trim()),
        note: asked.note.clone(),
        vendor_note: asked.vendor_note.clone(),
    })
}

/// The vendors with an open basket, by name, and `vendor`'s open baskets once a vendor is
/// chosen.
async fn choices(
    opened: &Opened,
    vendor: Option<i64>,
) -> Result<(Vec<TransferVendor>, Option<Vec<TransferBasket>>), Box<Response>> {
    let baskets = Arc::clone(&opened.baskets);
    let counts = blocking(move || baskets.counts()).await?;
    let vendors = Arc::clone(&opened.vendors);
    let listed = blocking(move || vendors.vendors()).await?;
    let offered = listed
        .into_iter()
        .filter(|line| counts.get(&line.id).is_some_and(|count| count.open > 0))
        .map(|line| TransferVendor {
            selected: vendor == Some(line.id.0),
            id: line.id.0,
            name: line.name,
        })
        .collect();
    let Some(vendor) = vendor else {
        return Ok((offered, None));
    };
    let baskets = Arc::clone(&opened.baskets);
    let open = blocking(move || baskets.baskets(VendorId(vendor)))
        .await?
        .into_iter()
        .filter(|basket| basket.closed_on.is_none())
        .map(|basket| TransferBasket {
            id: basket.id.0,
            name: basket.name,
        })
        .collect();
    Ok((offered, Some(open)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_chosen_are_read_once_each_in_their_order() {
        let pairs = [
            ("linha", "4"),
            ("linha", "2"),
            ("linha", "4"),
            ("linha", "x"),
        ]
        .into_iter()
        .chain([("cesta", "9"), ("nota", "  ")])
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let asked = Asked::of(pairs);
        assert_eq!(asked.lines, [LineId(4), LineId(2)]);
        assert_eq!(asked.basket, Some(9));
        assert_eq!(given(&asked.note), None);
        assert_eq!(given("Doação"), Some("Doação".to_owned()));
    }
}
