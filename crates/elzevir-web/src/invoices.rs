// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of vendors' invoices (docs/specs/acquisitions/receiving.md, items 1 to 5 and
//! 9): the list with its filters, a new invoice, and one invoice with its header and the
//! buttons that close, reopen and delete it. Any acquisitions permission shows them
//! (item 2); the forms are offered only to staff whose permission the writer asks for.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::invoices::{
    DayRange, INVOICES_PER_PAGE, InvoiceChangeRefusal, InvoiceCommand, InvoiceFilter,
    InvoiceHeader, InvoiceId, InvoiceOutput, Invoices, InvoicesError, StoredInvoice,
};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::{VendorId, Vendors};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{InvoiceDraft, InvoiceRefusal, number_key};
use elzevir_domain::acquisitions::receipt::ReceiptRefusal;
use elzevir_web_templates::{
    AdjustmentsView, BasketChoice, BasketFact, I18n, InvoiceButton, InvoiceDuplicate,
    InvoiceFilterView, InvoiceForm, InvoiceLinesView, InvoiceRow, Notice, PurchaseFilesLink,
    StaffInvoice, StaffInvoices, VendorSubscriptions,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::baskets::{blocking, unavailable};
use crate::budgets::{amount_field, amount_text, decimal_mark};
use crate::circulation::{ok, refused};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::suggestion_cost::fund_groups;
use crate::{AppState, render};

/// The list's address.
pub(crate) const LIST: &str = "/equipe/aquisicao/notas-fiscais";

/// Where a new invoice starts.
const NEW: &str = "/equipe/aquisicao/notas-fiscais/nova";

/// The acquisitions permissions, any of which shows invoices (item 2).
const ACQUISITIONS: [Permission; 13] = [
    Permission::Currencies,
    Permission::Vendors,
    Permission::Contracts,
    Permission::Budgets,
    Permission::Funds,
    Permission::AllFunds,
    Permission::Orders,
    Permission::AllOrders,
    Permission::Invoices,
    Permission::ReopenInvoices,
    Permission::MergeInvoices,
    Permission::DeleteInvoices,
    Permission::ReceiveOrders,
];

/// Where invoice `id`'s page is.
pub(crate) fn invoice_page(id: InvoiceId) -> String {
    format!("{LIST}/{}", id.0)
}

/// Whether the operator holds any acquisitions permission (item 2).
fn acquisitions(session: &ActiveSession) -> bool {
    ACQUISITIONS
        .iter()
        .any(|permission| session.identity.can(*permission))
}

/// Whether the drawer offers the invoices.
pub(crate) fn keeps_invoices(state: &AppState, session: &ActiveSession) -> bool {
    state.invoices.is_some() && state.vendors.is_some() && acquisitions(session)
}

/// Whether the operator may open the new invoice's form, as `new` checks it.
pub(crate) fn creates_invoices(state: &AppState, session: &ActiveSession) -> bool {
    keeps_invoices(state, session) && session.identity.can(Permission::Invoices)
}

/// The list filtered by vendor `id`.
fn of_vendor(id: VendorId) -> String {
    format!("{LIST}?fornecedor={}", id.0)
}

/// How many invoices each vendor has, for staff who see invoices; none when they do not
/// or storage fails, so the vendor list still shows.
pub(crate) async fn counts(
    state: &AppState,
    session: &ActiveSession,
) -> Option<BTreeMap<VendorId, usize>> {
    if !keeps_invoices(state, session) {
        return None;
    }
    let invoices = state.invoices.clone()?;
    tokio::task::spawn_blocking(move || invoices.invoice_counts())
        .await
        .ok()?
        .ok()
}

/// Vendor `id`'s invoices in words, with the list filtered by it, for the vendor's page
/// (item 9).
pub(crate) async fn beside_vendor(
    state: &AppState,
    session: &ActiveSession,
    id: VendorId,
) -> Option<VendorSubscriptions> {
    let count = counts(state, session).await?.get(&id).copied().unwrap_or(0);
    let t = &state.inner.i18n;
    Some(VendorSubscriptions {
        text: count_text(t, count),
        url: Some(of_vendor(id)),
    })
}

/// `count` invoices in words.
pub(crate) fn count_text(t: &I18n, count: usize) -> String {
    t.get_numbers(
        "vendor-invoices",
        &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
    )
}

/// What an invoice page reads through.
pub(crate) struct Opened {
    pub(crate) session: ActiveSession,
    pub(crate) invoices: Arc<dyn Invoices>,
    pub(crate) vendors: Arc<dyn Vendors>,
}

/// The signed-in operator who sees invoices and the stores; or the answer that ends the
/// request.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(invoices), Some(vendors)) = (state.invoices.clone(), state.vendors.clone()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !acquisitions(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(Opened {
        session,
        invoices,
        vendors,
    })
}

