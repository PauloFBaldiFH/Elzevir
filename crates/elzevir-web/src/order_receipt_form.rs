// SPDX-License-Identifier: GPL-3.0-or-later
//! The form that receives one order line into an invoice
//! (docs/specs/acquisitions/receiving.md, items 12 to 19; Koha: `orderreceive.pl`,
//! `finishreceive.pl`).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::invoices::{
    InvoiceChangeRefusal, InvoiceCommand, InvoiceId, InvoiceOutput, StoredInvoice,
};
use elzevir_app::order_line_items::OrderItems;
use elzevir_app::order_lines::{LineId, StoredLine};
use elzevir_app::order_receipts::{
    LineReceipt, LineSuggestion, OrderedItem, ReceiptPrice, ReceivedItem, SuggestionReceived,
};
use elzevir_app::purchase_suggestions::ReasonList;
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::currency::{CurrencyCode, CurrencyState};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::{ItemStatusChange, ReceiptRefusal};
use elzevir_domain::acquisitions::receiving_price::offered_price;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::suggestion::SuggestionStatus;
use elzevir_web_templates::{BasketChoice, BasketFact, I18n, ReceiptSuggestion, StaffReceipt};
use jiff::civil::Date;

use crate::AppState;
use crate::baskets::blocking;
use crate::budgets::{amount_field, amount_text, decimal_mark};
use crate::circulation::refused;
use crate::invoice_receiving::{receiver, receiving_page};
use crate::invoices::{Opened, open_to_post, read, refused_field, send};
use crate::order_line_items::{self, ItemsTyped};
use crate::order_line_shares::{self, SharesTyped};
use crate::patron_sight::Elsewhere;
use crate::patrons::shown;
use crate::render;
use crate::serials::patterns::today;
use crate::suggestion_cost::fund_groups;
use crate::vendor_purchasing::scaled_text;

/// The form as posted.
#[derive(Debug, Default, Clone)]
pub(crate) struct Posted {
    csrf: String,
    versao_linha: i64,
    versao_nota: i64,
    exemplares: String,
    dia: String,
    /// Whether staff said a day before the order is right (item 12).
    antes_do_pedido: bool,
    fundo: String,
    preco: String,
    moeda: String,
    imposto: String,
    reposicao: String,
    nota: String,
    /// The Items ticked, as posted (item 16).
    itens: Vec<String>,
    /// The fields of the Items made on receiving, as posted (item 17).
    new_items: ItemsTyped,
    /// Which branches the copies are of, as posted (item 17a).
    shares: SharesTyped,
    /// The staff reason chosen for the suggestion, `outro` for the one typed (item 18).
    motivo: String,
    /// The reason typed.
    outro_motivo: String,
}

impl Posted {
    /// The form from its fields; `item` repeats, once for each Item ticked.
    fn of(pairs: Vec<(String, String)>) -> Self {
        let mut posted = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                // A version that does not read is a stale one, which the writer refuses.
                "versao_linha" => posted.versao_linha = value.trim().parse().unwrap_or(0),
                "versao_nota" => posted.versao_nota = value.trim().parse().unwrap_or(0),
                "exemplares" => posted.exemplares = value,
                "dia" => posted.dia = value,
                "antes_do_pedido" => posted.antes_do_pedido = true,
                "fundo" => posted.fundo = value,
                "preco" => posted.preco = value,
                "moeda" => posted.moeda = value,
                "imposto" => posted.imposto = value,
                "reposicao" => posted.reposicao = value,
                "nota" => posted.nota = value,
                "item" => posted.itens.push(value),
                "motivo" => posted.motivo = value,
                "outro_motivo" => posted.outro_motivo = value,
                // Any other field is one of the new Items' or ignored.
                other => {
                    if !posted.shares.read(other, &value) {
                        posted.new_items.read(other, &value);
                    }
                }
            }
        }
        posted
    }
}

/// The invoice, the line and whether the vendor's invoice prices include tax.
struct Read {
    invoice: StoredInvoice,
    line: StoredLine,
    includes_tax: bool,
    /// Whether the line's basket is standing (item 15).
    standing: bool,
    /// The library's active currency and those offered, when it keeps currencies.
    currencies: Vec<(CurrencyCode, bool)>,
    /// The line's Items still on order (item 16).
    items: Vec<OrderedItem>,
    /// The catalog's places and the barcode format, when the basket makes the Items on
    /// receiving (item 17).
    makes_items: Option<(CodeLists, AutoBarcode)>,
    /// The catalog's branches, when the form asks which the copies are of (item 17a).
    shares: Option<CodeLists>,
    /// The last Item the invoice received, whose fields the new ones start from (item 26).
    last_item: Option<ReceivedItem>,
    /// The suggestion the line was ordered for, with the library's staff reasons
    /// (item 18).
    suggestion: Option<(LineSuggestion, Vec<String>)>,
    /// The reader who suggested it, when the account does not see them.
    elsewhere: Elsewhere,
}

