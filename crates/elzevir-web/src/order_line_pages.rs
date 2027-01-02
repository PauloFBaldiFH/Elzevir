// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of order lines (docs/specs/acquisitions/orders.md, items 10, 11, 13,
//! 16 and 24): the record search that starts a line, a line's page with its prices and
//! form, and the rows a basket's page lists.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::baskets::{BasketId, StoredBasket};
use elzevir_app::catalog::NewRecord;
use elzevir_app::edi::VendorSaid;
use elzevir_app::order_line_items::{OrderItems, made_on_ordering};
use elzevir_app::order_lines::{
    FromSuggestion, FundCheck, FundWarned, LineChangeRefusal, LineCommand, LineId, LineOrder,
    LineOutput, LinesError, OrderLines, StoredLine,
};
use elzevir_app::purchase_overview::{FundInView, FundQuestion};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::source_servers::ServerId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_app::suggestion_cost::CostChoices;
use elzevir_domain::acquisitions::amount::{Amount, DecimalMark};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::basket_totals::{LineSum, Sums, basket_totals, line_total};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::{LineDraft, LineRefusal, LineStatus};
use elzevir_domain::acquisitions::purchasing::Purchasing;
use elzevir_domain::acquisitions::rate::{Discount, TaxRate};
use elzevir_domain::acquisitions::totals::{Balance, FundWarning, PriceRounding};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{
    BasketFact, BasketSumsRow, BasketTotalsView, I18n, Notice, OrderLineCancelling,
    OrderLineChoice, OrderLineDuplicate, OrderLineForm, OrderLineFund, OrderLineItems,
    OrderLineMove, OrderLineRemoval, OrderLineRow, OrderLineShares, StaffOrderLine,
    StaffOrderLinePick, SuggestionChoice,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::{Opened, basket_page, blocking, manages, open, stored_basket, unavailable};
use crate::budgets::{amount_field, amount_text, balance_text, decimal_mark};
use crate::circulation::{now, ok, refused};
use crate::currencies::shown_rate;
use crate::order_line_items::{self, ItemsTyped};
use crate::order_line_record::{TypedRecord, duplicates, field_of};
use crate::order_line_shares::{self, SharesTyped};
use crate::order_line_source::{self, Asked, RecordSearch};
use crate::patrons::shown;
use crate::security::{sending, tokens_match};
use crate::serials::patterns::today;
use crate::session::ActiveSession;
use crate::suggestion_cost::fund_groups;
use crate::vendor_purchasing::scaled_text;
use crate::{AppState, render};

/// Where the lines' pages are.
const LINES: &str = "/equipe/aquisicao/linhas";

/// Most accepted suggestions the record search lists (item 14).
const SUGGESTIONS: usize = 50;

/// The longest search kept.
const MAX_SEARCH_CHARS: usize = 200;

/// Most fields a line form may post.
const MAX_FIELDS: usize = 40;

/// The library's rounding of unit prices and the tax value (item 16; Koha:
/// `OrderPriceRounding`).
pub(crate) fn rounding(state: &AppState) -> PriceRounding {
    state.technical().price_rounding().value
}

/// How the copies of a line are numbered and dated.
#[derive(Debug, Clone, Copy)]
struct ItemsFormat {
    auto_barcode: AutoBarcode,
    today: Date,
}

/// The line the form asks for, with its Items (item 18); the barcode format in force is
/// read only when the form has the Items' fields.
async fn posted_order(state: &AppState, posted: &Posted) -> Result<LineOrder, Refusal> {
    let order = posted.order(decimal_mark(&state.inner.i18n), include_tax(state))?;
    let auto_barcode = if posted.items.posted() {
        // When the catalog settings cannot be read the file's format numbers them; the
        // writer still refuses a barcode another Item has.
        crate::catalog_settings::auto_barcode(state)
            .await
            .unwrap_or(state.inner.config.auto_barcode)
    } else {
        AutoBarcode::Off
    };
    let format = ItemsFormat {
        auto_barcode,
        today: today(state),
    };
    posted.with_items(order, state.technical().create_items().value, format)
}

/// Whether the library sums its funds with tax (budgets.md, item 19).
pub(crate) fn include_tax(state: &AppState) -> bool {
    state.technical().fund_values_include_tax().value
}

/// Where line `id`'s page is.
pub(crate) fn line_page_of(id: LineId) -> String {
    format!("{LINES}/{}", id.0)
}

/// Where a line is added to basket `id`.
pub(crate) fn new_line_of(id: BasketId) -> String {
    format!("{}/linhas/nova", basket_page(id))
}

/// The lines port; the answer that ends the request when the library keeps no lines.
/// Whether the operator may open the order lines' pages: the baskets' test and the lines
/// port, as `open` and `lines_of` check them (the screen registry's access test).
pub(crate) fn keeps_order_lines(state: &AppState, session: &ActiveSession) -> bool {
    crate::baskets::keeps_baskets(state, session) && state.order_lines.is_some()
}

pub(crate) fn lines_of(state: &AppState) -> Result<Arc<dyn OrderLines>, Box<Response>> {
    state
        .order_lines
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
}

/// The status as the page says it.
pub(crate) fn status_text(t: &I18n, status: LineStatus) -> String {
    t.get(&format!("order-line-status-{}", status.as_str()))
}

/// What a basket's totals read from `line`.
pub(crate) fn line_sum(line: &StoredLine) -> LineSum {
    let stored = &line.prices.stored;
    LineSum {
        quantity: line.terms.quantity,
        status: line.status,
        unit: stored.unit,
        estimated: stored.estimated,
        tax_rate: line.terms.tax_rate,
        tax_value: stored.tax_value,
    }
}

/// The rows of a basket's page (item 24).
pub(crate) fn line_rows(
    t: &I18n,
    lines: &[StoredLine],
    said: &BTreeMap<LineId, VendorSaid>,
    rounding: PriceRounding,
) -> Vec<OrderLineRow> {
    lines
        .iter()
        .map(|line| OrderLineRow {
            href: line_page_of(line.id),
            title: line.title.clone(),
            quantity: line.terms.quantity,
            fund: line.fund_code.clone(),
            estimated: amount_text(t, line.prices.stored.estimated.included),
            total: balance_text(t, line_total(&line_sum(line), rounding).included),
            status: status_text(t, line.status),
            vendor_said: (said.get(&line.id))
                .map(|said| crate::edi::vendor_said(t, said))
                .filter(|said| !said.is_empty()),
        })
        .collect()
}

/// The totals of a basket's `lines` in `currency` (item 24); `None` when no line counts.
pub(crate) fn totals_view(
    t: &I18n,
    lines: &[StoredLine],
    rounding: PriceRounding,
    currency: Option<String>,
) -> Option<BasketTotalsView> {
    let sums: Vec<LineSum> = lines.iter().map(line_sum).collect();
    let totals = basket_totals(&sums, rounding);
    if totals.by_rate.is_empty() {
        return None;
    }
    let row = |label: String, sums: &Sums| BasketSumsRow {
        label,
        quantity: sums.quantity,
        tax_excluded: balance_text(t, sums.tax_excluded),
        tax_value: balance_text(t, sums.tax_value),
        tax_included: balance_text(t, sums.tax_included),
    };
    let mark = decimal_mark(t);
    Some(BasketTotalsView {
        currency,
        by_rate: totals
            .by_rate
            .iter()
            .map(|(rate, sums)| {
                let rate = scaled_text(rate.ten_thousandths(), 2, mark);
                row(t.get_with("basket-totals-rate", "rate", &rate), sums)
            })
            .collect(),
        all: row(t.get("basket-totals-all"), &totals.all),
    })
}

/// Whether the operator may change the lines of `basket`: they manage it and it is open
/// (items 4 and 10).
fn may_change(opened: &Opened, basket: &StoredBasket) -> bool {
    basket.closed_on.is_none() && manages(&opened.session, basket)
}

/// Why a form was not saved: the field it names and the Fluent key that explains it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Refusal {
    field: &'static str,
    key: &'static str,
    /// The fund's warnings, which staff may confirm (item 17).
    warned: Option<FundWarned>,
}

