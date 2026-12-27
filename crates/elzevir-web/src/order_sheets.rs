// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines of a basket, or of a closed basket group, as a spreadsheet
//! (docs/specs/acquisitions/order-sheets.md, items 1 to 6 and 9). Koha:
//! `GetBasketAsCSV`, `GetBasketGroupAsCSV`.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::basket_groups::{GroupId, StoredGroup};
use elzevir_app::baskets::{BasketId, StoredBasket};
use elzevir_app::order_lines::OrderLines;
use elzevir_app::order_sheets::{
    ModelColumn, SheetColumn, SheetFormat, SheetLine, SheetModel, StoredSheetModel,
};
use elzevir_app::reports::file::{FileCell, FileFormat, ReportFile};
use elzevir_app::vendors::{StoredContract, StoredVendor, Vendors};
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket_group::Delivery;
use elzevir_domain::acquisitions::basket_totals::line_total;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BasketChoice, I18n, OrderSheetChoice};
use serde::Deserialize;

use crate::AppState;
use crate::basket_group_order::file_name;
use crate::basket_groups::{self, branches, delivery_shown};
use crate::baskets::{self, blocking, stored_basket, unavailable, vendor_of};
use crate::budgets::decimal_mark;
use crate::order_line_pages::{keeps_order_lines, line_sum, lines_of, status_text};
use crate::patrons::shown;
use crate::report_download::attachment;
use crate::session::ActiveSession;

/// The kind of file in the interface's words.
pub(crate) fn format_text(t: &I18n, format: SheetFormat) -> String {
    t.get(&format!("order-sheet-format-{}", format.as_str()))
}

/// The kinds of file, with `chosen` selected.
pub(crate) fn formats(t: &I18n, chosen: Option<SheetFormat>) -> Vec<BasketChoice> {
    SheetFormat::ALL
        .into_iter()
        .map(|format| BasketChoice {
            value: format.as_str().to_owned(),
            label: format_text(t, format),
            selected: chosen == Some(format),
        })
        .collect()
}

/// Reads the library's models.
pub(crate) async fn models(
    lines: &Arc<dyn OrderLines>,
) -> Result<Vec<StoredSheetModel>, Box<Response>> {
    let lines = Arc::clone(lines);
    blocking(move || lines.sheet_models()).await
}

/// The form that writes the sheet of the basket or group at `page` (item 9), with the way
/// back when it `comes_back` (item 10); `None` when the library keeps no lines.
pub(crate) async fn choice(
    state: &AppState,
    session: &ActiveSession,
    page: &str,
    comes_back: bool,
) -> Result<Option<OrderSheetChoice>, Box<Response>> {
    let Some(lines) = state.order_lines.clone() else {
        return Ok(None);
    };
    Ok(Some(OrderSheetChoice {
        action: format!("{page}/planilha"),
        models: models(&lines)
            .await?
            .into_iter()
            .map(|stored| BasketChoice {
                value: stored.id.0.to_string(),
                label: stored.model.name,
                selected: false,
            })
            .collect(),
        formats: formats(&state.inner.i18n, None),
        keeps_models: keeps_order_lines(state, session),
        back: comes_back.then(|| crate::order_sheet_return::return_of(page)),
    }))
}

/// What the form asks for; both empty for the standard columns in their first kind of file.
#[derive(Deserialize)]
pub(crate) struct Wanted {
    #[serde(default)]
    modelo: String,
    #[serde(default)]
    formato: String,
}

impl Wanted {
    /// The columns and the kind of file asked for; 404 for a model that is gone and 400 for
    /// a kind no page offers.
    async fn model(&self, lines: &Arc<dyn OrderLines>) -> Result<SheetModel, Box<Response>> {
        let answer = |status: StatusCode| Box::new(status.into_response());
        let mut model = if self.modelo.is_empty() {
            standard()
        } else {
            models(lines)
                .await?
                .into_iter()
                .find(|stored| stored.id.0.to_string() == self.modelo)
                .ok_or_else(|| answer(StatusCode::NOT_FOUND))?
                .model
        };
        if !self.formato.is_empty() {
            model.format = SheetFormat::from_name(&self.formato)
                .ok_or_else(|| answer(StatusCode::BAD_REQUEST))?;
        }
        Ok(model)
    }
}

/// The columns of a sheet without a model (item 6).
pub(crate) fn standard() -> SheetModel {
    SheetModel {
        name: String::new(),
        format: SheetFormat::default(),
        columns: SheetColumn::STANDARD
            .iter()
            .map(|column| ModelColumn {
                column: *column,
                heading: None,
            })
            .collect(),
    }
}