/// Reads invoice `id` and line `line`; a line that is not one of the invoice's vendor's
/// lines waiting answers 404, and the writer checks it again.
async fn read_both(
    state: &AppState,
    opened: &Opened,
    id: InvoiceId,
    line: LineId,
) -> Result<Read, Box<Response>> {
    let invoice = read(&opened.invoices, id).await?;
    let not_found = || Box::new(StatusCode::NOT_FOUND.into_response());
    let invoices = Arc::clone(&opened.invoices);
    let vendor = invoice.vendor;
    let awaiting = blocking(move || invoices.awaiting_lines(vendor))
        .await?
        .into_iter()
        .find(|awaiting| awaiting.line == line)
        .ok_or_else(not_found)?;
    let standing = awaiting.standing;
    let lines = state.order_lines.clone().ok_or_else(not_found)?;
    let stored = blocking(move || lines.line(line))
        .await?
        .ok_or_else(not_found)?;
    // A subscription's issues make its Items, never its receipt (item 17).
    let makes_items = if stored.subscription.is_none()
        && awaiting
            .items_made
            .unwrap_or(state.technical().create_items().value)
            == ItemsMade::Receiving
    {
        let catalog = Arc::clone(&state.inner.opac.catalog);
        let codes = blocking(move || catalog.codes_for_new_items()).await?;
        Some((codes, crate::catalog_settings::auto_barcode(state).await?))
    } else {
        None
    };
    let invoices = Arc::clone(&opened.invoices);
    let items = blocking(move || invoices.items_on_order(line)).await?;
    // The Items ticked say their branches; without them, the form asks when it makes the
    // Items or the line was shared out.
    let asks = items.is_empty() && (makes_items.is_some() || !stored.branches.is_empty());
    let shares = match &makes_items {
        Some((codes, _)) if asks => Some(codes.clone()),
        None if asks => {
            let catalog = Arc::clone(&state.inner.opac.catalog);
            Some(blocking(move || catalog.codes_for_new_items()).await?)
        }
        _ => None,
    };
    let last_item = if makes_items.is_some() {
        let invoices = Arc::clone(&opened.invoices);
        let received = invoice.id;
        let items = blocking(move || invoices.received_items(received)).await?;
        items.last().copied()
    } else {
        None
    };
    let invoices = Arc::clone(&opened.invoices);
    let suggestion = match blocking(move || invoices.line_suggestion(line)).await? {
        Some(suggestion) => Some((suggestion, staff_reasons(state).await?)),
        None => None,
    };
    let reader = suggestion
        .iter()
        .filter_map(|(made, _)| made.reader.as_ref());
    let reader = reader.map(|patron| patron.id).collect();
    let elsewhere = Elsewhere::among(state, &opened.session, reader)
        .await
        .map_err(|status| Box::new(status.into_response()))?;
    let vendors = Arc::clone(&opened.vendors);
    let vendor = invoice.vendor;
    let includes_tax = blocking(move || vendors.vendor(vendor))
        .await?
        .is_none_or(|stored| stored.vendor.purchasing.invoice_includes_tax);
    let currencies = match state.currencies.clone() {
        Some(currencies) => blocking(move || currencies.currencies())
            .await?
            .into_iter()
            .filter_map(|currency| match currency.state {
                CurrencyState::Active => Some((currency.code, true)),
                CurrencyState::Offered => Some((currency.code, false)),
                CurrencyState::Archived => None,
            })
            .collect(),
        None => Vec::new(),
    };
    Ok(Read {
        invoice,
        line: stored,
        includes_tax,
        standing,
        currencies,
        items,
        makes_items,
        shares,
        last_item,
        suggestion,
        elsewhere,
    })
}

