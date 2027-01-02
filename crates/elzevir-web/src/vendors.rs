// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the vendor registry (docs/specs/acquisitions/vendors.md, items 9 and
//! 10, with the acquisitions fields of items 14 to 20).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::acquisition_search::AcquisitionIndex;
use elzevir_app::authority_duplicates::folded;
use elzevir_app::search::SearchError;
use elzevir_app::staff::Permission;
use elzevir_app::subscription_search::SubscriptionQuery;
use elzevir_app::vendors::{
    PaymentMethod, StoredVendor, VendorChangeRefusal, VendorCommand, VendorId, VendorLine,
    VendorOutput, Vendors, VendorsError,
};
use elzevir_domain::acquisitions::currency::Currency;
use elzevir_domain::acquisitions::purchasing::{Purchasing, PurchasingRefusal};
use elzevir_domain::acquisitions::vendor::{Contact, Vendor, VendorRefusal};
use elzevir_web_templates::{
    ContactCard, I18n, Notice, OtherNameRow, StaffVendor, StaffVendors, VendorContracts,
    VendorForm, VendorRow, VendorSubscriptions, url_encode,
};
use serde::Deserialize;

use crate::budgets::decimal_mark;
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::serials::patterns::today;
use crate::serials::subscriptions::sees_subscriptions;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::vendor_purchasing::{FormProblem, PostedPurchasing, Taken, field_label};
use crate::{AppState, render};

/// Where the list is.
const LIST: &str = "/equipe/aquisicao/fornecedores";

/// Vendors a page of the list shows (item 9).
const ROWS_PER_PAGE: usize = 50;

/// The highest contact number a form may post: twice the most contacts a vendor keeps, so
/// that cards added and removed on the page still fit (item 2).
const MAX_CARD_NUMBER: usize = 200;

/// The signed-in operator with the vendors permission and the store, or the answer that
/// ends the request (items 8 and 9).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn Vendors>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(vendors) = state.vendors.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Vendors) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Vendors])));
    }
    Ok((session, vendors))
}

/// Whether the operator may keep the vendors, for the drawer.
pub(crate) fn keeps_vendors(state: &AppState, session: &ActiveSession) -> bool {
    state.vendors.is_some() && session.identity.can(Permission::Vendors)
}

/// The page of vendor `id`.
pub(crate) fn page_of(id: VendorId) -> String {
    format!("{LIST}/{}", id.0)
}

/// Query string of the list (item 9).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    nome: String,
    #[serde(default)]
    inativos: Option<String>,
    #[serde(default)]
    apagado: Option<String>,
    #[serde(default)]
    pagina: String,
}

/// The address of `page` of the list the box and the tick ask for.
fn address(filter: &str, inactive: bool, page: usize) -> String {
    let mut asked = Vec::new();
    if !filter.trim().is_empty() {
        asked.push(format!("nome={}", url_encode(filter)));
    }
    if inactive {
        asked.push("inativos=1".to_owned());
    }
    if page > 1 {
        asked.push(format!("pagina={page}"));
    }
    if asked.is_empty() {
        LIST.to_owned()
    } else {
        format!("{LIST}?{}", asked.join("&"))
    }
}

/// "Vendors 51 to 100 of 120, by name"; `None` when one page has them all.
fn range(t: &I18n, page: usize, listed: usize, found: usize) -> Option<String> {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let before = (page - 1).saturating_mul(ROWS_PER_PAGE);
    (listed < found).then(|| {
        t.get_numbers(
            "vendors-range",
            &[
                ("first", number(before + 1)),
                ("last", number(before + listed)),
                ("total", number(found)),
            ],
        )
    })
}

/// Which vendors the box asks for: every one, the ones the acquisitions index found by
/// every word typed (item 24), or, without the index, the ones whose name or other name
/// holds the text.
enum Wanted {
    Every,
    Found(BTreeSet<VendorId>),
    Holding(String),
}

