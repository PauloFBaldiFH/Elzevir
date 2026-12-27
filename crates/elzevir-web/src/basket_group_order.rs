// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of a closed basket group as a PDF (docs/specs/acquisitions/orders.md, item 9),
//! typeset by the printer in place of Koha's `printbasketgrouppdf`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::basket_groups::{GroupId, StoredGroup};
use elzevir_app::baskets::BasketId;
use elzevir_app::order_lines::StoredLine;
use elzevir_app::printing::{GroupOrder, GroupOrderBasket, GroupOrderLine, GroupOrderTexts};
use elzevir_domain::acquisitions::basket_group::Delivery;
use elzevir_domain::acquisitions::basket_totals::{LineSum, basket_totals, line_total};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use elzevir_domain::technical_policy::OrderColumns;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::basket_groups::{Opened, branches, delivery_shown, open, stored_group};
use crate::baskets::{blocking, unavailable, vendor_of};
use crate::budgets::{amount_text, balance_text, decimal_mark};
use crate::order_line_pages::line_sum;
use crate::patrons::shown;
use crate::serials::patterns::today;
use crate::vendor_purchasing::scaled_text;

/// `GET /equipe/aquisicao/grupos/{id}/pdf`: the closed group's order. An open group is
/// closed first (Koha: `closeandprint`), so its order is refused here.
pub(crate) async fn pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(printer) = state.printer.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let stored = match stored_group(&opened, GroupId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    if !stored.closed {
        return StatusCode::CONFLICT.into_response();
    }
    let order = match order_of(&state, &opened, &stored).await {
        Ok(order) => order,
        Err(response) => return *response,
    };
    let name = format!("{}.pdf", file_name(&stored.group.name));
    match tokio::task::spawn_blocking(move || printer.basket_group_order(&order)).await {
        Ok(Ok(pdf)) => {
            let disposition = format!("inline; filename=\"{name}\"");
            let mut response = pdf.into_response();
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/pdf"),
            );
            if let Ok(value) = HeaderValue::from_str(&disposition) {
                headers.insert(header::CONTENT_DISPOSITION, value);
            }
            response
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// The group's name as a file name: ASCII letters, digits and dashes, as a header holds.
pub(crate) fn file_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = kept.trim_matches('-');
    if trimmed.is_empty() {
        "pedido".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The lines of each basket of `stored` that are not cancelled, and each record's ISBN.
struct Read {
    names: BTreeMap<BasketId, String>,
    lines: Vec<(BasketId, Vec<StoredLine>)>,
    isbns: BTreeMap<InstanceId, String>,
}

async fn read(
    state: &AppState,
    opened: &Opened,
    stored: &StoredGroup,
) -> Result<Read, Box<Response>> {
    let Some(order_lines) = state.order_lines.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let baskets = Arc::clone(&opened.baskets);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let vendor = stored.vendor;
    let ids = stored.baskets.clone();
    blocking(move || {
        let names = baskets
            .baskets(vendor)
            .map_err(|_| ())?
            .into_iter()
            .map(|line| (line.id, line.name))
            .collect();
        let mut lines = Vec::new();
        let mut isbns = BTreeMap::new();
        for id in ids {
            let kept: Vec<StoredLine> = order_lines
                .lines(id)
                .map_err(|_| ())?
                .into_iter()
                .filter(|line| line.status != LineStatus::Cancelled)
                .collect();
            for instance in kept.iter().filter_map(|line| line.instance) {
                if isbns.contains_key(&instance) {
                    continue;
                }
                let isbn = catalog
                    .instance(instance)
                    .map_err(|_| ())?
                    .and_then(|view| {
                        view.identifiers
                            .into_iter()
                            .find(|(kind, _)| *kind == IdentifierKind::Isbn)
                            .map(|(_, value)| value)
                    })
                    .unwrap_or_default();
                isbns.insert(instance, isbn);
            }
            lines.push((id, kept));
        }
        Ok::<_, ()>(Read {
            names,
            lines,
            isbns,
        })
    })
    .await
}

/// The order of closed group `stored`, every value written out.
async fn order_of(
    state: &AppState,
    opened: &Opened,
    stored: &StoredGroup,
) -> Result<GroupOrder, Box<Response>> {
    let vendor = vendor_of(&opened.vendors, stored.vendor).await?;
    let names = branches(state).await?;
    let read = read(state, opened, stored).await?;
    let t = state.library_texts();
    let chosen = state.technical();
    let rounding = chosen.price_rounding().value;
    let mut all: Vec<LineSum> = Vec::new();
    let baskets = read
        .lines
        .iter()
        .map(|(id, lines)| {
            let sums: Vec<LineSum> = lines.iter().map(line_sum).collect();
            all.extend(sums.iter().copied());
            GroupOrderBasket {
                name: read
                    .names
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.0.to_string()),
                lines: lines
                    .iter()
                    .map(|line| order_line(t, line, &read.isbns, rounding))
                    .collect(),
                total: balance_text(t, basket_totals(&sums, rounding).all.tax_included),
                untaxed: balance_text(t, basket_totals(&sums, rounding).all.tax_excluded),
            }
        })
        .collect();
    let group = &stored.group;
    Ok(GroupOrder {
        title: t.get_with("basket-group-order-title", "name", &group.name),
        day: shown(t, today(state)),
        vendor: vendor.vendor.name,
        billing: group
            .billing_branch
            .and_then(|branch| names.get(&branch).cloned()),
        delivery: (group.delivery != Delivery::Unsaid)
            .then(|| delivery_shown(t, &group.delivery, &names)),
        comment: (!group.delivery_comment.is_empty()).then(|| group.delivery_comment.clone()),
        notice: Some(chosen.order_text().value.clone()).filter(|text| !text.is_empty()),
        taxes: chosen.order_columns().value == OrderColumns::WithTaxes,
        baskets,
        total: balance_text(t, basket_totals(&all, rounding).all.tax_included),
        texts: texts(t),
    })
}

fn order_line(
    t: &I18n,
    line: &StoredLine,
    isbns: &BTreeMap<InstanceId, String>,
    rounding: PriceRounding,
) -> GroupOrderLine {
    let mark = decimal_mark(t);
    let total = line_total(&line_sum(line), rounding);
    GroupOrderLine {
        title: line.title.clone(),
        isbn: line
            .instance
            .and_then(|instance| isbns.get(&instance).cloned())
            .unwrap_or_default(),
        quantity: line.terms.quantity.to_string(),
        price: amount_text(t, line.prices.stored.estimated.included),
        total: balance_text(t, total.included),
        discount: scaled_text(line.terms.discount.ten_thousandths(), 4, mark),
        tax_rate: scaled_text(line.terms.tax_rate.ten_thousandths(), 2, mark),
        untaxed: balance_text(t, total.excluded),
    }
}

fn texts(t: &I18n) -> GroupOrderTexts {
    GroupOrderTexts {
        vendor: t.get("basket-group-order-vendor"),
        billing: t.get("basket-billing-branch"),
        delivery: t.get("basket-group-delivery"),
        comment: t.get("basket-group-delivery-comment"),
        title: t.get("order-line-record"),
        isbn: t.get("basket-group-order-isbn"),
        quantity: t.get("order-line-quantity"),
        price: t.get("order-line-estimated"),
        total: t.get("basket-line-total"),
        grand_total: t.get("basket-group-order-total"),
        discount: t.get("order-line-discount"),
        tax_rate: t.get("order-line-tax-rate"),
        untaxed: t.get("basket-group-order-untaxed"),
    }
}