/// The operator signed in with `invoices`, checked against the form's token; or the
/// answer that ends the request.
pub(crate) fn open_to_post(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    permission: Permission,
) -> Result<Opened, Box<Response>> {
    let opened = open(state, headers)?;
    if !tokens_match(&opened.session.csrf, csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    if !opened.session.identity.can(permission) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(opened)
}

/// Every vendor's name by number.
pub(crate) async fn vendor_names(
    vendors: &Arc<dyn Vendors>,
) -> Result<Vec<(VendorId, String, bool)>, Box<Response>> {
    let vendors = Arc::clone(vendors);
    let mut lines = blocking(move || vendors.vendors()).await?;
    // Active vendors first; the list is already by name.
    lines.sort_by_key(|line| !line.active);
    Ok(lines
        .into_iter()
        .map(|line| (line.id, line.name, line.active))
        .collect())
}

/// A select's choices: `none` first, then the vendors, `chosen` selected.
fn vendor_choices(
    none: String,
    vendors: &[(VendorId, String, bool)],
    chosen: Option<VendorId>,
) -> Vec<BasketChoice> {
    let mut choices = vec![BasketChoice {
        value: String::new(),
        label: none,
        selected: chosen.is_none(),
    }];
    choices.extend(vendors.iter().map(|(id, name, _)| BasketChoice {
        value: id.0.to_string(),
        label: name.clone(),
        selected: chosen == Some(*id),
    }));
    choices
}

/// A day typed in a filter or a form: empty is none, anything else must be a day.
fn typed_day(text: &str) -> Result<Option<Date>, ()> {
    match text.trim() {
        "" => Ok(None),
        day => day.parse().map(Some).map_err(|_| ()),
    }
}

/// The list's query string.
#[derive(Debug, Default, Clone, Deserialize, serde::Serialize)]
pub(crate) struct ListParams {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fornecedor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    numero: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    envio_de: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    envio_ate: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    cobranca_de: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    cobranca_ate: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    situacao: String,
    /// Words of the number, the vendor or the records received (receiving item 10).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    busca: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pagina: Option<usize>,
    #[serde(default, skip_serializing)]
    apagada: Option<String>,
}

impl ListParams {
    /// The filter asked for; a day that cannot be read filters nothing.
    fn filter(&self) -> InvoiceFilter {
        let day = |text: &str| typed_day(text).ok().flatten();
        InvoiceFilter {
            vendor: self.fornecedor.trim().parse().ok().map(VendorId),
            number: self.numero.chars().take(100).collect(),
            shipped: DayRange {
                from: day(&self.envio_de),
                to: day(&self.envio_ate),
            },
            billed: DayRange {
                from: day(&self.cobranca_de),
                to: day(&self.cobranca_ate),
            },
            open: match self.situacao.as_str() {
                "abertas" => Some(true),
                "fechadas" => Some(false),
                _ => None,
            },
            found: None,
        }
    }

    /// The words typed for the index, none when empty; at most 200 characters.
    fn words(&self) -> Option<String> {
        let words: String = self.busca.trim().chars().take(200).collect();
        (!words.is_empty()).then_some(words)
    }

    /// The list's address with these filters, on page `page` (from 1).
    fn page_url(&self, page: usize) -> String {
        let mut params = self.clone();
        params.pagina = (page > 1).then_some(page);
        match serde_urlencoded::to_string(&params) {
            Ok(query) if !query.is_empty() => format!("{LIST}?{query}"),
            _ => LIST.to_owned(),
        }
    }
}

/// How many invoices are open and the address of the list with only them, for the hub
/// (docs/specs/acquisitions/fund-in-view.md, item 10); `None` when it cannot be read.
pub(crate) async fn open_count(state: &AppState) -> Option<(u64, Option<String>)> {
    let invoices = state.invoices.clone()?;
    let params = ListParams {
        situacao: "abertas".to_owned(),
        ..ListParams::default()
    };
    let filter = params.filter();
    let read = tokio::task::spawn_blocking(move || invoices.find_invoices(&filter, 0));
    let found = read.await.ok()?.ok()?;
    Some((u64::try_from(found.total).ok()?, Some(params.page_url(1))))
}

/// `GET /equipe/aquisicao/notas-fiscais` (item 9): the invoices the filters find, open
/// ones first, twenty to a page.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let mut filter = params.filter();
    if let Some(words) = params.words() {
        // Without the acquisitions index, words find nothing rather than everything.
        filter.found = Some(match state.acquisitions.clone() {
            Some(index) => match blocking(move || index.find_invoices(&words)).await {
                Ok(found) => found,
                Err(response) => return *response,
            },
            None => Vec::new(),
        });
    }
    let page = params.pagina.unwrap_or(1).max(1);
    let invoices = Arc::clone(&opened.invoices);
    let asked = filter.clone();
    let found = match blocking(move || invoices.find_invoices(&asked, page - 1)).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let vendors = match vendor_names(&opened.vendors).await {
        Ok(vendors) => vendors,
        Err(response) => return *response,
    };
    let names: BTreeMap<VendorId, &str> = vendors
        .iter()
        .map(|(id, name, _)| (*id, name.as_str()))
        .collect();
    let t = &state.inner.i18n;
    let ids = found.invoices.iter().map(|stored| stored.id).collect();
    let mut received = match crate::invoice_lines::received_texts(&opened, t, ids).await {
        Ok(received) => received,
        Err(response) => return *response,
    };
    let rows = found
        .invoices
        .iter()
        .map(|stored| InvoiceRow {
            received: received.remove(&stored.id).unwrap_or_default(),
            ..row(
                t,
                stored,
                names.get(&stored.vendor).copied().unwrap_or_default(),
            )
        })
        .collect();
    let notices = params
        .apagada
        .as_deref()
        .map(|number| vec![ok(t.get_with("invoice-deleted", "number", number))])
        .unwrap_or_default();
    let pages = found.total.div_ceil(INVOICES_PER_PAGE);
    render(&StaffInvoices {
        t,
        notices,
        filter: filter_view(t, &params, &vendors, filter.vendor),
        rows,
        count: t.get_numbers(
            "invoices-count",
            &[("count", u64::try_from(found.total).unwrap_or(u64::MAX))],
        ),
        previous: (page > 1).then(|| params.page_url(page - 1)),
        next: (page < pages).then(|| params.page_url(page + 1)),
        new_invoice: opened
            .session
            .identity
            .can(Permission::Invoices)
            .then(|| NEW.to_owned()),
        merge: opened
            .session
            .identity
            .can(Permission::MergeInvoices)
            .then(|| crate::invoice_merge::MERGE.to_owned()),
    })
}