impl Wanted {
    fn takes(&self, line: &VendorLine) -> bool {
        match self {
            Self::Every => true,
            Self::Found(ids) => ids.contains(&line.id),
            Self::Holding(text) => std::iter::once(&line.name)
                .chain(&line.other_names)
                .any(|name| folded(name).contains(text.as_str())),
        }
    }
}

/// What the box asks for, searching the index when there is one.
fn wanted(
    index: Option<&dyn AcquisitionIndex>,
    filter: &str,
    inactive: bool,
) -> Result<Wanted, SearchError> {
    if filter.trim().is_empty() {
        return Ok(Wanted::Every);
    }
    Ok(match index {
        Some(index) => Wanted::Found(index.find_vendors(filter, inactive)?.into_iter().collect()),
        None => Wanted::Holding(folded(filter)),
    })
}

/// The lines shown, in the list's order by name: active ones unless `inactive`, that the
/// box asks for.
fn shown<'a>(lines: &'a [VendorLine], wanted: &Wanted, inactive: bool) -> Vec<&'a VendorLine> {
    lines
        .iter()
        .filter(|line| inactive || line.active)
        .filter(|line| wanted.takes(line))
        .collect()
}

/// `GET /equipe/aquisicao/fornecedores` (item 9).
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let invoices = crate::invoices::counts(&state, &session).await;
    let inactive = params.inativos.is_some();
    let filter = params.nome.chars().take(200).collect::<String>();
    let index = state.acquisitions.clone();
    let typed = filter.clone();
    let read = tokio::task::spawn_blocking(move || {
        let wanted = wanted(index.as_deref(), &typed, inactive).ok()?;
        Some((vendors.vendors().ok()?, wanted))
    });
    let Ok(Some((lines, wanted))) = read.await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let found = shown(&lines, &wanted, inactive);
    let last = found.len().div_ceil(ROWS_PER_PAGE).max(1);
    // A page past the end shows the last one.
    let page = params.pagina.trim().parse().unwrap_or(1).clamp(1, last);
    let rows: Vec<VendorRow> = found
        .iter()
        .skip((page - 1) * ROWS_PER_PAGE)
        .take(ROWS_PER_PAGE)
        .map(|line| VendorRow {
            href: page_of(line.id),
            name: line.name.clone(),
            active: line.active,
            contacts: t.get_numbers(
                "vendors-contact-count",
                &[("count", u64::from(line.contacts))],
            ),
            other_names: if line.other_names.is_empty() {
                String::new()
            } else {
                t.get_with("vendors-other-names", "names", &line.other_names.join(", "))
            },
            invoices: invoices.as_ref().map(|counts| {
                crate::invoices::count_text(t, counts.get(&line.id).copied().unwrap_or(0))
            }),
        })
        .collect();
    let total = lines.iter().filter(|line| inactive || line.active).count();
    let count = t.get_numbers(
        "vendors-count",
        &[
            ("shown", u64::try_from(found.len()).unwrap_or(u64::MAX)),
            ("total", u64::try_from(total).unwrap_or(u64::MAX)),
        ],
    );
    let notices = params
        .apagado
        .map(|name| vec![ok(t.get_with("vendors-deleted", "name", &name))])
        .unwrap_or_default();
    render(&StaffVendors {
        t,
        notices,
        range: range(t, page, rows.len(), found.len()),
        previous_url: (page > 1).then(|| address(&filter, inactive, page - 1)),
        next_url: (page < last).then(|| address(&filter, inactive, page + 1)),
        rows,
        filter,
        inactive,
        none: lines.is_empty(),
        count,
        invoices: invoices.is_some(),
    })
}

/// The form as posted: its plain fields and the contact cards by number.
#[derive(Debug, Default)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    name: String,
    active: bool,
    notes: String,
    cards: BTreeMap<usize, ContactCard>,
    purchasing: PostedPurchasing,
}