impl Refusal {
    const fn new(field: &'static str, key: &'static str) -> Self {
        Self {
            field,
            key,
            warned: None,
        }
    }
}

impl From<LineChangeRefusal> for Refusal {
    fn from(refusal: LineChangeRefusal) -> Self {
        let field = match refusal {
            LineChangeRefusal::Invalid(LineRefusal::QuantityOutOfRange) => "quantity",
            LineChangeRefusal::Invalid(LineRefusal::NoteTooLong) => "note",
            LineChangeRefusal::Invalid(LineRefusal::VendorNoteTooLong) => "vendor_note",
            LineChangeRefusal::UnknownFund(_)
            | LineChangeRefusal::FundNotYours
            | LineChangeRefusal::FundClosed => "fund",
            LineChangeRefusal::UnknownCurrency => "currency",
            LineChangeRefusal::Items(items) => order_line_items::refused_field(items),
            LineChangeRefusal::FundWarned(warned) => {
                return Self {
                    warned: Some(warned),
                    ..Self::new("fund", refusal.message_key())
                };
            }
            _ => "",
        };
        Self::new(field, refusal.message_key())
    }
}

/// The line form as posted, field by field.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate posted checkbox or button, read as sent"
)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    /// The name of this sending of a new line's form (item 29).
    send: String,
    record: Option<i64>,
    suggestion: Option<i64>,
    /// The serial subscription the line pays for (item 25).
    subscription: Option<i64>,
    fund: String,
    currency: String,
    quantity: String,
    list_price: String,
    discount: String,
    tax_rate: String,
    replacement: String,
    unit: String,
    uncertain: bool,
    note: String,
    vendor_note: String,
    delivery_on: String,
    /// The record typed for a line with a new record (item 12).
    typed: TypedRecord,
    /// The key of the draft that describes the new record, instead of the typed fields
    /// (item 12a).
    draft: Option<String>,
    /// Where the suggestion's record is looked for in the sources; never posted.
    source_search: Option<String>,
    /// Whether the line brings a new record.
    new_record: bool,
    /// Whether the staff member chose "Create anyway" over the records it may repeat.
    confirmed: bool,
    /// Whether the staff member chose "Save anyway" over the fund's warnings (item 17).
    fund_confirmed: bool,
    /// The fields of the Items the line makes on ordering (item 18).
    items: ItemsTyped,
    /// How many copies go to each branch (item 18a).
    shares: SharesTyped,
}

/// `text` as an amount; empty is `None`.
fn optional_amount(
    text: &str,
    mark: DecimalMark,
    field: &'static str,
) -> Result<Option<Amount>, Refusal> {
    match text.trim() {
        "" => Ok(None),
        typed => Amount::parse(typed, mark)
            .map(Some)
            .map_err(|_| Refusal::new(field, "order-line-error-price")),
    }
}