/// One invoice as the list shows it.
pub(crate) fn row(t: &I18n, stored: &StoredInvoice, vendor: &str) -> InvoiceRow {
    let day = |day: Option<Date>| day.map(|day| shown(t, day)).unwrap_or_default();
    InvoiceRow {
        id: stored.id.0,
        href: invoice_page(stored.id),
        number: stored.invoice.number.clone(),
        vendor: vendor.to_owned(),
        shipped: day(stored.invoice.shipped_on),
        billed: day(stored.invoice.billed_on),
        shipping: stored
            .invoice
            .shipping
            .map(|amount| amount_text(t, amount))
            .unwrap_or_default(),
        closed: stored
            .state
            .closed_on()
            .map(|day| t.get_with("invoice-closed-on", "day", &shown(t, day)))
            .unwrap_or_default(),
        received: String::new(),
    }
}

/// The filters as typed.
fn filter_view(
    t: &I18n,
    params: &ListParams,
    vendors: &[(VendorId, String, bool)],
    chosen: Option<VendorId>,
) -> InvoiceFilterView {
    let state = |value: &str, key: &str| BasketChoice {
        value: value.to_owned(),
        label: t.get(key),
        selected: params.situacao == value,
    };
    InvoiceFilterView {
        vendors: vendor_choices(t.get("invoices-any-vendor"), vendors, chosen),
        number: params.numero.clone(),
        words: params.busca.clone(),
        shipped_from: params.envio_de.clone(),
        shipped_to: params.envio_ate.clone(),
        billed_from: params.cobranca_de.clone(),
        billed_to: params.cobranca_ate.clone(),
        states: vec![
            state("", "invoices-any-state"),
            state("abertas", "invoices-open"),
            state("fechadas", "invoices-closed"),
        ],
    }
}

/// The header form as posted.
#[derive(Debug, Default, Clone, Deserialize)]
pub(crate) struct Posted {
    pub(crate) csrf: String,
    #[serde(default)]
    pub(crate) row_version: Option<i64>,
    #[serde(default)]
    fornecedor: String,
    #[serde(default)]
    pub(crate) numero: String,
    #[serde(default)]
    pub(crate) envio: String,
    #[serde(default)]
    pub(crate) cobranca: String,
    #[serde(default)]
    pub(crate) frete: String,
    #[serde(default)]
    pub(crate) fundo: String,
    /// Sent once the warning of a repeated number was shown (item 3).
    #[serde(default)]
    confirmado: Option<String>,
}