impl Posted {
    /// Reads the pairs of the form; `None` for a form no page sends.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut posted = Self::default();
        for (key, value) in pairs {
            match key.as_str() {
                "csrf" => posted.csrf = value,
                "row_version" => posted.row_version = Some(value.parse().ok()?),
                "name" => posted.name = value,
                "active" => posted.active = true,
                "notes" => posted.notes = value,
                _ => {
                    match posted.purchasing.take(&key, value.clone()) {
                        Taken::Kept => continue,
                        Taken::Malformed => return None,
                        Taken::NotMine => {}
                    }
                    let Some((number, field)) = key
                        .strip_prefix("contact-")
                        .and_then(|rest| rest.split_once('-'))
                    else {
                        continue;
                    };
                    let number: usize = number.parse().ok()?;
                    if number == 0 || number > MAX_CARD_NUMBER {
                        return None;
                    }
                    let card = posted.cards.entry(number).or_default();
                    match field {
                        "name" => card.name = value,
                        "position" => card.position = value,
                        "phone" => card.phone = value,
                        "other_phone" => card.other_phone = value,
                        "email" => card.email = value,
                        "notes" => card.notes = value,
                        "serial_claims" => card.serial_claims = true,
                        "serials_primary" => card.serials_primary = true,
                        "fax" => card.fax = value,
                        "orders" => card.orders = true,
                        "acquisitions_claims" => card.acquisitions_claims = true,
                        "acquisitions_primary" => card.acquisitions_primary = true,
                        _ => {}
                    }
                }
            }
        }
        Some(posted)
    }

    /// The cards in their order, numbered again from 1.
    fn cards(&self) -> Vec<ContactCard> {
        self.cards
            .values()
            .enumerate()
            .map(|(index, card)| ContactCard {
                number: index + 1,
                error: None,
                ..card.clone()
            })
            .collect()
    }

    /// The vendor the form describes; contact rows are counted as the cards are shown.
    ///
    /// # Errors
    /// A number the form could not read; `Ok(None)` for a form no page sends.
    fn vendor(&self, t: &I18n) -> Result<Option<Vendor>, FormProblem> {
        let Some(purchasing) = self.purchasing.purchasing(decimal_mark(t))? else {
            return Ok(None);
        };
        Ok(Some(Vendor {
            name: self.name.clone(),
            active: self.active,
            notes: self.notes.clone(),
            contacts: self
                .cards
                .values()
                .map(|card| Contact {
                    name: card.name.clone(),
                    position: card.position.clone(),
                    phone: card.phone.clone(),
                    other_phone: card.other_phone.clone(),
                    email: card.email.clone(),
                    notes: card.notes.clone(),
                    serial_claims: card.serial_claims,
                    serials_primary: card.serials_primary,
                    fax: card.fax.clone(),
                    orders: card.orders,
                    acquisitions_claims: card.acquisitions_claims,
                    acquisitions_primary: card.acquisitions_primary,
                })
                .collect(),
            purchasing,
        }))
    }

    /// The form showing what was posted, ending with an empty card and an empty other
    /// name; `stored` is the vendor as saved, if any.
    fn form(&self, action: String, choices: &Choices, stored: Option<&Purchasing>) -> VendorForm {
        VendorForm {
            action,
            name: self.name.clone(),
            active: self.active,
            notes: self.notes.clone(),
            contacts: with_empty_card(self.cards()),
            purchasing: self
                .purchasing
                .fields(&choices.currencies, &choices.methods, stored),
            row_version: self.row_version,
        }
    }
}

/// What the vendor's form offers: the currency registry and the payment methods list
/// (items 15 and 18).
#[derive(Debug, Default)]
struct Choices {
    currencies: Vec<Currency>,
    methods: Vec<PaymentMethod>,
}

/// Reads what the form offers; a list that cannot be read is offered empty, since the
/// vendor's own values stay on the form anyway.
async fn choices(state: &AppState, vendors: Arc<dyn Vendors>) -> Choices {
    let currencies = state.currencies.clone();
    let read = tokio::task::spawn_blocking(move || {
        let currencies = currencies
            .and_then(|currencies| currencies.currencies().ok())
            .unwrap_or_default();
        let methods = vendors.payment_methods().unwrap_or_default();
        Choices {
            currencies,
            methods,
        }
    });
    // A failed read offers nothing more than the vendor already names.
    read.await.unwrap_or_default()
}