/// The library's staff reasons for suggestions, by name; none without suggestions.
async fn staff_reasons(state: &AppState) -> Result<Vec<String>, Box<Response>> {
    let Some(port) = state.suggestions.clone() else {
        return Ok(Vec::new());
    };
    let reasons = blocking(move || port.reasons()).await?;
    Ok(reasons
        .into_iter()
        .filter(|reason| reason.list == ReasonList::Staff)
        .map(|reason| reason.name)
        .collect())
}

/// The suggestion's part of the form (item 18): what the reader asked for, the reader,
/// and the reasons the notice may carry, as chosen. The reader is named only for staff who
/// may see patrons (doc 05, section 6, rule 3; docs/specs/circulation/lgpd.md, item 30).
fn suggestion_part(
    t: &I18n,
    sees_patrons: bool,
    read: &Read,
    posted: &Posted,
) -> Option<ReceiptSuggestion> {
    let (suggestion, reasons) = read.suggestion.as_ref()?;
    let reader = suggestion.reader.as_ref().map(|reader| {
        if !sees_patrons {
            return t.get("worklist-reader-withheld");
        }
        if let Some(words) = read.elsewhere.words(reader.id) {
            return words.to_owned();
        }
        let name = match &reader.first_name {
            Some(first) => format!("{first} {}", reader.surname),
            None => reader.surname.clone(),
        };
        t.get_texts(
            "receipt-suggestion-reader",
            &[("name", &name), ("card", &reader.card)],
        )
    });
    Some(ReceiptSuggestion {
        title: suggestion.title.clone(),
        link: format!("/equipe/aquisicao/sugestoes/{}", suggestion.id.0),
        reader,
        available: suggestion.status == SuggestionStatus::Available,
        reasons: reasons
            .iter()
            .map(|reason| BasketChoice {
                value: reason.clone(),
                label: reason.clone(),
                selected: posted.motivo == *reason,
            })
            .collect(),
        other: posted.motivo == "outro",
        typed: posted.outro_motivo.clone(),
    })
}

/// The form's fields as the line offers them (item 12): the copies still awaited (one on
/// a standing line), today, the line's fund, the offered price (item 13), its tax rate,
/// replacement price and note.
fn offered(t: &I18n, read: &Read, today: Date) -> Posted {
    let line = &read.line;
    let awaited = if read.standing {
        1
    } else {
        line.terms.quantity.saturating_sub(line.received)
    };
    let stored = &line.prices.stored;
    Posted {
        versao_linha: line.row_version,
        versao_nota: read.invoice.row_version,
        exemplares: awaited.to_string(),
        dia: today.to_string(),
        fundo: line.fund.0.to_string(),
        preco: amount_field(
            t,
            offered_price(stored.unit, stored.estimated, read.includes_tax),
        ),
        imposto: scaled_text(line.terms.tax_rate.ten_thousandths(), 2, decimal_mark(t)),
        reposicao: amount_field(t, line.prices.form.replacement),
        nota: line.terms.note.clone(),
        // The first Items are ticked, one for each copy awaited (Koha: `orderreceive.tt`).
        itens: read
            .items
            .iter()
            .take(usize::from(awaited))
            .map(|item| item.id.0.to_string())
            .collect(),
        new_items: read
            .last_item
            .as_ref()
            .map(ItemsTyped::like)
            .unwrap_or_default(),
        shares: SharesTyped::of(&line.branches),
        ..Posted::default()
    }
}

/// The line's Items still on order as boxes, ticked as posted (item 16).
fn item_boxes(t: &I18n, read: &Read, posted: &Posted) -> Vec<BasketChoice> {
    read.items
        .iter()
        .map(|item| {
            let value = item.id.0.to_string();
            BasketChoice {
                label: match &item.barcode {
                    Some(barcode) => t.get_texts(
                        "receipt-item",
                        &[("barcode", barcode), ("library", &item.library)],
                    ),
                    None => t.get_texts(
                        "receipt-item-no-barcode",
                        &[("id", &value), ("library", &item.library)],
                    ),
                },
                selected: posted.itens.contains(&value),
                value,
            }
        })
        .collect()
}

/// The currencies of the price, the active one first by its empty value.
fn currency_choices(t: &I18n, read: &Read, posted: &Posted) -> Vec<BasketChoice> {
    read.currencies
        .iter()
        .map(|(code, active)| BasketChoice {
            value: if *active {
                String::new()
            } else {
                code.as_str().to_owned()
            },
            label: if *active {
                t.get_with("receipt-currency-active", "code", code.as_str())
            } else {
                code.as_str().to_owned()
            },
            selected: if *active {
                posted.moeda.trim().is_empty()
            } else {
                posted.moeda.trim() == code.as_str()
            },
        })
        .collect()
}