/// What the cells read besides a line.
pub(crate) struct Facts {
    pub(crate) vendor: StoredVendor,
    contracts: Vec<StoredContract>,
    branches: BTreeMap<BranchId, String>,
    baskets: BTreeMap<BasketId, StoredBasket>,
    group: Option<StoredGroup>,
    rounding: PriceRounding,
}

impl Facts {
    async fn read(
        state: &AppState,
        vendors: &Arc<dyn Vendors>,
        baskets: Vec<StoredBasket>,
        group: Option<StoredGroup>,
        vendor: elzevir_app::vendors::VendorId,
    ) -> Result<Self, Box<Response>> {
        let contracts = Arc::clone(vendors);
        Ok(Self {
            vendor: vendor_of(vendors, vendor).await?,
            contracts: blocking(move || contracts.contracts(vendor)).await?,
            branches: branches(state).await?,
            baskets: baskets
                .into_iter()
                .map(|stored| (stored.id, stored))
                .collect(),
            group,
            rounding: state.technical().price_rounding().value,
        })
    }

    fn branch(&self, id: Option<BranchId>) -> FileCell {
        text(id.and_then(|id| self.branches.get(&id)).map(String::as_str))
    }

    /// What `column` says of `line` (items 3 and 4).
    pub(crate) fn cell(&self, t: &I18n, column: SheetColumn, line: &SheetLine) -> FileCell {
        use SheetColumn as C;
        let stored = &line.line;
        match column {
            C::Line => count(stored.id.0),
            C::Status => FileCell::Text(status_text(t, stored.status)),
            C::Created => FileCell::Text(shown(t, stored.created_on)),
            C::Title => text(Some(&stored.title)),
            C::Author => text(line.record.author.as_deref()),
            C::Publisher => text(line.record.publisher.as_deref()),
            C::Published => text(line.record.published.as_deref()),
            C::Edition => text(line.record.edition.as_deref()),
            C::Series => text(line.record.series.as_deref()),
            C::Isbn => text(line.record.isbn.as_deref()),
            C::Quantity => count(i64::from(stored.terms.quantity)),
            C::Received => count(i64::from(stored.received)),
            C::Fund => text(Some(&stored.fund_code)),
            C::FundName => text(Some(&line.fund_name)),
            C::Budget => text(Some(&line.budget)),
            C::Currency => text(stored.currency.as_ref().map(|code| code.as_str())),
            C::Expected => stored
                .terms
                .delivery_on
                .map_or(FileCell::Empty, |day| FileCell::Text(shown(t, day))),
            C::Uncertain => FileCell::Text(t.get(if stored.terms.uncertain {
                "order-sheet-yes"
            } else {
                "order-sheet-no"
            })),
            C::Note => text(Some(&stored.terms.note)),
            C::VendorNote => text(Some(&stored.terms.vendor_note)),
            C::Vendor => text(Some(&self.vendor.vendor.name)),
            C::VendorAccount => text(Some(&self.vendor.vendor.purchasing.account_number)),
            C::VendorAddress => text(Some(&self.vendor.vendor.purchasing.postal_address)),
            C::Group | C::GroupBilling | C::GroupDelivery => self.group_cell(t, column),
            C::Basket
            | C::BasketName
            | C::Contract
            | C::ContractNumber
            | C::Billing
            | C::Delivery => self.basket_cell(column, stored.basket),
            C::ListPrice
            | C::Discount
            | C::TaxRate
            | C::Replacement
            | C::Unit
            | C::RetailIncluded
            | C::RetailExcluded
            | C::EstimatedIncluded
            | C::EstimatedExcluded
            | C::TaxValue
            | C::Total => self.price_cell(t, column, line),
        }
    }