/// `cards` followed by one empty card, unless the last one is empty already, so the form
/// works without scripts (item 10).
fn with_empty_card(mut cards: Vec<ContactCard>) -> Vec<ContactCard> {
    let last_empty = cards.last().is_some_and(|card| {
        [
            &card.name,
            &card.position,
            &card.phone,
            &card.other_phone,
            &card.email,
            &card.notes,
        ]
        .iter()
        .all(|text| text.trim().is_empty())
            && card.fax.trim().is_empty()
            && !card.serial_claims
            && !card.serials_primary
            && !card.orders
            && !card.acquisitions_claims
            && !card.acquisitions_primary
    });
    if !last_empty {
        cards.push(ContactCard {
            number: cards.len() + 1,
            ..ContactCard::default()
        });
    }
    cards
}

/// The form of a stored vendor.
fn stored_form(t: &I18n, stored: &StoredVendor, choices: &Choices) -> VendorForm {
    let cards = stored
        .vendor
        .contacts
        .iter()
        .enumerate()
        .map(|(index, contact)| ContactCard {
            number: index + 1,
            name: contact.name.clone(),
            position: contact.position.clone(),
            phone: contact.phone.clone(),
            other_phone: contact.other_phone.clone(),
            email: contact.email.clone(),
            notes: contact.notes.clone(),
            serial_claims: contact.serial_claims,
            serials_primary: contact.serials_primary,
            fax: contact.fax.clone(),
            orders: contact.orders,
            acquisitions_claims: contact.acquisitions_claims,
            acquisitions_primary: contact.acquisitions_primary,
            error: None,
        })
        .collect();
    let purchasing = &stored.vendor.purchasing;
    VendorForm {
        action: page_of(stored.id),
        name: stored.vendor.name.clone(),
        active: stored.vendor.active,
        notes: stored.vendor.notes.clone(),
        contacts: with_empty_card(cards),
        purchasing: PostedPurchasing::of(t, purchasing).fields(
            &choices.currencies,
            &choices.methods,
            Some(purchasing),
        ),
        row_version: Some(stored.row_version),
    }
}

/// What the page of a stored vendor shows beside the form: how many subscriptions name it
/// (item 12) and its contracts (item 23).
#[derive(Debug, Default)]
struct Beside {
    subscriptions: Option<VendorSubscriptions>,
    contracts: Option<VendorContracts>,
    /// Where the vendor's baskets are, for staff who work with baskets
    /// (docs/specs/acquisitions/orders.md, item 24).
    baskets: Option<String>,
    /// The vendor's invoices, for staff who see them (receiving.md, item 9).
    invoices: Option<VendorSubscriptions>,
    /// Where the vendor's shipments are received, for staff with `receive`
    /// (receiving.md, item 19).
    shipments: Option<String>,
}