impl Posted {
    /// The fields as posted; `None` for too many fields.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut posted = Self::default();
        let mut read = 0;
        for (name, value) in pairs {
            // The branches have their own limit.
            if posted.shares.read(&name, &value) {
                continue;
            }
            read += 1;
            if read > MAX_FIELDS {
                return None;
            }
            if posted.typed.read(&name, &value) || posted.items.read(&name, &value) {
                continue;
            }
            let text = match name.as_str() {
                "row_version" => {
                    posted.row_version = value.parse().ok();
                    continue;
                }
                "record" => {
                    posted.record = value.parse().ok();
                    continue;
                }
                "suggestion" => {
                    posted.suggestion = value.parse().ok();
                    continue;
                }
                "subscription" => {
                    posted.subscription = value.parse().ok();
                    continue;
                }
                "uncertain" => {
                    posted.uncertain = true;
                    continue;
                }
                "novo" => {
                    posted.new_record = true;
                    continue;
                }
                "rascunho" => {
                    posted.new_record = true;
                    posted.draft = Some(value);
                    continue;
                }
                "confirmed" => {
                    posted.confirmed = true;
                    continue;
                }
                "fund_confirmed" => {
                    posted.fund_confirmed = true;
                    continue;
                }
                "csrf" => &mut posted.csrf,
                "send" => &mut posted.send,
                "fund" => &mut posted.fund,
                "currency" => &mut posted.currency,
                "quantity" => &mut posted.quantity,
                "list_price" => &mut posted.list_price,
                "discount" => &mut posted.discount,
                "tax_rate" => &mut posted.tax_rate,
                "replacement" => &mut posted.replacement,
                "unit" => &mut posted.unit,
                "note" => &mut posted.note,
                "vendor_note" => &mut posted.vendor_note,
                "delivery_on" => &mut posted.delivery_on,
                _ => continue,
            };
            *text = value;
        }
        Some(posted)
    }

    /// A new line's fields: one copy, the vendor's discount, tax rate and list currency
    /// (Koha: `neworderempty.pl`).
    fn fresh(t: &I18n, purchasing: &Purchasing) -> Self {
        let mark = decimal_mark(t);
        Self {
            quantity: "1".to_owned(),
            currency: purchasing
                .list_currency
                .map(|code| code.as_str().to_owned())
                .unwrap_or_default(),
            discount: purchasing
                .discount
                .map(|discount| scaled_text(discount.ten_thousandths(), 4, mark))
                .unwrap_or_default(),
            tax_rate: purchasing
                .tax_rate
                .map(|rate| scaled_text(rate.ten_thousandths(), 2, mark))
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    /// The fields of a stored line, every decimal place kept so that saving it unchanged
    /// keeps it.
    fn of(t: &I18n, line: &StoredLine) -> Self {
        let mark = decimal_mark(t);
        let terms = &line.terms;
        let typed = |amount: Option<Amount>| {
            amount
                .map(|amount| amount_field(t, amount))
                .unwrap_or_default()
        };
        Self {
            row_version: Some(line.row_version),
            fund: line.fund.0.to_string(),
            currency: line
                .currency
                .map(|code| code.as_str().to_owned())
                .unwrap_or_default(),
            quantity: terms.quantity.to_string(),
            list_price: amount_field(t, terms.list_price),
            discount: scaled_text(terms.discount.ten_thousandths(), 4, mark),
            tax_rate: scaled_text(terms.tax_rate.ten_thousandths(), 2, mark),
            replacement: typed(terms.replacement),
            unit: typed(terms.unit),
            uncertain: terms.uncertain,
            note: terms.note.clone(),
            vendor_note: terms.vendor_note.clone(),
            delivery_on: terms
                .delivery_on
                .map(|day| day.to_string())
                .unwrap_or_default(),
            shares: SharesTyped::of(&line.branches),
            ..Self::default()
        }
    }

    /// The line typed, before the writer checks it.
    ///
    /// # Errors
    /// The first field the form could not read.
    fn order(&self, mark: DecimalMark, include_tax: bool) -> Result<LineOrder, Refusal> {
        self.terms_order(mark, include_tax)
    }

    /// `order` with the Items the line makes now: the basket's moment, or else the
    /// `library`'s, decides in the writer (item 18).
    ///
    /// # Errors
    /// The Items' branch or policy is missing.
    fn with_items(
        &self,
        order: LineOrder,
        library: ItemsMade,
        format: ItemsFormat,
    ) -> Result<LineOrder, Refusal> {
        let copies = self
            .items
            .or_branch(self.shares.first())
            .copies(format.auto_barcode, format.today)
            .map_err(|field| Refusal::new(field, "receive-items-required"))?;
        Ok(LineOrder {
            items: OrderItems::Checked { library, copies },
            ..order
        })
    }

    /// The fund, currency and terms of the form.
    fn terms_order(&self, mark: DecimalMark, include_tax: bool) -> Result<LineOrder, Refusal> {
        let fund = self
            .fund
            .trim()
            .parse::<i64>()
            .map_err(|_| Refusal::new("fund", "order-line-error-fund-missing"))?;
        let currency = match self.currency.trim() {
            "" => None,
            code => Some(CurrencyCode::parse(code).map_err(|_| {
                Refusal::new("currency", LineChangeRefusal::UnknownCurrency.message_key())
            })?),
        };
        let quantity =
            self.quantity.trim().parse::<u16>().map_err(|_| {
                Refusal::new("quantity", LineRefusal::QuantityOutOfRange.message_key())
            })?;
        let list_price =
            optional_amount(&self.list_price, mark, "list_price")?.unwrap_or(Amount::ZERO);
        let discount = Discount::parse(&self.discount, mark)
            .map_err(|_| Refusal::new("discount", "order-line-error-discount"))?
            .unwrap_or(Discount::ZERO);
        let tax_rate = TaxRate::parse(&self.tax_rate, mark)
            .map_err(|_| Refusal::new("tax_rate", "order-line-error-tax-rate"))?
            .unwrap_or(TaxRate::ZERO);
        let delivery_on = match self.delivery_on.trim() {
            "" => None,
            day => Some(
                day.parse::<Date>()
                    .map_err(|_| Refusal::new("delivery_on", "order-line-error-delivery"))?,
            ),
        };
        Ok(LineOrder {
            fund: FundId(fund),
            currency,
            fund_check: if self.fund_confirmed {
                FundCheck::Confirmed
            } else {
                FundCheck::Warn { include_tax }
            },
            // The form's Item fields come with the next part (item 18).
            items: OrderItems::Unchecked,
            branches: (self.shares.shares())
                .map_err(|field| Refusal::new(field, "order-line-shares-number"))?,
            terms: LineDraft {
                quantity,
                list_price,
                discount,
                tax_rate,
                replacement: optional_amount(&self.replacement, mark, "replacement")?,
                unit: optional_amount(&self.unit, mark, "unit")?,
                uncertain: self.uncertain,
                note: self.note.clone(),
                vendor_note: self.vendor_note.clone(),
                delivery_on,
            },
        })
    }
}

/// Reads a posted form, checking its token; the answer that ends the request otherwise.
fn posted_form(opened: &Opened, pairs: Vec<(String, String)>) -> Result<Posted, Box<Response>> {
    let Some(posted) = Posted::read(pairs) else {
        return Err(Box::new(StatusCode::PAYLOAD_TOO_LARGE.into_response()));
    };
    if !tokens_match(&opened.session.csrf, &posted.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(posted)
}

/// The currencies of the form: the one typed selected, or the library's own.
fn currency_choices(choices: &CostChoices, chosen: &str) -> Vec<SuggestionChoice> {
    let chosen = chosen.trim();
    choices
        .currencies
        .iter()
        .map(|currency| SuggestionChoice {
            value: currency.code.as_str().to_owned(),
            label: format!("{} – {}", currency.code.as_str(), currency.code.name()),
            icon: None,
            selected: if chosen.is_empty() {
                currency.active
            } else {
                chosen == currency.code.as_str()
            },
        })
        .collect()
}

/// The form showing `posted` over `choices`.
fn form(t: &I18n, action: String, posted: &Posted, choices: &CostChoices) -> OrderLineForm {
    OrderLineForm {
        action,
        row_version: posted.row_version,
        send: match posted.row_version {
            Some(_) => String::new(),
            None => sending(&posted.send),
        },
        record: posted.record,
        suggestion: posted.suggestion,
        subscription: posted.subscription,
        funds: fund_groups(t, &choices.funds, &posted.fund),
        currencies: currency_choices(choices, &posted.currency),
        quantity: posted.quantity.clone(),
        list_price: posted.list_price.clone(),
        discount: posted.discount.clone(),
        tax_rate: posted.tax_rate.clone(),
        replacement: posted.replacement.clone(),
        unit: posted.unit.clone(),
        uncertain: posted.uncertain,
        note: posted.note.clone(),
        vendor_note: posted.vendor_note.clone(),
        delivery_on: posted.delivery_on.clone(),
        refused_field: String::new(),
        record_inputs: (posted.new_record && posted.draft.is_none())
            .then(|| posted.typed.inputs(t)),
        record_draft: None,
        source_search: posted.source_search.clone(),
        duplicates: Vec::new(),
        confirmed: posted.confirmed,
        fund_warnings: Vec::new(),
        fund_url: None,
        fund_in_view: None,
        items: None,
        shares: None,
    }
}

/// What a fund's warning says when a line is saved (item 17; budgets.md, item 16).
pub(crate) fn warning_text(t: &I18n, warning: FundWarning) -> String {
    match warning {
        FundWarning::OverAvailable { available } => t.get_with(
            "order-line-warning-over-available",
            "available",
            &balance_text(t, available),
        ),
        FundWarning::OverPercent { percent } => t.get_with(
            "order-line-warning-over-percent",
            "percent",
            &scaled_text(percent.hundredths(), 2, decimal_mark(t)),
        ),
        FundWarning::OverAmount { amount } => t.get_with(
            "order-line-warning-over-amount",
            "amount",
            &amount_text(t, amount),
        ),
    }
}

/// A stored line's facts and prices (item 16), amounts in the library's currency.
fn facts(t: &I18n, line: &StoredLine, choices: &CostChoices) -> Vec<BasketFact> {
    let own = choices
        .currencies
        .iter()
        .find(|currency| currency.active)
        .map(|currency| currency.code.as_str());
    let money = |amount: Amount| {
        let shown = amount_text(t, amount);
        own.map_or_else(|| shown.clone(), |code| format!("{shown} {code}"))
    };
    let fact = |label: &str, value: String| BasketFact {
        label: t.get(label),
        value,
    };
    let stored = &line.prices.stored;
    let mut facts = vec![
        fact("order-line-status", status_text(t, line.status)),
        fact("order-line-created", shown(t, line.created_on)),
        fact("order-line-fund", line.fund_code.clone()),
        fact("order-line-quantity", line.terms.quantity.to_string()),
    ];
    if let Some(subscription) = line.subscription {
        facts.push(fact(
            "order-line-subscription",
            t.get_with(
                "order-line-subscription-number",
                "number",
                &subscription.0.to_string(),
            ),
        ));
    }
    if let Some(code) = line.currency {
        let rate = shown_rate(t, line.rate);
        facts.push(BasketFact {
            label: t.get("order-line-currency"),
            value: t.get_texts(
                "order-line-currency-rate",
                &[("code", code.as_str()), ("rate", &rate)],
            ),
        });
    }
    facts.extend([
        fact("order-line-retail", money(line.prices.form.retail)),
        fact(
            "order-line-replacement-price",
            money(line.prices.form.replacement),
        ),
        fact("order-line-estimated", money(stored.estimated.included)),
        fact("order-line-unit-included", money(stored.unit.included)),
        fact("order-line-unit-excluded", money(stored.unit.excluded)),
        fact("order-line-tax-value", money(stored.tax_value)),
    ]);
    if line.terms.uncertain {
        facts.push(fact(
            "order-line-uncertain-fact",
            t.get("order-line-uncertain-yes"),
        ));
    }
    facts
}

/// The line a page shows: a new one for a record, or a stored one.
pub(crate) enum Shown {
    New {
        basket: StoredBasket,
        record: InstanceId,
        title: String,
    },
    /// A new line with a record typed for it, and the stored ones it may repeat.
    NewRecord {
        basket: StoredBasket,
        duplicates: Vec<OrderLineDuplicate>,
    },
    Stored {
        basket: StoredBasket,
        line: Box<StoredLine>,
    },
}

/// The page of `shown`, with `posted` in its form and `refusal` explained.
/// The form of the line `shown`: what was posted, or what the line holds.
fn line_form(
    t: &I18n,
    shown: &Shown,
    posted: Option<&Posted>,
    choices: &CostChoices,
) -> OrderLineForm {
    let (action, fresh) = match shown {
        Shown::New { basket, record, .. } => (
            new_line_of(basket.id),
            Posted {
                record: Some(record.0),
                ..Posted::default()
            },
        ),
        Shown::NewRecord { basket, .. } => (
            new_line_of(basket.id),
            Posted {
                new_record: true,
                ..Posted::default()
            },
        ),
        Shown::Stored { line, .. } => (line_page_of(line.id), Posted::of(t, line)),
    };
    let mut form = form(t, action, posted.unwrap_or(&fresh), choices);
    if let Shown::NewRecord { duplicates, .. } = shown {
        form.duplicates.clone_from(duplicates);
    }
    form
}

async fn line_page(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    shown: Shown,
    posted: Option<Posted>,
    mut notices: Vec<Notice>,
    refusal: Option<Refusal>,
) -> Response {
    let t = &state.inner.i18n;
    let (basket, line) = match &shown {
        Shown::New { basket, .. } | Shown::NewRecord { basket, .. } => (basket, None),
        Shown::Stored { basket, line } => (basket, Some(&**line)),
    };
    let actions = match actions(t, opened, &lines, basket, line).await {
        Ok(actions) => actions,
        Err(response) => return *response,
    };
    let relations = match line {
        Some(line) => crate::order_relations::drawn(state, opened, &lines, basket, line).await,
        None => Ok(String::new()),
    };
    let relations = match relations {
        Ok(relations) => relations,
        Err(response) => return *response,
    };
    let staff = opened.session.identity.id;
    let reader = Arc::clone(&lines);
    let kept = line.map(|line| (line.fund, line.currency));
    let choices = match blocking(move || {
        lines.line_choices(
            staff,
            kept.map(|(fund, _)| fund),
            kept.and_then(|(_, currency)| currency),
        )
    })
    .await
    {
        Ok(choices) => choices,
        Err(response) => return *response,
    };
    let changes =
        may_change(opened, basket) && line.is_none_or(|line| line.status == LineStatus::New);
    let mut form = changes.then(|| line_form(t, &shown, posted.as_ref(), &choices));
    if let Some(form) = form.as_mut()
        && let Err(response) = complete(state, opened, (basket, line), posted.as_ref(), form).await
    {
        return *response;
    }
    // The fund's warnings ask for a choice; nothing in the form is wrong.
    let warned = refusal.and_then(|refusal| refusal.warned);
    if let Some(refusal) = refusal {
        notices.push(refused(t.get(refusal.key)));
        if let Some(form) = form.as_mut() {
            refusal.field.clone_into(&mut form.refused_field);
            if let Some(warned) = warned {
                form.fund_warnings = warned.each().map(|w| warning_text(t, w)).collect();
            }
        }
    }
    read_only(t, changes, &mut notices);
    let shares = match line {
        Some(line) => order_line_shares::facts(state, line).await,
        None => Ok(Vec::new()),
    };
    let shares = match shares {
        Ok(shares) => shares,
        Err(response) => return *response,
    };
    let claimed = crate::late_orders::claim_facts(state, line.map(|line| line.id)).await;
    let held = match &shown {
        Shown::New { record, .. } => order_line_source::held(state, &reader, *record).await,
        Shown::NewRecord { .. } | Shown::Stored { .. } => Vec::new(),
    };
    let (heading, facts, remove) = match &shown {
        Shown::New { title, .. } => (title.clone(), held, None),
        Shown::NewRecord { .. } => (t.get("order-record-heading"), Vec::new(), None),
        Shown::Stored { line, .. } => (
            line.title.clone(),
            [facts(t, line, &choices), shares, actions.cancelled, claimed].concat(),
            changes.then(|| OrderLineRemoval {
                action: format!("{}/remover", line_page_of(line.id)),
                row_version: line.row_version,
            }),
        ),
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffOrderLine {
        t,
        csrf: &opened.session.csrf,
        heading,
        basket: basket.basket.name.clone(),
        basket_page: basket_page(basket.id),
        notices,
        facts,
        relations,
        form,
        remove,
        cancel: actions.cancel,
        transfer: actions.transfer,
        moves: actions.moves,
        history: line.map(|line| format!("{}/historico", line_page_of(line.id))),
    });
    if refusal && warned.is_none() && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What a stored line's page offers and says besides its form: the cancel form or the
/// cancelling's facts (item 19), and the move page and the moves (item 20).
struct LineActions {
    cancel: Option<OrderLineCancelling>,
    cancelled: Vec<BasketFact>,
    transfer: Option<String>,
    moves: Vec<OrderLineMove>,
}

/// The actions of `line` in `basket`; none for a new line.
async fn actions(
    t: &I18n,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    basket: &StoredBasket,
    line: Option<&StoredLine>,
) -> Result<LineActions, Box<Response>> {
    let (cancel, cancelled) =
        crate::order_line_cancel::cancelling(t, opened, lines, basket, line).await?;
    let (transfer, moves) =
        crate::order_line_transfer::moving(t, opened, lines, basket, line).await?;
    Ok(LineActions {
        cancel,
        cancelled,
        transfer,
        moves,
    })
}

/// Says why the form is not shown, to staff who may not change the line.
fn read_only(t: &I18n, changes: bool, notices: &mut Vec<Notice>) {
    if !changes {
        notices.push(Notice {
            text: t.get("order-line-read-only"),
            refused: false,
        });
    }
}

/// The page of stored line `id`, read again, with `notices`; for the cancel form.
pub(crate) async fn stored_line_page(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    id: LineId,
    notices: Vec<Notice>,
) -> Response {
    match stored_line(opened, &lines, id).await {
        Ok(shown) => line_page(state, opened, lines, shown, None, notices, None).await,
        Err(response) => *response,
    }
}

/// Fills in what a line's form reads besides its fields: the draft that describes its
/// record, its Items' part and its fund's money.
async fn complete(
    state: &AppState,
    opened: &Opened,
    (basket, line): (&StoredBasket, Option<&StoredLine>),
    posted: Option<&Posted>,
    form: &mut OrderLineForm,
) -> Result<(), Box<Response>> {
    form.record_draft = posted
        .and_then(|posted| posted.draft.as_deref())
        .and_then(|key| order_line_source::shown(state, key));
    form.items = items_part(state, basket, line, posted).await?;
    form.shares = shares_part(state, basket, line, posted).await?;
    form.fund_url = state
        .purchases
        .overview
        .is_some()
        .then(|| format!("{}/verba", form.action));
    let stored = line.map(|line| Posted::of(&state.inner.i18n, line));
    form.fund_in_view = match posted.or(stored.as_ref()) {
        Some(fields) => fund_part(state, opened, basket.id, line.map(|line| line.id), fields).await,
        None => None,
    };
    Ok(())
}

/// The money of the fund that `posted` chose, before and after its line
/// (docs/specs/acquisitions/fund-in-view.md, items 1 to 4); `None` with no fund chosen, and
/// when it cannot be read, since the form serves without it.
async fn fund_part(
    state: &AppState,
    opened: &Opened,
    basket: BasketId,
    line: Option<LineId>,
    posted: &Posted,
) -> Option<OrderLineFund> {
    let t = &state.inner.i18n;
    let overview = state.purchases.overview.clone()?;
    let fund = posted.fund.trim().parse().ok().map(FundId)?;
    let order = posted.order(decimal_mark(t), include_tax(state));
    let question = FundQuestion {
        basket,
        edited: line.zip(posted.row_version),
        fund,
        order: order.ok(),
        values: state.technical().fund_values(),
    };
    let staff = opened.session.identity.id;
    let read = tokio::task::spawn_blocking(move || overview.fund_in_view(staff, &question));
    match read.await.ok()? {
        Ok(view) => Some(fund_figures(t, &view)),
        Err(LinesError::Refused(refusal)) => Some(OrderLineFund {
            facts: Vec::new(),
            summary: t.get(refusal.message_key()),
            overdrawn: false,
            warnings: Vec::new(),
        }),
        Err(LinesError::Busy | LinesError::Unavailable(_)) => None,
    }
}

/// `view` as the page says it.
fn fund_figures(t: &I18n, view: &FundInView) -> OrderLineFund {
    let fact = |key: &str, amount: Balance| BasketFact {
        label: t.get(key),
        value: balance_text(t, amount),
    };
    let mut facts = vec![
        fact("funds-allocated", Balance::from(view.allocated)),
        fact("funds-ordered", view.own.ordered),
        fact("funds-spent", view.own.spent),
        fact("funds-available", view.available()),
    ];
    facts.extend(view.line.map(|line| fact("fund-view-line", line)));
    OrderLineFund {
        facts,
        summary: match view.left() {
            Some(left) => t.get_with("fund-view-left", "amount", &balance_text(t, left)),
            None => t.get("fund-view-waiting"),
        },
        overdrawn: view.left().is_some_and(|left| left < Balance::ZERO),
        warnings: view.warnings.iter().map(|w| warning_text(t, *w)).collect(),
    }
}

/// The routes that answer the fund's money while a line's form is filled.
pub(crate) fn fund_routes() -> axum::Router<AppState> {
    use axum::routing::post;
    axum::Router::new()
        .route(
            "/equipe/aquisicao/cestas/{id}/linhas/nova/verba",
            post(new_line_fund),
        )
        .route(
            "/equipe/aquisicao/linhas/{id}/verba",
            post(stored_line_fund),
        )
}

/// The panel for `posted`, or an empty one.
fn fund_answer(figures: Option<OrderLineFund>) -> Response {
    figures.map_or_else(
        || StatusCode::OK.into_response(),
        |figures| render(&figures),
    )
}

/// `POST /equipe/aquisicao/cestas/{id}/linhas/nova/verba`: the fund's money for the new
/// line as the form has it. Nothing is written; it is a POST so that the form's token and
/// notes stay out of the address.
async fn new_line_fund(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (opened, _, basket) = match open_basket(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match posted_form(&opened, pairs) {
        Ok(posted) => fund_answer(fund_part(&state, &opened, basket.id, None, &posted).await),
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/linhas/{id}/verba`: the same for a stored line, whose old cost
/// counts as free.
async fn stored_line_fund(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (opened, _, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Shown::Stored { basket, line } = shown else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match posted_form(&opened, pairs) {
        Ok(posted) if posted.row_version.is_none() => StatusCode::BAD_REQUEST.into_response(),
        Ok(posted) => {
            fund_answer(fund_part(&state, &opened, basket.id, Some(line.id), &posted).await)
        }
        Err(response) => *response,
    }
}

/// The part of a line's form that shares out its copies among the branches (item 18a);
/// none in a standing basket, whose lines have no number of copies, for a subscription,
/// and in a library of one branch.
async fn shares_part(
    state: &AppState,
    basket: &StoredBasket,
    line: Option<&StoredLine>,
    posted: Option<&Posted>,
) -> Result<Option<OrderLineShares>, Box<Response>> {
    let pays_subscription = posted.is_some_and(|posted| posted.subscription.is_some())
        || line.is_some_and(|line| line.subscription.is_some());
    if basket.basket.standing || pays_subscription {
        return Ok(None);
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = blocking(move || catalog.codes_for_new_items()).await?;
    let typed = match (posted, line) {
        (Some(posted), _) => posted.shares.clone(),
        (None, Some(line)) => SharesTyped::of(&line.branches),
        (None, None) => SharesTyped::default(),
    };
    let copies = match (posted, line) {
        (Some(posted), _) => posted.quantity.clone(),
        (None, line) => line.map_or(1, |line| line.terms.quantity).to_string(),
    };
    let t = &state.inner.i18n;
    let hint = "order-line-shares-hint";
    Ok(order_line_shares::part(t, &codes, &typed, (&copies, hint)))
}

/// The Items' part of a line's form, when `basket` makes them on ordering (item 18):
/// the catalog's places, the barcode format in force and what `line` made.
async fn items_part(
    state: &AppState,
    basket: &StoredBasket,
    line: Option<&StoredLine>,
    posted: Option<&Posted>,
) -> Result<Option<OrderLineItems>, Box<Response>> {
    // A subscription's issues make its Items, never its line (item 25).
    let pays_subscription = posted.is_some_and(|posted| posted.subscription.is_some())
        || line.is_some_and(|line| line.subscription.is_some());
    let makes_items = made_on_ordering(
        basket.basket.items_made,
        state.technical().create_items().value,
        basket.basket.standing || pays_subscription,
    );
    if !makes_items {
        return Ok(None);
    }
    let made = line.map_or((0, None), |line| (line.items, line.instance));
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = blocking(move || catalog.codes_for_new_items()).await?;
    let auto_barcode = crate::catalog_settings::auto_barcode(state).await?;
    let typed = posted
        .map(|posted| posted.items.clone())
        .unwrap_or_default();
    Ok(Some(order_line_items::fields(
        &state.inner.i18n,
        &codes,
        &typed,
        made,
        auto_barcode,
    )))
}

/// Sends `command` as the operator; the writer's answer.
pub(crate) async fn send(
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    command: LineCommand,
) -> Result<Result<LineOutput, LineChangeRefusal>, Box<Response>> {
    let actor = opened.session.identity.id;
    let writer = Arc::clone(lines);
    match tokio::task::spawn_blocking(move || writer.change_lines(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(LinesError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(LinesError::Busy | LinesError::Unavailable(_))) | Err(_) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// Query string of the new line page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct NewLineParams {
    #[serde(default)]
    busca: Option<String>,
    #[serde(default)]
    registro: Option<String>,
    #[serde(default)]
    novo: Option<String>,
    #[serde(default)]
    sugestao: Option<String>,
    #[serde(default)]
    assinatura: Option<String>,
    /// The key of the draft that describes the record (item 12a).
    #[serde(default)]
    rascunho: Option<String>,
    /// The source whose answer is asked for, and its page.
    #[serde(default)]
    fonte: Option<i64>,
    #[serde(default)]
    pagina: Option<u32>,
    /// Asks the draft source even when its answer is kept.
    denovo: Option<String>,
}

impl NewLineParams {
    /// The record or the draft chosen for the line; `Err` when it is not a number.
    fn chosen(&self) -> Result<Option<ChosenRecord>, ()> {
        if let Some(key) = &self.rascunho {
            return Ok(Some(ChosenRecord::Draft(key.clone())));
        }
        self.registro
            .as_deref()
            .map(|id| id.trim().parse().map(InstanceId).map(ChosenRecord::Stored))
            .transpose()
            .map_err(drop)
    }
}

/// What a new line is for.
enum ChosenRecord {
    /// A stored record.
    Stored(InstanceId),
    /// The draft of a source, by its key (item 12a).
    Draft(String),
}

/// The record `id` and its title; the answer that ends the request when it is unknown.
async fn record(lines: &Arc<dyn OrderLines>, id: InstanceId) -> Result<String, Box<Response>> {
    let reader = Arc::clone(lines);
    match blocking(move || reader.record_title(id)).await? {
        Some(title) => Ok(title),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// The operator, the lines and basket `id`, which they may add lines to; the answer that
/// ends the request otherwise.
pub(crate) async fn open_basket(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
) -> Result<(Opened, Arc<dyn OrderLines>, StoredBasket), Box<Response>> {
    let opened = open(state, headers)?;
    let lines = lines_of(state)?;
    let basket = stored_basket(&opened, BasketId(id)).await?;
    if !may_change(&opened, &basket) {
        return Err(Box::new(
            Redirect::to(&basket_page(basket.id)).into_response(),
        ));
    }
    Ok((opened, lines, basket))
}

/// `GET /equipe/aquisicao/cestas/{id}/linhas/nova` (items 10 and 13): the search for the
/// record, or with `?registro=` the new line's form, which starts from the vendor's
/// discount, tax rate and list currency.
pub(crate) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<NewLineParams>,
) -> Response {
    let (opened, lines, basket) = match open_basket(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if params.novo.is_some() {
        return new_record_form(&state, &opened, lines, basket, None).await;
    }
    let Ok(chosen) = params.chosen() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut asked = Asked {
        source: params.fonte.map(ServerId),
        page: params.pagina,
        again: params.denovo.is_some(),
        suggestion: None,
    };
    if let Some(suggestion) = params.sugestao {
        let Ok(id) = suggestion.trim().parse::<i64>() else {
            return StatusCode::NOT_FOUND.into_response();
        };
        if chosen.is_some() || params.busca.is_none() {
            let id = SuggestionId(id);
            return suggestion_form(&state, &opened, lines, basket, id, chosen).await;
        }
        asked.suggestion = Some(id);
    }
    if let Some(chosen) = params.assinatura {
        let Ok(id) = chosen.trim().parse::<i64>() else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return subscription_form(&state, &opened, lines, basket, SubscriptionId(id)).await;
    }
    let record_id = match chosen {
        None => {
            let search = params.busca.as_deref().unwrap_or("");
            return pick(&state, &opened, &lines, &basket, search, asked).await;
        }
        Some(ChosenRecord::Draft(key)) => {
            return new_record_form(&state, &opened, lines, basket, Some(key)).await;
        }
        Some(ChosenRecord::Stored(id)) => id,
    };
    let title = match record(&lines, record_id).await {
        Ok(title) => title,
        Err(response) => return *response,
    };
    let vendor = match crate::baskets::vendor_of(&opened.vendors, basket.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let posted = Posted {
        record: Some(record_id.0),
        ..Posted::fresh(&state.inner.i18n, &vendor.vendor.purchasing)
    };
    let shown = Shown::New {
        basket,
        record: record_id,
        title,
    };
    line_page(
        &state,
        &opened,
        lines,
        shown,
        Some(posted),
        Vec::new(),
        None,
    )
    .await
}

/// Leaves out of `posted` a draft that expired, and says so: its record is typed, or
/// searched again (item 12a).
fn drop_expired(state: &AppState, posted: &mut Posted) -> Option<Refusal> {
    let key = posted.draft.as_deref()?;
    if order_line_source::shown(state, key).is_some() {
        return None;
    }
    posted.draft = None;
    Some(Refusal::new("", "draft-expired"))
}

/// The form of a line with a record typed for it, or described by the draft kept under
/// `draft`, starting from the vendor's terms (items 12 and 12a).
async fn new_record_form(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    draft: Option<String>,
) -> Response {
    let vendor = match crate::baskets::vendor_of(&opened.vendors, basket.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let mut posted = Posted {
        new_record: true,
        draft,
        ..Posted::fresh(&state.inner.i18n, &vendor.vendor.purchasing)
    };
    let expired = drop_expired(state, &mut posted);
    let shown = Shown::NewRecord {
        basket,
        duplicates: Vec::new(),
    };
    let posted = Some(posted);
    line_page(state, opened, lines, shown, posted, Vec::new(), expired).await
}

/// The accepted suggestion `posted` names, as the writer takes it.
fn from_suggestion(state: &AppState, suggestion: Option<i64>) -> Option<FromSuggestion> {
    suggestion.map(|id| FromSuggestion {
        suggestion: SuggestionId(id),
        at: now(state),
    })
}

/// The form of a line for an accepted suggestion (item 14): its record, or the record
/// typed from its fields when it has none, and its fund, price, currency and copies over
/// the vendor's terms. For one without a record, `chosen` is the stored record or the
/// draft found for it (item 12a). A suggestion no longer accepted leads back to the search.
async fn suggestion_form(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    id: SuggestionId,
    chosen: Option<ChosenRecord>,
) -> Response {
    let reader = Arc::clone(&lines);
    let found = match blocking(move || reader.suggestion_to_order(id)).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return *response,
    };
    if found.suggestion.status != SuggestionStatus::Accepted {
        return Redirect::to(&new_line_of(basket.id)).into_response();
    }
    let vendor = match crate::baskets::vendor_of(&opened.vendors, basket.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let fresh = Posted::fresh(t, &vendor.vendor.purchasing);
    let fields = &found.suggestion.fields;
    let price = found.cost.price;
    let (record, draft) = match (found.suggestion.instance, chosen) {
        (Some(record), _) | (None, Some(ChosenRecord::Stored(record))) => (Some(record), None),
        (None, Some(ChosenRecord::Draft(key))) => (None, Some(key)),
        (None, None) => (None, None),
    };
    let mut posted = Posted {
        suggestion: Some(id.0),
        record: record.map(|instance| instance.0),
        new_record: record.is_none(),
        draft,
        typed: TypedRecord::of_suggestion(fields),
        quantity: fields
            .quantity
            .map_or(fresh.quantity.clone(), |quantity| quantity.to_string()),
        fund: found
            .cost
            .fund
            .map(|fund| fund.0.to_string())
            .unwrap_or_default(),
        list_price: price
            .map(|price| amount_field(t, price.amount))
            .unwrap_or_default(),
        currency: price
            .and_then(|price| price.currency)
            .map_or(fresh.currency.clone(), |code| code.as_str().to_owned()),
        ..fresh
    };
    let notices = vec![Notice {
        text: t.get_with("order-line-from-suggestion", "title", &fields.title),
        refused: false,
    }];
    let expired = drop_expired(state, &mut posted);
    let source_search = record.is_none().then(|| {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let (isbn, author) = (text(&fields.isbn), text(&fields.author));
        let action = new_line_of(basket.id);
        order_line_source::suggestion_search(state, &action, id.0, [&isbn, &fields.title, &author])
    });
    posted.source_search = source_search.flatten();
    let shown = match record {
        Some(record) => {
            let title = match self::record(&lines, record).await {
                Ok(title) => title,
                Err(response) => return *response,
            };
            Shown::New {
                basket,
                record,
                title,
            }
        }
        None => Shown::NewRecord {
            basket,
            duplicates: Vec::new(),
        },
    };
    let posted = Some(posted);
    line_page(state, opened, lines, shown, posted, notices, expired).await
}

/// The form of a line for a serial subscription (item 25; Koha: `neworderempty.pl` with
/// `from_subscriptionid`): its record, and the fund, prices, discount, tax rate and notes
/// of the last line received for it over the vendor's terms, for one copy as Koha's form
/// shows. A subscription already on order leads back to the search.
async fn subscription_form(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    id: SubscriptionId,
) -> Response {
    let reader = Arc::clone(&lines);
    let found = match blocking(move || reader.subscription_order(id)).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return *response,
    };
    if found.on_order {
        return Redirect::to(&new_line_of(basket.id)).into_response();
    }
    let title = match record(&lines, found.instance).await {
        Ok(title) => title,
        Err(response) => return *response,
    };
    let vendor = match crate::baskets::vendor_of(&opened.vendors, basket.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let fresh = Posted::fresh(t, &vendor.vendor.purchasing);
    let start = match &found.last_received {
        // Koha keeps the vendor's currency and the form's one copy.
        Some(last) => Posted {
            row_version: None,
            quantity: fresh.quantity.clone(),
            currency: fresh.currency.clone(),
            delivery_on: String::new(),
            ..Posted::of(t, last)
        },
        None => fresh,
    };
    let posted = Posted {
        record: Some(found.instance.0),
        subscription: Some(id.0),
        ..start
    };
    let notices = vec![Notice {
        text: t.get_with("order-line-from-subscription", "number", &id.0.to_string()),
        refused: false,
    }];
    let shown = Shown::New {
        basket,
        record: found.instance,
        title,
    };
    line_page(state, opened, lines, shown, Some(posted), notices, None).await
}

/// The record of a line that brings one: the draft of a source as the source sent it, never
/// as the browser did (item 12a), or the typed fields.
fn new_record_of(state: &AppState, posted: &Posted) -> Result<NewRecord, Refusal> {
    if let Some(key) = posted.draft.as_deref() {
        return order_line_source::record(state, key).ok_or(Refusal::new("", "draft-expired"));
    }
    posted.typed.short().record().map_err(|errors| {
        errors.first().map_or(
            Refusal::new("", "order-line-error-record-refused"),
            |error| Refusal::new(field_of(error), error.message_key),
        )
    })
}

/// Adds a line with the record typed for it, unless the record may repeat stored ones
/// and the staff member did not choose "Create anyway" (item 12; record-creation.md,
/// items 29 to 33).
async fn add_with_record(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    basket: StoredBasket,
    mut posted: Posted,
) -> Response {
    let new_line = new_line_of(basket.id);
    let mut found = Vec::new();
    let record = new_record_of(state, &posted);
    if posted.draft.is_some() && record.is_err() {
        posted.draft = None;
    }
    let refusal = match (record, posted_order(state, &posted).await) {
        (Err(refusal), _) | (Ok(_), Err(refusal)) => Some(refusal),
        (Ok(record), Ok(order)) => {
            if !posted.confirmed {
                let asked = Asked {
                    suggestion: posted.suggestion,
                    ..Asked::default()
                };
                let form = asked.form(&new_line, "registro");
                found = duplicates(state, record.clone(), &form).await;
            }
            if found.is_empty() {
                let command = LineCommand::AddWithRecord {
                    send: SendId::parse(&posted.send),
                    basket: basket.id,
                    record: Box::new(record),
                    order,
                    rounding: rounding(state),
                    today: today(state),
                    suggestion: from_suggestion(state, posted.suggestion),
                };
                match send(opened, &lines, command).await {
                    Ok(
                        Ok(LineOutput::Saved { id, .. }) | Err(LineChangeRefusal::AlreadySent(id)),
                    ) => {
                        return Redirect::to(&format!("{}?salvo=1", line_page_of(id)))
                            .into_response();
                    }
                    Ok(Ok(
                        LineOutput::Removed(_)
                        | LineOutput::Cancelled(_)
                        | LineOutput::CancelReasonChanged
                        | LineOutput::SheetModelChanged
                        | LineOutput::Transferred(_)
                        | LineOutput::Duplicated(_)
                        | LineOutput::Switched(_),
                    )) => {
                        return unavailable();
                    }
                    Ok(Err(refusal)) => Some(Refusal::from(refusal)),
                    Err(response) => return *response,
                }
            } else {
                None
            }
        }
    };
    let shown = Shown::NewRecord {
        basket,
        duplicates: found,
    };
    line_page(
        state,
        opened,
        lines,
        shown,
        Some(posted),
        Vec::new(),
        refusal,
    )
    .await
}

/// The records the search finds, each leading to its line's form (item 13).
async fn pick(
    state: &AppState,
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    basket: &StoredBasket,
    search: &str,
    asked: Asked,
) -> Response {
    let search: String = search.trim().chars().take(MAX_SEARCH_CHARS).collect();
    let action = new_line_of(basket.id);
    let Ok(RecordSearch {
        choices,
        sources,
        only,
    }) = order_line_source::look(
        state,
        opened.session.identity.id,
        &action,
        &search,
        asked,
        true,
    )
    .await
    else {
        return unavailable();
    };
    // An ISBN of one record is that record: its form comes at once (item 13a).
    if let Some(known) = only {
        let form = asked.form(&action, "registro");
        return Redirect::to(&format!("{form}{}", known.0)).into_response();
    }
    let reader = Arc::clone(lines);
    let accepted = match blocking(move || reader.accepted_suggestions(SUGGESTIONS)).await {
        Ok(accepted) => accepted,
        Err(response) => return *response,
    };
    let subscriptions =
        crate::order_line_subscription::choices(state, lines, basket.vendor, &search, &action)
            .await;
    let t = &state.inner.i18n;
    let suggestions = accepted
        .into_iter()
        .map(|found| {
            let fields = found.suggestion.fields;
            let copies = t.get_numbers(
                "order-line-suggestion-copies",
                &[("count", u64::from(fields.quantity.unwrap_or(1)))],
            );
            OrderLineChoice {
                url: format!("{action}?sugestao={}", found.suggestion.id.0),
                detail: [fields.author, Some(copies)]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                title: fields.title,
            }
        })
        .collect();
    render(&StaffOrderLinePick {
        t,
        basket: basket.basket.name.clone(),
        basket_page: basket_page(basket.id),
        action,
        search,
        choices,
        sources,
        for_suggestion: asked.suggestion,
        suggestions,
        subscriptions,
    })
}

/// `POST /equipe/aquisicao/cestas/{id}/linhas/nova` (items 10, 11 and 13): adds the line.
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (opened, lines, basket) = match open_basket(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    if posted.new_record {
        return add_with_record(&state, &opened, lines, basket, posted).await;
    }
    let Some(record_id) = posted.record.map(InstanceId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let title = match record(&lines, record_id).await {
        Ok(title) => title,
        Err(response) => return *response,
    };
    let refusal = match posted_order(&state, &posted).await {
        Ok(order) => {
            let command = LineCommand::Add {
                send: SendId::parse(&posted.send),
                basket: basket.id,
                instance: record_id,
                order,
                rounding: rounding(&state),
                today: today(&state),
                suggestion: from_suggestion(&state, posted.suggestion),
                subscription: posted.subscription.map(SubscriptionId),
            };
            match send(&opened, &lines, command).await {
                Ok(Ok(LineOutput::Saved { id, .. }) | Err(LineChangeRefusal::AlreadySent(id))) => {
                    return Redirect::to(&format!("{}?salvo=1", line_page_of(id))).into_response();
                }
                Ok(Ok(
                    LineOutput::Removed(_)
                    | LineOutput::Cancelled(_)
                    | LineOutput::CancelReasonChanged
                    | LineOutput::SheetModelChanged
                    | LineOutput::Transferred(_)
                    | LineOutput::Duplicated(_)
                    | LineOutput::Switched(_),
                )) => {
                    return unavailable();
                }
                Ok(Err(refusal)) => Refusal::from(refusal),
                Err(response) => return *response,
            }
        }
        Err(refusal) => refusal,
    };
    let shown = Shown::New {
        basket,
        record: record_id,
        title,
    };
    line_page(
        &state,
        &opened,
        lines,
        shown,
        Some(posted),
        Vec::new(),
        Some(refusal),
    )
    .await
}

/// Query string of a line's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LineParams {
    #[serde(default)]
    salvo: Option<String>,
    #[serde(default)]
    transferida: Option<String>,
}

/// The operator, the lines, line `id` and its basket; the answer that ends the request
/// otherwise.
pub(crate) async fn open_line(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
) -> Result<(Opened, Arc<dyn OrderLines>, Shown), Box<Response>> {
    let opened = open(state, headers)?;
    let lines = lines_of(state)?;
    let shown = stored_line(&opened, &lines, LineId(id)).await?;
    Ok((opened, lines, shown))
}

/// Line `id` and its basket; the answer that ends the request when it is unknown.
async fn stored_line(
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    id: LineId,
) -> Result<Shown, Box<Response>> {
    let reader = Arc::clone(lines);
    let Some(line) = blocking(move || reader.line(id)).await? else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let basket = stored_basket(opened, line.basket).await?;
    Ok(Shown::Stored {
        basket,
        line: Box::new(line),
    })
}

/// `GET /equipe/aquisicao/linhas/{id}` (items 10 and 16): the line's facts and prices,
/// with its form for staff who may change it.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<LineParams>,
) -> Response {
    let (opened, lines, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notices = if params.salvo.is_some() {
        vec![ok(state.inner.i18n.get("order-line-saved"))]
    } else if params.transferida.is_some() {
        vec![ok(state.inner.i18n.get("order-line-transferred"))]
    } else {
        Vec::new()
    };
    line_page(&state, &opened, lines, shown, None, notices, None).await
}

/// `POST /equipe/aquisicao/linhas/{id}` (item 10): saves the line, priced again.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (opened, lines, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = LineId(id);
    let refusal = match posted_order(&state, &posted).await {
        Ok(order) => {
            let command = LineCommand::Edit {
                id,
                row_version,
                order,
                rounding: rounding(&state),
            };
            match send(&opened, &lines, command).await {
                Ok(Ok(_)) => {
                    return Redirect::to(&format!("{}?salvo=1", line_page_of(id))).into_response();
                }
                Ok(Err(LineChangeRefusal::Unknown(_))) => {
                    return StatusCode::NOT_FOUND.into_response();
                }
                Ok(Err(refusal)) => refusal,
                Err(response) => return *response,
            }
        }
        Err(refusal) => {
            return line_page(
                &state,
                &opened,
                lines,
                shown,
                Some(posted),
                Vec::new(),
                Some(refusal),
            )
            .await;
        }
    };
    refused_again(&state, &opened, lines, id, Some(posted), refusal).await
}

/// The line's page after the writer refused a change: read again, the form keeping `posted`,
/// what was typed. When someone else changed the line first, saving again puts it in place of
/// what the page now shows.
async fn refused_again(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    id: LineId,
    posted: Option<Posted>,
    refusal: LineChangeRefusal,
) -> Response {
    let shown = match stored_line(opened, &lines, id).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let mut refused = Refusal::from(refusal);
    let mut kept = posted;
    if let (LineChangeRefusal::Stale, Shown::Stored { line, .. }, Some(posted)) =
        (refusal, &shown, &mut kept)
    {
        posted.row_version = Some(line.row_version);
        refused = Refusal::new("", "order-line-error-stale-kept");
    }
    line_page(state, opened, lines, shown, kept, Vec::new(), Some(refused)).await
}

/// `POST /equipe/aquisicao/linhas/{id}/remover` (item 10): takes a new line out of its
/// open basket.
pub(crate) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (opened, lines, shown) = match open_line(&state, &headers, id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Shown::Stored { basket, .. } = &shown else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let basket = basket.id;
    let id = LineId(id);
    match send(
        &opened,
        &lines,
        LineCommand::Remove {
            id,
            row_version,
            at: now(&state),
        },
    )
    .await
    {
        Ok(Ok(_)) => {
            Redirect::to(&format!("{}?linha-retirada=1", basket_page(basket))).into_response()
        }
        Ok(Err(LineChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => refused_again(&state, &opened, lines, id, None, refusal).await,
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_posted_form_reads_its_line() {
        let posted = Posted::read(pairs(&[
            ("csrf", "x"),
            ("row_version", "2"),
            ("record", "9"),
            ("fund", "4"),
            ("currency", "USD"),
            ("quantity", "3"),
            ("list_price", "12,5"),
            ("discount", "10"),
            ("tax_rate", "5,5"),
            ("replacement", ""),
            ("unit", "11"),
            ("uncertain", "1"),
            ("note", "n"),
            ("vendor_note", "v"),
            ("delivery_on", "2027-02-01"),
        ]))
        .unwrap();
        assert_eq!((posted.row_version, posted.record), (Some(2), Some(9)));
        let order = posted.order(DecimalMark::Comma, true).unwrap();
        assert_eq!(order.fund, FundId(4));
        assert_eq!(order.currency, Some(CurrencyCode::parse("USD").unwrap()));
        let terms = &order.terms;
        assert_eq!(terms.quantity, 3);
        assert_eq!(terms.list_price.millionths(), 12_500_000);
        assert_eq!(terms.discount.ten_thousandths(), 100_000);
        assert_eq!(terms.tax_rate.ten_thousandths(), 550);
        assert_eq!(terms.replacement, None);
        assert_eq!(terms.unit.map(Amount::millionths), Some(11_000_000));
        assert!(terms.uncertain);
        assert_eq!(terms.delivery_on, Some(jiff::civil::date(2027, 2, 1)));
        let many = vec![("note".to_owned(), String::new()); MAX_FIELDS + 1];
        assert!(Posted::read(many).is_none());
    }

    #[test]
    fn empty_prices_are_zero_and_bad_fields_are_named() {
        let blank = Posted {
            fund: "1".to_owned(),
            quantity: "1".to_owned(),
            ..Posted::default()
        };
        let order = blank.order(DecimalMark::Point, true).unwrap();
        assert_eq!(order.terms.list_price, Amount::ZERO);
        assert_eq!(order.terms.discount, Discount::ZERO);
        assert_eq!(order.terms.tax_rate, TaxRate::ZERO);
        assert_eq!(order.currency, None);
        let field = |posted: Posted| posted.order(DecimalMark::Point, true).unwrap_err().field;
        assert_eq!(
            field(Posted {
                fund: String::new(),
                ..blank.clone()
            }),
            "fund"
        );
        assert_eq!(
            field(Posted {
                quantity: "x".to_owned(),
                ..blank.clone()
            }),
            "quantity"
        );
        assert_eq!(
            field(Posted {
                list_price: "1,2,3".to_owned(),
                ..blank.clone()
            }),
            "list_price"
        );
        assert_eq!(
            field(Posted {
                discount: "100".to_owned(),
                ..blank.clone()
            }),
            "discount"
        );
        assert_eq!(
            field(Posted {
                tax_rate: "-1".to_owned(),
                ..blank.clone()
            }),
            "tax_rate"
        );
        assert_eq!(
            field(Posted {
                unit: "a".to_owned(),
                ..blank.clone()
            }),
            "unit"
        );
        assert_eq!(
            field(Posted {
                currency: "XX".to_owned(),
                ..blank.clone()
            }),
            "currency"
        );
        assert_eq!(
            field(Posted {
                delivery_on: "amanhã".to_owned(),
                ..blank
            }),
            "delivery_on"
        );
    }

    #[test]
    fn refusals_name_their_field() {
        let field = |refusal: LineChangeRefusal| Refusal::from(refusal).field;
        assert_eq!(field(LineRefusal::QuantityOutOfRange.into()), "quantity");
        assert_eq!(field(LineChangeRefusal::FundClosed), "fund");
        assert_eq!(field(LineChangeRefusal::UnknownCurrency), "currency");
        assert_eq!(field(LineChangeRefusal::Stale), "");
    }

    #[test]
    fn a_stored_line_s_fields_save_it_unchanged() {
        let t = I18n::english().unwrap();
        let posted = Posted {
            fund: "2".to_owned(),
            quantity: "4".to_owned(),
            list_price: "10.123456".to_owned(),
            discount: "12.5".to_owned(),
            tax_rate: "7.25".to_owned(),
            replacement: "20.00".to_owned(),
            note: "kept".to_owned(),
            delivery_on: "2027-05-06".to_owned(),
            ..Posted::default()
        };
        let order = posted.order(decimal_mark(&t), true).unwrap();
        let terms = order.terms.clone().checked(false).unwrap();
        let shown = |line: &StoredLine| Posted::of(&t, line);
        let line = stored_for(order.fund, terms);
        let again = shown(&line).order(decimal_mark(&t), true).unwrap();
        assert_eq!(again.terms.checked(false).unwrap(), line.terms);
    }

    fn stored_for(
        fund: FundId,
        terms: elzevir_domain::acquisitions::order_line::LineTerms,
    ) -> StoredLine {
        use elzevir_domain::acquisitions::currency::ExchangeRate;
        use elzevir_domain::acquisitions::order_line::PriceSetting;
        let rate = ExchangeRate::parse("1").unwrap();
        let prices = terms.prices(PriceSetting {
            rate,
            list_includes_tax: true,
            rounding: PriceRounding::Exact,
        });
        StoredLine {
            id: LineId(1),
            row_version: 1,
            basket: BasketId(1),
            instance: Some(InstanceId(1)),
            title: "T".to_owned(),
            fund,
            fund_code: "F".to_owned(),
            currency: None,
            rate,
            list_includes_tax: true,
            terms,
            prices,
            status: LineStatus::New,
            received: 0,
            creator: None,
            created_on: jiff::civil::date(2027, 1, 1),
            items: 0,
            subscription: None,
            branches: Vec::new(),
        }
    }
}