    fn price_cell(&self, t: &I18n, column: SheetColumn, line: &SheetLine) -> FileCell {
        use SheetColumn as C;
        let (terms, prices) = (&line.line.terms, &line.line.prices.stored);
        let mark = decimal_mark(t);
        let amount = |amount: Amount| number(i128::from(amount.millionths()), 6, 2, mark);
        let typed = |price: Option<Amount>| price.map_or(FileCell::Empty, amount);
        match column {
            C::ListPrice => amount(terms.list_price),
            C::Discount => number(i128::from(terms.discount.ten_thousandths()), 4, 0, mark),
            C::TaxRate => number(i128::from(terms.tax_rate.ten_thousandths()), 2, 0, mark),
            C::Replacement => typed(terms.replacement),
            C::Unit => typed(terms.unit),
            C::RetailIncluded => amount(prices.retail.included),
            C::RetailExcluded => amount(prices.retail.excluded),
            C::EstimatedIncluded => amount(prices.estimated.included),
            C::EstimatedExcluded => amount(prices.estimated.excluded),
            C::TaxValue => amount(prices.tax_value),
            C::Total => {
                let total = line_total(&line_sum(&line.line), self.rounding).included;
                number(total.millionths(), 6, 2, mark)
            }
            _ => FileCell::Empty,
        }
    }

    fn basket_cell(&self, column: SheetColumn, id: BasketId) -> FileCell {
        let Some(stored) = self.baskets.get(&id) else {
            return FileCell::Empty;
        };
        let contract = stored
            .contract
            .and_then(|id| self.contracts.iter().find(|contract| contract.id == id));
        match column {
            SheetColumn::Basket => count(id.0),
            SheetColumn::BasketName => text(Some(&stored.basket.name)),
            SheetColumn::Contract => text(contract.map(|found| found.contract.name.as_str())),
            SheetColumn::ContractNumber => {
                contract.map_or(FileCell::Empty, |found| count(found.id.0))
            }
            SheetColumn::Billing => self.branch(stored.basket.billing_branch),
            SheetColumn::Delivery => self.branch(stored.basket.delivery_branch),
            _ => FileCell::Empty,
        }
    }

    fn group_cell(&self, t: &I18n, column: SheetColumn) -> FileCell {
        let Some(StoredGroup { group, .. }) = &self.group else {
            return FileCell::Empty;
        };
        match column {
            SheetColumn::Group => text(Some(&group.name)),
            SheetColumn::GroupBilling => self.branch(group.billing_branch),
            SheetColumn::GroupDelivery if group.delivery != Delivery::Unsaid => {
                FileCell::Text(delivery_shown(t, &group.delivery, &self.branches))
            }
            _ => FileCell::Empty,
        }
    }
}

/// A text, or an empty cell when there is none.
fn text(value: Option<&str>) -> FileCell {
    match value {
        None | Some("") => FileCell::Empty,
        Some(value) => FileCell::Text(value.to_owned()),
    }
}

/// A whole number.
fn count(value: i64) -> FileCell {
    let value = value.to_string();
    FileCell::Number {
        plain: value.clone(),
        shown: value,
    }
}

/// `value` with `places` decimal places, zeros at the end dropped down to `least` of them,
/// nothing between thousands (item 4). `value` is zero or more.
fn number(value: i128, places: usize, least: usize, mark: DecimalMark) -> FileCell {
    let digits = format!("{value:0>width$}", width = places + 1);
    let (whole, fraction) = digits.split_at(digits.len() - places);
    let kept = fraction.trim_end_matches('0').len().max(least);
    let fraction: String = fraction.chars().take(kept).collect();
    let written = |mark: char| {
        if fraction.is_empty() {
            whole.to_owned()
        } else {
            format!("{whole}{mark}{fraction}")
        }
    };
    FileCell::Number {
        plain: written('.'),
        shown: written(match mark {
            DecimalMark::Comma => ',',
            DecimalMark::Point => '.',
        }),
    }
}