/// A field the form cannot read, and the Fluent key that says why.
pub(crate) struct Problem {
    pub(crate) field: &'static str,
    pub(crate) key: &'static str,
}

impl Posted {
    /// The fields of a stored invoice, the shipping cost with every decimal place it holds.
    pub(crate) fn of(t: &I18n, stored: &StoredInvoice) -> Self {
        let day = |day: Option<Date>| day.map(|day| day.to_string()).unwrap_or_default();
        Self {
            row_version: Some(stored.row_version),
            fornecedor: stored.vendor.0.to_string(),
            numero: stored.invoice.number.clone(),
            envio: day(stored.invoice.shipped_on),
            cobranca: day(stored.invoice.billed_on),
            frete: stored
                .invoice
                .shipping
                .map(|amount| amount_field(t, amount))
                .unwrap_or_default(),
            fundo: stored
                .shipping_fund
                .map(|fund| fund.0.to_string())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    /// A new invoice of `vendor` shipped on `today`, as the receiving page starts it
    /// (receiving item 19).
    pub(crate) fn shipped_on(vendor: VendorId, today: Date) -> Self {
        Self {
            fornecedor: vendor.0.to_string(),
            envio: today.to_string(),
            ..Self::default()
        }
    }

    /// The form as posted, for `vendor`, which the address names.
    pub(crate) fn of_vendor(self, vendor: VendorId) -> Self {
        Self {
            fornecedor: vendor.0.to_string(),
            ..self
        }
    }

    /// The vendor chosen on a new invoice's form.
    pub(crate) fn vendor(&self) -> Option<VendorId> {
        self.fornecedor.trim().parse().ok().map(VendorId)
    }

    /// The header typed.
    pub(crate) fn header(&self, t: &I18n) -> Result<InvoiceHeader, Problem> {
        let shipped_on = typed_day(&self.envio).map_err(|()| Problem {
            field: "shipped_on",
            key: "invoice-error-day",
        })?;
        let billed_on = typed_day(&self.cobranca).map_err(|()| Problem {
            field: "billed_on",
            key: "invoice-error-day",
        })?;
        let shipping = match self.frete.trim() {
            "" => None,
            text => Some(Amount::parse(text, decimal_mark(t)).map_err(|_| Problem {
                field: "shipping",
                key: "invoice-error-shipping",
            })?),
        };
        let shipping_fund = match self.fundo.trim() {
            "" => None,
            id => Some(FundId(id.parse().map_err(|_| Problem {
                field: "fund",
                key: "invoice-error-unknown-fund",
            })?)),
        };
        Ok(InvoiceHeader {
            invoice: InvoiceDraft {
                number: self.numero.clone(),
                shipped_on,
                billed_on,
                shipping,
            },
            shipping_fund,
        })
    }
}

/// The field a refusal names.
pub(crate) const fn refused_field(refusal: InvoiceChangeRefusal) -> &'static str {
    match refusal {
        InvoiceChangeRefusal::Invalid(
            InvoiceRefusal::NumberMissing | InvoiceRefusal::NumberTooLong,
        ) => "number",
        InvoiceChangeRefusal::UnknownVendor(_) => "vendor",
        InvoiceChangeRefusal::UnknownFund(_)
        | InvoiceChangeRefusal::FundClosed
        | InvoiceChangeRefusal::FundNotYours => "fund",
        InvoiceChangeRefusal::State(_)
        | InvoiceChangeRefusal::Unknown(_)
        | InvoiceChangeRefusal::Stale
        | InvoiceChangeRefusal::Adjustment(_)
        | InvoiceChangeRefusal::UnknownAdjustment(_)
        | InvoiceChangeRefusal::BadReasonName
        | InvoiceChangeRefusal::ReasonTaken
        | InvoiceChangeRefusal::UnknownReason(_)
        | InvoiceChangeRefusal::MergeAlone
        | InvoiceChangeRefusal::MergeTooMany
        | InvoiceChangeRefusal::MergeVendors
        | InvoiceChangeRefusal::MergeStates
        | InvoiceChangeRefusal::HasLines(_)
        | InvoiceChangeRefusal::HasDocuments(_)
        | InvoiceChangeRefusal::PaysPackages(_)
        | InvoiceChangeRefusal::FieldsDiffer
        | InvoiceChangeRefusal::UnknownLine(_)
        | InvoiceChangeRefusal::LineStale
        | InvoiceChangeRefusal::AlreadyReceived
        | InvoiceChangeRefusal::AlreadyUndone
        | InvoiceChangeRefusal::OtherVendor
        | InvoiceChangeRefusal::InvoiceClosed
        | InvoiceChangeRefusal::NotReceived
        | InvoiceChangeRefusal::ParentReceived(_)
        | InvoiceChangeRefusal::ParentGone
        | InvoiceChangeRefusal::UndoOnClosedInvoice
        | InvoiceChangeRefusal::AlreadySent(_)
        | InvoiceChangeRefusal::ItemKept { .. } => "",
        InvoiceChangeRefusal::Receipt(ReceiptRefusal::NotYet) => "day",
        InvoiceChangeRefusal::Receipt(ReceiptRefusal::BeforeOrder { .. }) => "early",
        InvoiceChangeRefusal::Receipt(_) => "copies",
        InvoiceChangeRefusal::NoteTooLong => "note",
        InvoiceChangeRefusal::NotForeign => "currency",
        InvoiceChangeRefusal::ItemsTicked { .. } | InvoiceChangeRefusal::ItemNotOnLine(_) => {
            "items"
        }
        InvoiceChangeRefusal::Items(refusal) => crate::order_line_items::refused_field(refusal),
        InvoiceChangeRefusal::SuggestionReasonTooLong => "suggestion_reason",
    }
}

/// What the page of one invoice, or of a new one, shows besides its form.
#[derive(Default)]
pub(crate) struct Page {
    pub(crate) stored: Option<StoredInvoice>,
    pub(crate) notices: Vec<Notice>,
    pub(crate) refused_field: &'static str,
    pub(crate) duplicates: Vec<StoredInvoice>,
    /// An adjustment's form as typed, shown again after a refusal.
    pub(crate) adjustment: Option<crate::invoice_adjustments::Typed>,
}

/// What the page shows of an invoice that exists, below its header.
#[derive(Default)]
struct Parts {
    adjustments: Option<AdjustmentsView>,
    lines: Option<InvoiceLinesView>,
    documents: Option<PurchaseFilesLink>,
    own: crate::purchase_fields::OnPage,
}

/// The parts of `stored`, none for a new invoice; `typed` is an adjustment's form shown
/// again.
async fn parts(
    state: &AppState,
    opened: &Opened,
    stored: Option<&StoredInvoice>,
    typed: Option<&crate::invoice_adjustments::Typed>,
) -> Result<Parts, Box<Response>> {
    let Some(stored) = stored else {
        return Ok(Parts::default());
    };
    let owner = elzevir_app::purchase_files::PurchaseOwner::Invoice(stored.id);
    Ok(Parts {
        adjustments: Some(crate::invoice_adjustments::view(state, opened, stored, typed).await?),
        lines: Some(crate::invoice_lines::view(state, opened, stored).await?),
        documents: crate::purchase_files::link(state, owner.into()).await?,
        own: crate::purchase_fields::on_page(
            state,
            owner,
            opened.session.identity.can(Permission::Invoices),
        )
        .await?,
    })
}

/// The page with `posted` in its form; a stored invoice's own values when none.
pub(crate) async fn page(
    state: &AppState,
    opened: &Opened,
    posted: Option<Posted>,
    page: Page,
) -> Response {
    let t = &state.inner.i18n;
    let identity = &opened.session.identity;
    let stored = page.stored.as_ref();
    let posted = posted
        .or_else(|| stored.map(|stored| Posted::of(t, stored)))
        .unwrap_or_default();
    let kept = stored.and_then(|stored| stored.shipping_fund);
    let invoices = Arc::clone(&opened.invoices);
    let staff = identity.id;
    let funds = match blocking(move || invoices.fund_choices(staff, kept)).await {
        Ok(funds) => funds,
        Err(response) => return *response,
    };
    let vendors = match vendor_names(&opened.vendors).await {
        Ok(vendors) => vendors,
        Err(response) => return *response,
    };
    let vendor_name = |id: VendorId| {
        vendors
            .iter()
            .find(|(vendor, _, _)| *vendor == id)
            .map(|(_, name, _)| name.clone())
            .unwrap_or_default()
    };
    let form = identity.can(Permission::Invoices).then(|| {
        let action = stored.map_or_else(|| NEW.to_owned(), |stored| invoice_page(stored.id));
        InvoiceForm {
            vendors: stored
                .is_none()
                .then(|| vendor_choices(t.get("invoice-choose-vendor"), &vendors, posted.vendor())),
            ..form_view(
                t,
                action,
                &posted,
                &funds,
                page.refused_field,
                &page.duplicates,
            )
        }
    });
    let button = |suffix: &str, stored: &StoredInvoice| InvoiceButton {
        action: format!("{}/{suffix}", invoice_page(stored.id)),
        row_version: stored.row_version,
    };
    let parts = match parts(state, opened, stored, page.adjustment.as_ref()).await {
        Ok(parts) => parts,
        Err(response) => return *response,
    };
    let is_open = stored.is_some_and(|stored| stored.state.closed_on().is_none());
    let response = render(&StaffInvoice {
        t,
        csrf: &opened.session.csrf,
        heading: stored.map_or_else(
            || t.get("invoice-new-heading"),
            |stored| t.get_with("invoice-heading", "number", &stored.invoice.number),
        ),
        notices: page.notices.clone(),
        facts: stored
            .map(|stored| facts(t, stored, &vendor_name(stored.vendor), &funds))
            .into_iter()
            .flatten()
            .chain(parts.own.facts)
            .collect(),
        form,
        close: stored
            .filter(|_| is_open && identity.can(Permission::Invoices))
            .map(|stored| button("fechar", stored)),
        reopen: stored
            .filter(|_| {
                !is_open
                    && identity.can(Permission::Invoices)
                    && identity.can(Permission::ReopenInvoices)
            })
            .map(|stored| button("reabrir", stored)),
        delete: stored
            .filter(|_| identity.can(Permission::DeleteInvoices))
            .map(|stored| button("apagar", stored)),
        history: stored.map(|stored| format!("{}/historico", invoice_page(stored.id))),
        documents: parts.documents,
        fields: parts.own.link,
        adjustments: parts.adjustments,
        lines: parts.lines,
        receive: stored
            .filter(|_| is_open && identity.can(Permission::ReceiveOrders))
            .map(|stored| crate::invoice_receiving::receiving_page(stored.id)),
    });
    with_status(response, &page.notices, !page.duplicates.is_empty())
}

/// The header form with `posted`, posting to `action`, the field `refused` marked and
/// the invoices of the same number listed; the vendor is not offered.
pub(crate) fn form_view(
    t: &I18n,
    action: String,
    posted: &Posted,
    funds: &[elzevir_app::suggestion_cost::FundChoice],
    refused: &str,
    duplicates: &[StoredInvoice],
) -> InvoiceForm {
    InvoiceForm {
        action,
        row_version: posted.row_version,
        vendors: None,
        number: posted.numero.clone(),
        shipped_on: posted.envio.clone(),
        billed_on: posted.cobranca.clone(),
        shipping: posted.frete.clone(),
        funds: fund_groups(t, funds, &posted.fundo),
        no_fund: posted.fundo.trim().is_empty(),
        refused_field: refused.to_owned(),
        duplicates: duplicates
            .iter()
            .map(|duplicate| InvoiceDuplicate {
                href: invoice_page(duplicate.id),
                label: duplicate_label(t, duplicate),
            })
            .collect(),
    }
}

/// A refused or warned form answers 422, so tests and tools can tell it from a page.
pub(crate) fn with_status(mut response: Response, notices: &[Notice], warned: bool) -> Response {
    let refusal = warned || notices.iter().any(|notice| notice.refused);
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// An invoice with the same number, as the warning lists it.
fn duplicate_label(t: &I18n, stored: &StoredInvoice) -> String {
    match stored.invoice.shipped_on {
        Some(day) => t.get_texts(
            "invoice-duplicate-shipped",
            &[
                ("number", stored.invoice.number.as_str()),
                ("day", shown(t, day).as_str()),
            ],
        ),
        None => stored.invoice.number.clone(),
    }
}

/// What a stored invoice is.
fn facts(
    t: &I18n,
    stored: &StoredInvoice,
    vendor: &str,
    funds: &[elzevir_app::suggestion_cost::FundChoice],
) -> Vec<BasketFact> {
    let fact = |key: &str, value: String| BasketFact {
        label: t.get(key),
        value,
    };
    let day = |day: Option<Date>| day.map_or_else(|| t.get("invoice-no-day"), |day| shown(t, day));
    let mut facts = vec![
        fact("invoice-vendor", vendor.to_owned()),
        fact("invoice-shipped", day(stored.invoice.shipped_on)),
        fact("invoice-billed", day(stored.invoice.billed_on)),
        fact(
            "invoice-shipping",
            stored.invoice.shipping.map_or_else(
                || amount_text(t, Amount::ZERO),
                |amount| amount_text(t, amount),
            ),
        ),
    ];
    if let Some(fund) = stored.shipping_fund {
        let name = funds
            .iter()
            .find(|choice| choice.id == fund)
            .map(|choice| format!("{} – {}", choice.code, choice.name))
            .unwrap_or_default();
        facts.push(fact("invoice-shipping-fund", name));
    }
    facts.push(fact(
        "invoice-state",
        stored.state.closed_on().map_or_else(
            || t.get("invoice-open"),
            |day| t.get_with("invoice-closed-on", "day", &shown(t, day)),
        ),
    ));
    facts
}

/// Reads invoice `id`; the answer that ends the request when it is unknown or storage
/// fails.
pub(crate) async fn read(
    invoices: &Arc<dyn Invoices>,
    id: InvoiceId,
) -> Result<StoredInvoice, Box<Response>> {
    let invoices = Arc::clone(invoices);
    match blocking(move || invoices.invoice(id)).await? {
        Some(stored) => Ok(stored),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// Query string of an invoice's page or of a new invoice's form.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    salva: Option<String>,
    #[serde(default)]
    ajuste: Option<String>,
    #[serde(default)]
    juntada: Option<String>,
    #[serde(default)]
    fornecedor: Option<String>,
}

/// `GET /equipe/aquisicao/notas-fiscais/nova` (items 1 and 2): the form of a new invoice,
/// the vendor of `?fornecedor=` chosen.
pub(crate) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !opened.session.identity.can(Permission::Invoices) {
        return crate::refusal::lacks(&[Permission::Invoices]);
    }
    let posted = Posted {
        fornecedor: params.fornecedor.unwrap_or_default(),
        ..Posted::default()
    };
    page(&state, &opened, Some(posted), Page::default()).await
}

/// The invoices of `vendor` with the number typed but `except`, when the warning was not
/// shown yet (item 3).
pub(crate) async fn duplicates(
    opened: &Opened,
    vendor: VendorId,
    posted: &Posted,
    except: Option<InvoiceId>,
) -> Result<Vec<StoredInvoice>, Box<Response>> {
    if posted.confirmado.is_some() {
        return Ok(Vec::new());
    }
    let invoices = Arc::clone(&opened.invoices);
    let number = posted.numero.clone();
    blocking(move || invoices.same_number(vendor, &number, except)).await
}

/// Sends `command` as the operator.
pub(crate) async fn send(
    opened: &Opened,
    command: InvoiceCommand,
) -> Result<Result<InvoiceOutput, InvoiceChangeRefusal>, Box<Response>> {
    let invoices = Arc::clone(&opened.invoices);
    let actor = opened.session.identity.id;
    match tokio::task::spawn_blocking(move || invoices.change_invoices(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(InvoicesError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(InvoicesError::Busy | InvoicesError::Unavailable(_))) | Err(_) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// The form again with the problem `field` and `key`.
pub(crate) fn problem_page(
    t: &I18n,
    stored: Option<StoredInvoice>,
    field: &'static str,
    key: &str,
) -> Page {
    Page {
        stored,
        notices: vec![refused(t.get(key))],
        refused_field: field,
        ..Page::default()
    }
}

/// `POST /equipe/aquisicao/notas-fiscais/nova` (items 1 to 3): creates the invoice and
/// opens its page, after the warning of a repeated number.
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::Invoices) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let Some(vendor) = posted.vendor() else {
        let shown = problem_page(t, None, "vendor", "invoice-error-vendor-missing");
        return page(&state, &opened, Some(posted), shown).await;
    };
    let header = match posted.header(t) {
        Ok(header) => header,
        Err(problem) => {
            let shown = problem_page(t, None, problem.field, problem.key);
            return page(&state, &opened, Some(posted), shown).await;
        }
    };
    let found = match duplicates(&opened, vendor, &posted, None).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    if !found.is_empty() {
        let warned = Page {
            duplicates: found,
            ..Page::default()
        };
        return page(&state, &opened, Some(posted), warned).await;
    }
    match send(&opened, InvoiceCommand::Add { vendor, header }).await {
        Ok(Ok(InvoiceOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salva=1", invoice_page(id))).into_response()
        }
        Ok(Err(refusal)) => {
            let shown = problem_page(t, None, refused_field(refusal), refusal.message_key());
            page(&state, &opened, Some(posted), shown).await
        }
        // An add answers only "saved".
        Ok(Ok(_)) => unavailable(),
        Err(response) => *response,
    }
}

/// `GET /equipe/aquisicao/notas-fiscais/{id}` (item 9).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(&opened.invoices, InvoiceId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let shown = Page {
        stored: Some(stored),
        notices: params
            .salva
            .map(|_| ok(t.get("invoice-saved")))
            .into_iter()
            .chain(params.ajuste.map(|_| ok(t.get("adjustment-saved"))))
            .chain(params.juntada.map(|_| ok(t.get("invoice-merged"))))
            .collect(),
        ..Page::default()
    };
    page(&state, &opened, None, shown).await
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}` (items 1 and 3): saves the header, after
/// the warning when the number changes to one the vendor already has.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let opened = match open_to_post(&state, &headers, &posted.csrf, Permission::Invoices) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(&opened.invoices, InvoiceId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let header = match posted.header(t) {
        Ok(header) => header,
        Err(problem) => {
            let shown = problem_page(t, Some(stored), problem.field, problem.key);
            return page(&state, &opened, Some(posted), shown).await;
        }
    };
    if number_key(&posted.numero) != number_key(&stored.invoice.number) {
        let found = match duplicates(&opened, stored.vendor, &posted, Some(stored.id)).await {
            Ok(found) => found,
            Err(response) => return *response,
        };
        if !found.is_empty() {
            let warned = Page {
                stored: Some(stored),
                duplicates: found,
                ..Page::default()
            };
            return page(&state, &opened, Some(posted), warned).await;
        }
    }
    let command = InvoiceCommand::Edit {
        id: stored.id,
        row_version: posted.row_version.unwrap_or_default(),
        header,
    };
    match send(&opened, command).await {
        Ok(Ok(InvoiceOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salva=1", invoice_page(id))).into_response()
        }
        Ok(Err(refusal)) => {
            let shown = problem_page(
                t,
                Some(stored),
                refused_field(refusal),
                refusal.message_key(),
            );
            page(&state, &opened, Some(posted), shown).await
        }
        // A save answers only "saved".
        Ok(Ok(_)) => unavailable(),
        Err(response) => *response,
    }
}

/// A form that posts only the version read.
#[derive(Deserialize)]
pub(crate) struct VersionForm {
    csrf: String,
    row_version: i64,
}

/// Which button was pressed.
#[derive(Clone, Copy)]
enum Pressed {
    Close,
    Reopen,
    Delete,
}

/// Closes, reopens or deletes invoice `id` (items 4 and 5).
async fn press(
    state: &AppState,
    headers: &HeaderMap,
    id: InvoiceId,
    form: VersionForm,
    pressed: Pressed,
) -> Response {
    let permission = match pressed {
        Pressed::Close => Permission::Invoices,
        Pressed::Reopen => Permission::ReopenInvoices,
        Pressed::Delete => Permission::DeleteInvoices,
    };
    let opened = match open_to_post(state, headers, &form.csrf, permission) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // Reopening needs `invoices` too, as Koha's page does (item 2).
    if !opened.session.identity.can(Permission::Invoices) {
        return crate::refusal::lacks(&[Permission::Invoices]);
    }
    let stored = match read(&opened.invoices, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let row_version = form.row_version;
    let command = match pressed {
        Pressed::Close => InvoiceCommand::Close {
            id,
            row_version,
            today: today(state),
        },
        Pressed::Reopen => InvoiceCommand::Reopen { id, row_version },
        Pressed::Delete => InvoiceCommand::Delete { id, row_version },
    };
    let t = &state.inner.i18n;
    match send(&opened, command).await {
        Ok(Ok(InvoiceOutput::Deleted(_))) => {
            let query = serde_urlencoded::to_string([("apagada", stored.invoice.number.as_str())])
                .unwrap_or_default();
            Redirect::to(&format!("{LIST}?{query}")).into_response()
        }
        Ok(Ok(InvoiceOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salva=1", invoice_page(id))).into_response()
        }
        // A button never changes an adjustment or a reason.
        Ok(Ok(
            InvoiceOutput::AdjustmentSaved { .. }
            | InvoiceOutput::AdjustmentDeleted(_)
            | InvoiceOutput::ReasonChanged
            | InvoiceOutput::Received(_)
            | InvoiceOutput::ReceiptUndone(_)
            | InvoiceOutput::Switched(_)
            | InvoiceOutput::ReasonsSwitched(_)
            | InvoiceOutput::ReceiptsSwitched(_),
        )) => unavailable(),
        Ok(Err(refusal)) => {
            // Show the invoice as it is now, since a refusal is mostly a stale page.
            let now = match read(&opened.invoices, id).await {
                Ok(now) => now,
                Err(response) => return *response,
            };
            let shown = problem_page(t, Some(now), "", refusal.message_key());
            page(state, &opened, None, shown).await
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/fechar` (item 4).
pub(crate) async fn close(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    press(&state, &headers, InvoiceId(id), form, Pressed::Close).await
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/reabrir` (item 4).
pub(crate) async fn reopen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    press(&state, &headers, InvoiceId(id), form, Pressed::Reopen).await
}

/// `POST /equipe/aquisicao/notas-fiscais/{id}/apagar` (item 5).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    press(&state, &headers, InvoiceId(id), form, Pressed::Delete).await
}