/// The page around `form`.
fn vendor_page(
    t: &I18n,
    session: &ActiveSession,
    heading: String,
    notices: Vec<Notice>,
    form: VendorForm,
    beside: Beside,
) -> Response {
    let refusal = notices.iter().any(|notice| notice.refused);
    let delete = form
        .row_version
        .is_some()
        .then(|| format!("{}/apagar", form.action));
    let mut response = render(&StaffVendor {
        t,
        csrf: &session.csrf,
        heading,
        notices,
        form,
        delete,
        subscriptions: beside.subscriptions,
        blank: ContactCard::default(),
        blank_other_name: OtherNameRow::default(),
        contracts: beside.contracts,
        baskets: beside.baskets,
        invoices: beside.invoices,
        shipments: beside.shipments,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Reads one vendor; the answer that ends the request when it is unknown or storage fails.
pub(crate) async fn read(
    vendors: Arc<dyn Vendors>,
    id: VendorId,
) -> Result<StoredVendor, Box<Response>> {
    match tokio::task::spawn_blocking(move || vendors.vendor(id)).await {
        Ok(Ok(Some(stored))) => Ok(stored),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `GET /equipe/aquisicao/fornecedores/novo` (item 10).
pub(crate) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let offered = choices(&state, vendors).await;
    let t = &state.inner.i18n;
    let form = VendorForm {
        action: format!("{LIST}/novo"),
        active: true,
        contacts: with_empty_card(Vec::new()),
        purchasing: PostedPurchasing::of(t, &Purchasing::new_vendor()).fields(
            &offered.currencies,
            &offered.methods,
            None,
        ),
        ..VendorForm::default()
    };
    vendor_page(
        t,
        &session,
        t.get("vendors-new"),
        Vec::new(),
        form,
        Beside::default(),
    )
}

/// Query string of a vendor's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    salvo: Option<String>,
}

/// `GET /equipe/aquisicao/fornecedores/{id}` (item 10).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match read(Arc::clone(&vendors), VendorId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let offered = choices(&state, Arc::clone(&vendors)).await;
    let beside = Beside {
        subscriptions: subscriptions_of(&state, &session, stored.id).await,
        contracts: crate::vendor_contracts::beside_vendor(&state, &session, vendors, stored.id)
            .await,
        baskets: crate::baskets::keeps_baskets(&state, &session)
            .then(|| format!("{}/cestas", page_of(stored.id))),
        invoices: crate::invoices::beside_vendor(&state, &session, stored.id).await,
        shipments: session
            .identity
            .can(Permission::ReceiveOrders)
            .then(|| crate::shipments::shipments_of(stored.id)),
    };
    let t = &state.inner.i18n;
    let notices = params
        .salvo
        .map(|_| vec![ok(t.get("vendors-saved"))])
        .unwrap_or_default();
    vendor_page(
        t,
        &session,
        stored.vendor.name.clone(),
        notices,
        stored_form(t, &stored, &offered),
        beside,
    )
}

/// How many subscriptions name vendor `id`, with the list they are in, for staff who see
/// subscriptions (item 12); none when they do not, or the index cannot answer.
async fn subscriptions_of(
    state: &AppState,
    session: &ActiveSession,
    id: VendorId,
) -> Option<VendorSubscriptions> {
    if !sees_subscriptions(state, session) {
        return None;
    }
    let index = state.subscription_index.clone()?;
    let today = today(state);
    let counted = tokio::task::spawn_blocking(move || {
        let asked = SubscriptionQuery {
            words: "",
            branch: None,
            vendor: Some(id),
            state: None,
            ending: None,
            today,
        };
        index.search(&asked, 0, 0).map(|found| found.total)
    });
    let count = counted.await.ok()?.ok()?;
    Some(VendorSubscriptions {
        text: state.inner.i18n.get_numbers(
            "vendor-subscriptions",
            &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
        ),
        url: (count > 0).then(|| {
            format!(
                "/equipe/periodicos/assinaturas?situacao=all&fornecedor={}",
                id.0
            )
        }),
    })
}

/// What on the form a refusal names, to mark it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Nothing in particular.
    Nothing,
    /// The contact card of this position.
    Contact(usize),
    /// The other-name row of this position.
    OtherName(usize),
    /// The field of this name.
    Field(&'static str),
}

/// The refusal in words, and what on the form it names.
fn refusal_text(t: &I18n, refusal: VendorChangeRefusal) -> (String, Mark) {
    let reason = t.get(refusal.message_key());
    match refusal {
        VendorChangeRefusal::Invalid(VendorRefusal::Contact { row, .. }) => (
            t.get_texts(
                "vendor-error-in-contact",
                &[("number", &row.to_string()), ("reason", &reason)],
            ),
            Mark::Contact(row),
        ),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::OtherName {
            row,
            ..
        })) => (
            t.get_texts(
                "vendor-error-in-other-name",
                &[("number", &row.to_string()), ("reason", &reason)],
            ),
            Mark::OtherName(row),
        ),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::TooLong(
            field,
        ))) => (
            t.get_texts(
                "vendor-error-in-field",
                &[("field", &t.get(field_label(field))), ("reason", &reason)],
            ),
            Mark::Field(field.as_str()),
        ),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(
            PurchasingRefusal::DeliveryTooLong,
        )) => (reason, Mark::Field("delivery_days")),
        VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(
            PurchasingRefusal::TooManyPaymentMethods,
        ))
        | VendorChangeRefusal::UnlistedPaymentMethod => (reason, Mark::Field("payment_method")),
        VendorChangeRefusal::UnknownCurrency(code)
        | VendorChangeRefusal::ArchivedCurrency(code) => (
            t.get_texts(refusal.message_key(), &[("code", code.as_str())]),
            Mark::Nothing,
        ),
        VendorChangeRefusal::InUse { subscriptions } => (
            t.get_numbers(
                "vendor-error-in-use",
                &[("count", u64::try_from(subscriptions).unwrap_or(u64::MAX))],
            ),
            Mark::Nothing,
        ),
        VendorChangeRefusal::HasBaskets { baskets } => (
            t.get_numbers(
                "vendor-error-has-baskets",
                &[("count", u64::try_from(baskets).unwrap_or(u64::MAX))],
            ),
            Mark::Nothing,
        ),
        VendorChangeRefusal::HasInvoices { invoices } => (
            t.get_numbers(
                "vendor-error-has-invoices",
                &[("count", u64::try_from(invoices).unwrap_or(u64::MAX))],
            ),
            Mark::Nothing,
        ),
        VendorChangeRefusal::HasEdi { count } => (
            t.get_numbers("vendor-error-has-edi", &[("count", count)]),
            Mark::Nothing,
        ),
        VendorChangeRefusal::HasOnline { count } => (
            t.get_numbers("vendor-error-has-online", &[("count", count)]),
            Mark::Nothing,
        ),
        _ => (reason, Mark::Nothing),
    }
}