/// How `format` is written, its media type and the ending of its name.
const fn written(format: SheetFormat) -> (FileFormat, &'static str, &'static str) {
    const CSV: &str = "text/csv; charset=utf-8";
    const fn separated(separator: char) -> FileFormat {
        FileFormat::Delimited {
            separator,
            bom: true,
        }
    }
    match format {
        SheetFormat::Xlsx => (
            FileFormat::Xlsx,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
        SheetFormat::Ods => (
            FileFormat::Ods,
            "application/vnd.oasis.opendocument.spreadsheet",
            "ods",
        ),
        SheetFormat::Semicolon => (separated(';'), CSV, "csv"),
        SheetFormat::Comma => (separated(','), CSV, "csv"),
        SheetFormat::Tab => (
            separated('\t'),
            "text/tab-separated-values; charset=utf-8",
            "tsv",
        ),
    }
}

/// The file of `lines` under `model`, called after `name`.
fn sheet(t: &I18n, name: &str, model: &SheetModel, facts: &Facts, lines: &[SheetLine]) -> Response {
    let (format, media_type, ending) = written(model.format);
    let headings = model.headings(|column| t.get(column.message_key()));
    let file =
        ReportFile::new(Cursor::new(Vec::new()), format, name, &headings).and_then(|mut file| {
            for line in lines {
                let cells: Vec<FileCell> = model
                    .columns
                    .iter()
                    .map(|chosen| facts.cell(t, chosen.column, line))
                    .collect();
                file.line(&cells)?;
            }
            file.finish()
        });
    match file {
        Ok((body, _)) => attachment(
            media_type,
            &format!("{}.{ending}", file_name(name)),
            body.into_inner(),
        ),
        Err(_) => unavailable(),
    }
}

/// `GET /equipe/aquisicao/cestas/{id}/planilha`: the basket's lines.
pub(crate) async fn basket(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(wanted): Query<Wanted>,
) -> Response {
    match basket_sheet(&state, &headers, BasketId(id), &wanted).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

/// What the cells of basket `stored` read besides its lines.
pub(crate) async fn facts_of(
    state: &AppState,
    opened: &baskets::Opened,
    stored: &StoredBasket,
) -> Result<Facts, Box<Response>> {
    let group = match (&stored.group, state.basket_groups.clone()) {
        (Some(named), Some(groups)) => {
            let group = named.id;
            blocking(move || groups.group(group)).await?
        }
        _ => None,
    };
    let (baskets, vendor) = (vec![stored.clone()], stored.vendor);
    Facts::read(state, &opened.vendors, baskets, group, vendor).await
}

async fn basket_sheet(
    state: &AppState,
    headers: &HeaderMap,
    id: BasketId,
    wanted: &Wanted,
) -> Result<Response, Box<Response>> {
    let opened = baskets::open(state, headers)?;
    let lines = lines_of(state)?;
    let stored = stored_basket(&opened, id).await?;
    let model = wanted.model(&lines).await?;
    let facts = facts_of(state, &opened, &stored).await?;
    let name = stored.basket.name;
    let read = blocking(move || lines.sheet_lines(&[id])).await?;
    Ok(sheet(&state.inner.i18n, &name, &model, &facts, &read))
}

/// `GET /equipe/aquisicao/grupos/{id}/planilha`: the lines of every basket of a closed
/// group; an open one still changes, so it is refused as its PDF is.
pub(crate) async fn group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(wanted): Query<Wanted>,
) -> Response {
    match group_sheet(&state, &headers, GroupId(id), &wanted).await {
        Ok(response) => response,
        Err(response) => *response,
    }
}

async fn group_sheet(
    state: &AppState,
    headers: &HeaderMap,
    id: GroupId,
    wanted: &Wanted,
) -> Result<Response, Box<Response>> {
    let opened = basket_groups::open(state, headers)?;
    let lines = lines_of(state)?;
    let stored = basket_groups::stored_group(&opened, id).await?;
    if !stored.closed {
        return Err(Box::new(StatusCode::CONFLICT.into_response()));
    }
    let model = wanted.model(&lines).await?;
    let (baskets, ids) = (Arc::clone(&opened.baskets), stored.baskets.clone());
    let named = blocking(move || {
        ids.into_iter()
            .filter_map(|id| baskets.basket(id).transpose())
            .collect::<Result<Vec<_>, _>>()
    })
    .await?;
    let (name, vendor, ids) = (
        stored.group.name.clone(),
        stored.vendor,
        stored.baskets.clone(),
    );
    let facts = Facts::read(state, &opened.vendors, named, Some(stored), vendor).await?;
    let read = blocking(move || lines.sheet_lines(&ids)).await?;
    Ok(sheet(&state.inner.i18n, &name, &model, &facts, &read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_every_place_stored() {
        let shown = |value, places, least, mark| match number(value, places, least, mark) {
            FileCell::Number { plain, shown } => (plain, shown),
            other => panic!("expected a number, got {other:?}"),
        };
        let (plain, comma) = shown(1_234_500_000, 6, 2, DecimalMark::Comma);
        assert_eq!((plain.as_str(), comma.as_str()), ("1234.50", "1234,50"));
        assert_eq!(shown(1, 6, 2, DecimalMark::Point).0, "0.000001");
        assert_eq!(shown(0, 6, 2, DecimalMark::Comma).1, "0,00");
        assert_eq!(shown(1_250, 2, 0, DecimalMark::Comma).1, "12,5");
        assert_eq!(shown(0, 4, 0, DecimalMark::Comma).1, "0");
    }
}