async fn page(
    state: &AppState,
    opened: &Opened,
    read: &Read,
    posted: &Posted,
    refusal: Option<(&'static str, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let invoices = Arc::clone(&opened.invoices);
    let staff = opened.session.identity.id;
    let kept = read.line.fund;
    let funds = match blocking(move || invoices.fund_choices(staff, Some(kept))).await {
        Ok(funds) => funds,
        Err(response) => return *response,
    };
    let line = &read.line;
    let fact = |key: &str, value: String| BasketFact {
        label: t.get(key),
        value,
    };
    let (refused_field, notices) = match refusal {
        Some((field, text)) => (field, vec![refused(text)]),
        None => ("", Vec::new()),
    };
    let wrong = !notices.is_empty();
    let mut response = render(&StaffReceipt {
        t,
        csrf: &opened.session.csrf,
        heading: t.get_with("receipt-heading", "title", &line.title),
        back: receiving_page(read.invoice.id),
        notices,
        facts: vec![
            fact("receipt-fact-basket", line.basket.0.to_string()),
            fact("receipt-fact-fund", line.fund_code.clone()),
            fact(
                "receipt-fact-copies",
                t.get_numbers(
                    "receiving-copies-of",
                    &[
                        ("received", u64::from(line.received)),
                        ("quantity", u64::from(line.terms.quantity)),
                    ],
                ),
            ),
            fact(
                "receipt-fact-estimated",
                amount_text(t, line.prices.stored.estimated.included),
            ),
            fact(
                "receipt-fact-unit",
                amount_text(t, line.prices.stored.unit.included),
            ),
        ],
        action: format!("{}/{}", receiving_page(read.invoice.id), line.id.0),
        line_version: posted.versao_linha,
        invoice_version: posted.versao_nota,
        copies: posted.exemplares.clone(),
        most: if read.standing {
            elzevir_domain::acquisitions::receipt::MAX_STANDING_COPIES
        } else {
            line.terms.quantity.saturating_sub(line.received).max(1)
        },
        received_on: posted.dia.clone(),
        funds: fund_groups(t, &funds, &posted.fundo),
        price: posted.preco.clone(),
        currencies: currency_choices(t, read, posted),
        tax_rate: posted.imposto.clone(),
        replacement: posted.reposicao.clone(),
        note: posted.nota.clone(),
        items: item_boxes(t, read, posted),
        suggestion: suggestion_part(
            t,
            crate::patrons::sees_patrons(&opened.session),
            read,
            posted,
        ),
        made: read.makes_items.as_ref().map(|(codes, auto_barcode)| {
            order_line_items::fields(t, codes, &posted.new_items, (0, None), *auto_barcode)
        }),
        shares: read.shares.as_ref().and_then(|codes| {
            let hint = (posted.exemplares.as_str(), "receipt-shares-hint");
            order_line_shares::part(t, codes, &posted.shares, hint)
        }),
        early: posted.antes_do_pedido,
        refused_field: refused_field.to_owned(),
    });
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/notas-fiscais/{id}/receber/{line}` (items 12 and 19).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
) -> Response {
    let opened = match receiver(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match read_both(&state, &opened, InvoiceId(id), LineId(line)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let posted = offered(&state.inner.i18n, &read, today(&state));
    page(&state, &opened, &read, &posted, None).await
}

/// What the form typed, or the field it cannot read and the Fluent key that says why.
/// The library's rules a receipt carries.
struct Rules {
    rounding: elzevir_domain::acquisitions::totals::PriceRounding,
    /// `[acquisitions] received_item_status` (item 16).
    item_status: ItemStatusChange,
    /// `[acquisitions] create_items` (item 17).
    items_made: ItemsMade,
    /// Now, for the suggestion's status change and notice (item 18).
    now: jiff::Zoned,
}

fn receipt(
    t: &I18n,
    read: &Read,
    posted: &Posted,
    rules: &Rules,
) -> Result<LineReceipt, (&'static str, &'static str)> {
    let reason = match posted.motivo.as_str() {
        "outro" => posted.outro_motivo.trim(),
        chosen => chosen.trim(),
    };
    let mark = decimal_mark(t);
    let copies = posted
        .exemplares
        .trim()
        .parse::<u16>()
        .map_err(|_| ("copies", "receipt-error-copies"))?;
    let received_on = posted
        .dia
        .trim()
        .parse::<Date>()
        .map_err(|_| ("day", "receipt-error-day"))?;
    let fund = posted
        .fundo
        .trim()
        .parse::<i64>()
        .map(FundId)
        .map_err(|_| ("fund", "receipt-error-fund"))?;
    let amount =
        Amount::parse(&posted.preco, mark).map_err(|_| ("price", "receipt-error-price"))?;
    let price = match posted.moeda.trim() {
        "" => ReceiptPrice::Local(amount),
        code => ReceiptPrice::Foreign {
            amount,
            currency: CurrencyCode::parse(code)
                .map_err(|_| ("currency", "receipt-error-not-foreign"))?,
        },
    };
    let tax_rate = match TaxRate::parse(&posted.imposto, mark) {
        Ok(Some(rate)) => rate,
        Ok(None) => read.line.terms.tax_rate,
        Err(_) => return Err(("tax_rate", "receipt-error-tax-rate")),
    };
    let replacement = match posted.reposicao.trim() {
        "" => read.line.prices.form.replacement,
        text => {
            Amount::parse(text, mark).map_err(|_| ("replacement", "receipt-error-replacement"))?
        }
    };
    Ok(LineReceipt {
        line: read.line.id,
        line_version: posted.versao_linha,
        invoice: read.invoice.id,
        invoice_version: posted.versao_nota,
        copies,
        received_on,
        today: Some(rules.now.date()),
        early: posted.antes_do_pedido,
        fund,
        price,
        tax_rate,
        replacement,
        note: posted.nota.clone(),
        rounding: rules.rounding,
        items: posted
            .itens
            .iter()
            .map(|item| item.trim().parse::<i64>().map(ItemId))
            .collect::<Result<_, _>>()
            .map_err(|_| ("items", "receipt-error-item-not-on-line"))?,
        item_status: rules.item_status,
        made: OrderItems::Checked {
            library: rules.items_made,
            copies: match &read.makes_items {
                Some((_, auto_barcode)) => posted
                    .new_items
                    .or_branch(posted.shares.first())
                    .copies(*auto_barcode, received_on)
                    .map_err(|field| (field, "receipt-items-missing"))?,
                None => None,
            },
        },
        branches: (posted.shares.shares()).map_err(|field| (field, "order-line-shares-number"))?,
        suggestion: Some(SuggestionReceived {
            reason: (!reason.is_empty()).then(|| reason.to_owned()),
            at: rules.now.clone(),
        }),
    })
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/receber/{line}` (items 12 to 15):
/// receives the line and returns to the receiving page.
pub(crate) async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, line)): Path<(i64, i64)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let posted = Posted::of(pairs);
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::ReceiveOrders) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match read_both(&state, &opened, InvoiceId(id), LineId(line)).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rules = Rules {
        rounding: state.technical().price_rounding().value,
        item_status: state.inner.config.receipt_item_statuses.received,
        items_made: state.technical().create_items().value,
        now: crate::circulation::now(&state),
    };
    let typed = match receipt(t, &read, &posted, &rules) {
        Ok(typed) => typed,
        Err((field, key)) => {
            let problem = (field, t.get(key));
            return page(&state, &opened, &read, &posted, Some(problem)).await;
        }
    };
    match send(&opened, InvoiceCommand::Receive(Box::new(typed))).await {
        Ok(Ok(InvoiceOutput::Received(done))) => {
            let line = done.split.unwrap_or(done.line.0);
            let page = receiving_page(read.invoice.id);
            Redirect::to(&format!("{page}?recebida={}", line.0)).into_response()
        }
        // Sent twice: the first sending did the work, so the answer is where it led.
        Ok(Err(InvoiceChangeRefusal::AlreadyReceived)) => Redirect::to(&format!(
            "{}?recebida=repetida",
            receiving_page(read.invoice.id)
        ))
        .into_response(),
        Ok(Err(refusal)) => {
            let key = refusal.message_key();
            let text = match refusal {
                InvoiceChangeRefusal::Receipt(ReceiptRefusal::BeforeOrder { entered }) => {
                    t.get_with(key, "day", &shown(t, entered))
                }
                _ => t.get(key),
            };
            let problem = (refused_field(refusal), text);
            page(&state, &opened, &read, &posted, Some(problem)).await
        }
        // A receipt answers only "received".
        Ok(Ok(_)) => crate::baskets::unavailable(),
        Err(response) => *response,
    }
}