/// Marks on `form` what `mark` names, with `reason` beside a card or row.
fn mark_form(form: &mut VendorForm, mark: Mark, reason: String) {
    match mark {
        Mark::Nothing => {}
        Mark::Contact(row) => {
            if let Some(card) = row.checked_sub(1).and_then(|at| form.contacts.get_mut(at)) {
                card.error = Some(reason);
            }
        }
        Mark::OtherName(row) => {
            let rows = &mut form.purchasing.other_names;
            if let Some(shown) = row.checked_sub(1).and_then(|at| rows.get_mut(at)) {
                shown.error = Some(reason);
            }
        }
        Mark::Field(field) => field.clone_into(&mut form.purchasing.refused_field),
    }
}

/// Where a posted form goes and what it shows: its action, heading, and the vendor as
/// saved, if any.
struct Target {
    action: String,
    heading: String,
    stored: Option<Purchasing>,
}

/// The form again with what was posted, saying `text` and marking `mark`.
async fn refused_form(
    state: &AppState,
    session: &ActiveSession,
    vendors: Arc<dyn Vendors>,
    posted: &Posted,
    target: Target,
    (text, mark, reason): (String, Mark, String),
) -> Response {
    let offered = choices(state, vendors).await;
    let t = &state.inner.i18n;
    let mut form = posted.form(target.action, &offered, target.stored.as_ref());
    mark_form(&mut form, mark, reason);
    vendor_page(
        t,
        session,
        target.heading,
        vec![refused(text)],
        form,
        Beside::default(),
    )
}

/// Sends the vendor the form describes, made by `command`; on a refusal, shows the form
/// again with what was posted.
async fn submit(
    state: &AppState,
    session: &ActiveSession,
    vendors: Arc<dyn Vendors>,
    posted: &Posted,
    command: impl FnOnce(Vendor) -> VendorCommand,
    target: Target,
) -> Response {
    let t = &state.inner.i18n;
    let vendor = match posted.vendor(t) {
        Ok(Some(vendor)) => vendor,
        Ok(None) => return StatusCode::BAD_REQUEST.into_response(),
        Err(problem) => {
            let reason = t.get(problem.message_key());
            let shown = (reason.clone(), Mark::Field(problem.field()), reason);
            return refused_form(state, session, vendors, posted, target, shown).await;
        }
    };
    let command = command(vendor);
    let actor = session.identity.id;
    let writer = Arc::clone(&vendors);
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    match done {
        Ok(Ok(VendorOutput::Saved { id, .. })) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Err(VendorsError::Refused(refusal))) => {
            let (text, mark) = refusal_text(t, refusal);
            let shown = (text, mark, t.get(refusal.message_key()));
            refused_form(state, session, vendors, posted, target, shown).await
        }
        // A save never answers "deleted"; any other answer means storage failed.
        Ok(
            Ok(
                VendorOutput::Deleted(_)
                | VendorOutput::Switched { .. }
                | VendorOutput::ItemSourcesNamed(_)
                | VendorOutput::PaymentMethodChanged
                | VendorOutput::ContractSaved(_)
                | VendorOutput::ContractDeleted(_),
            )
            | Err(_),
        )
        | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// `POST /equipe/aquisicao/fornecedores/novo` (item 10).
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(posted) = Posted::read(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let target = Target {
        action: format!("{LIST}/novo"),
        heading: state.inner.i18n.get("vendors-new"),
        stored: None,
    };
    submit(
        &state,
        &session,
        vendors,
        &posted,
        VendorCommand::Add,
        target,
    )
    .await
}

/// `POST /equipe/aquisicao/fornecedores/{id}` (items 5 and 10).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(posted) = Posted::read(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = VendorId(id);
    let stored = match read(Arc::clone(&vendors), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let target = Target {
        action: page_of(id),
        heading: stored.vendor.name,
        stored: Some(stored.vendor.purchasing),
    };
    submit(
        &state,
        &session,
        vendors,
        &posted,
        |vendor| VendorCommand::Edit {
            id,
            row_version,
            vendor,
        },
        target,
    )
    .await
}

/// The delete form (item 10).
#[derive(Deserialize)]
pub(crate) struct DeleteForm {
    csrf: String,
    row_version: i64,
}

/// `POST /equipe/aquisicao/fornecedores/{id}/apagar` (items 7 and 10).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = VendorId(id);
    let stored = match read(Arc::clone(&vendors), id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&vendors);
    let command = VendorCommand::Delete {
        id,
        row_version: form.row_version,
    };
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let t = &state.inner.i18n;
    match done {
        Ok(Ok(VendorOutput::Deleted(_))) => {
            let query = serde_urlencoded::to_string([("apagado", stored.vendor.name.as_str())])
                .unwrap_or_default();
            Redirect::to(&format!("{LIST}?{query}")).into_response()
        }
        Ok(Err(VendorsError::Refused(refusal))) => {
            let (text, _) = refusal_text(t, refusal);
            let offered = choices(&state, vendors).await;
            vendor_page(
                t,
                &session,
                stored.vendor.name.clone(),
                vec![refused(text)],
                stored_form(t, &stored, &offered),
                // The refusal already says how many subscriptions name it.
                Beside::default(),
            )
        }
        // A delete never answers "saved"; any other answer means storage failed.
        Ok(
            Ok(
                VendorOutput::Saved { .. }
                | VendorOutput::Switched { .. }
                | VendorOutput::ItemSourcesNamed(_)
                | VendorOutput::PaymentMethodChanged
                | VendorOutput::ContractSaved(_)
                | VendorOutput::ContractDeleted(_),
            )
            | Err(_),
        )
        | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn cards_are_read_by_number_and_numbered_again() {
        let posted = Posted::read(pairs(&[
            ("csrf", "x"),
            ("name", "Agência"),
            ("active", "1"),
            ("contact-7-name", "Bia"),
            ("contact-2-name", "Ana"),
            ("contact-2-email", "ana@example.org"),
            ("contact-2-serial_claims", "1"),
            ("contact-9-name", ""),
        ]))
        .unwrap();
        let cards = posted.cards();
        let names: Vec<_> = cards
            .iter()
            .map(|card| (card.number, card.name.as_str()))
            .collect();
        assert_eq!(names, [(1, "Ana"), (2, "Bia"), (3, "")]);
        assert!(cards[0].serial_claims);
        let t = I18n::english().unwrap();
        let vendor = posted.vendor(&t).unwrap().unwrap();
        assert!(vendor.active);
        assert_eq!(vendor.contacts.len(), 3);
        // The last card is empty, so the form adds no other.
        let form = posted.form(String::new(), &Choices::default(), None);
        assert_eq!(form.contacts.len(), 3);
        assert_eq!(form.purchasing.other_names.len(), 1, "one empty other name");
    }

    #[test]
    fn the_new_refusals_name_the_row_and_the_currency() {
        let t = I18n::english().unwrap();
        let (text, row) = refusal_text(
            &t,
            VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::OtherName {
                row: 2,
                problem: elzevir_domain::acquisitions::purchasing::OtherNameProblem::Twice,
            })),
        );
        assert!(text.starts_with("Other name 2: "), "{text}");
        assert_eq!(row, Mark::OtherName(2));
        let (text, mark) = refusal_text(
            &t,
            VendorChangeRefusal::Invalid(VendorRefusal::Purchasing(PurchasingRefusal::TooLong(
                elzevir_domain::acquisitions::purchasing::PurchasingField::Website,
            ))),
        );
        assert!(text.starts_with("Website: "), "{text}");
        assert_eq!(mark, Mark::Field("website"));
        let code = elzevir_domain::acquisitions::currency::CurrencyCode::parse("USD").unwrap();
        let (text, _) = refusal_text(&t, VendorChangeRefusal::ArchivedCurrency(code));
        assert!(text.contains("USD"), "{text}");
    }

    #[test]
    fn forms_no_page_sends_are_refused() {
        assert!(Posted::read(pairs(&[("contact-0-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("contact-201-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("contact-x-name", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("row_version", "um")])).is_none());
        assert!(Posted::read(pairs(&[("contact-200-name", "Ana"), ("outro", "?")])).is_some());
        assert!(Posted::read(pairs(&[("other-0", "Ana")])).is_none());
        assert!(Posted::read(pairs(&[("other-2", "Ana"), ("contact-1-fax", "1")])).is_some());
    }

    #[test]
    fn the_filter_ignores_case_and_accents_and_hides_inactive_vendors() {
        let line = |id: i64, name: &str, active: bool| VendorLine {
            id: VendorId(id),
            name: name.to_owned(),
            active,
            contacts: 0,
            other_names: Vec::new(),
        };
        let lines = [
            line(1, "Agência Periódicos Sul", true),
            VendorLine {
                other_names: vec!["Distribuidora Ação".to_owned()],
                ..line(2, "Editora Norte", true)
            },
            line(3, "Agencia Antiga", false),
        ];
        let ids = |text: &str, inactive: bool| {
            let wanted = wanted(None, text, inactive).unwrap();
            shown(&lines, &wanted, inactive)
                .iter()
                .map(|line| line.id.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("agencia", false), [1]);
        assert_eq!(ids("AGÊNCIA", true), [1, 3]);
        assert_eq!(ids("", false), [1, 2]);
        assert_eq!(ids("acao", false), [2]);
        // Found by the index: its ids, kept in the list's order.
        let found = Wanted::Found(BTreeSet::from([VendorId(3), VendorId(1)]));
        let order: Vec<i64> = shown(&lines, &found, true).iter().map(|l| l.id.0).collect();
        assert_eq!(order, [1, 3]);
    }
}
