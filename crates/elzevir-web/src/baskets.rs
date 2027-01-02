// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of baskets of orders (docs/specs/acquisitions/orders.md, items 1, 4 and 24):
//! the vendors to order from, a vendor's baskets, a new basket, and one basket with its
//! header and users. Staff with the permission `orders` or `all_orders` see them; the
//! writer decides who may change a basket (item 4), and the page offers its forms only to
//! them.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::baskets::{
    BasketChangeRefusal, BasketCommand, BasketHeader, BasketId, BasketOutput, Baskets,
    BasketsError, StoredBasket,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::vendors::{ContractId, StoredContract, StoredVendor, VendorId, Vendors};
use elzevir_domain::acquisitions::basket::{
    BasketDraft, BasketPeople, BasketRefusal, ItemsMade, MAX_BASKET_NAME, OrderManager, may_manage,
};
use elzevir_domain::acquisitions::currency::CurrencyState;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BasketChoice, BasketClosing, BasketDeleting, BasketFact, BasketForm, BasketRow,
    BasketTotalsView, BasketUsersForm, I18n, Notice, OrderLineRow, OrderSheetChoice,
    OrderVendorRow, PurchaseFilesLink, StaffBasket, StaffOrderVendors, StaffVendorBaskets,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::order_line_pages::{line_rows, new_line_of, totals_view};
use crate::patrons::shown;
use crate::security::{sending, tokens_match};
use crate::serials::patterns::today;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::vendors::page_of;
use crate::{AppState, render};

/// The page that starts ordering.
const HOME: &str = "/equipe/aquisicao/cestas";

/// Most fields a basket form may post: its fields and one box per staff account.
const MAX_FIELDS: usize = 2_000;

/// Where vendor `id`'s baskets are.
pub(crate) fn baskets_of(id: VendorId) -> String {
    format!("{}/cestas", page_of(id))
}

/// Where basket `id`'s page is.
pub(crate) fn basket_page(id: BasketId) -> String {
    format!("{HOME}/{}", id.0)
}

/// Whether the operator works with baskets: `orders` or `all_orders` (item 4).
pub(crate) fn orders(session: &ActiveSession) -> bool {
    session.identity.can(Permission::Orders) || session.identity.can(Permission::AllOrders)
}

/// Whether the drawer offers the baskets.
pub(crate) fn keeps_baskets(state: &AppState, session: &ActiveSession) -> bool {
    state.baskets.is_some() && state.vendors.is_some() && orders(session)
}

/// What a basket page reads through.
pub(crate) struct Opened {
    pub(crate) session: ActiveSession,
    pub(crate) baskets: Arc<dyn Baskets>,
    pub(crate) vendors: Arc<dyn Vendors>,
}

/// The signed-in operator who works with baskets and the stores; or the answer that ends
/// the request.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(baskets), Some(vendors)) = (state.baskets.clone(), state.vendors.clone()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !orders(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(Opened {
        session,
        baskets,
        vendors,
    })
}

pub(crate) fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// Runs a read off the async thread; the answer that ends the request when it fails.
pub(crate) async fn blocking<T: Send + 'static, E: Send + 'static>(
    read: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, Box<Response>> {
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) | Err(_) => Err(Box::new(unavailable())),
    }
}

/// `GET /equipe/aquisicao/cestas` (item 24): every vendor, active ones first, with how
/// many open and closed baskets it has.
pub(crate) async fn home(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (baskets, vendors) = (opened.baskets, opened.vendors);
    let read = blocking(move || {
        let counts = baskets.counts().map_err(|_| ())?;
        let lines = vendors.vendors().map_err(|_| ())?;
        Ok::<_, ()>((counts, lines))
    })
    .await;
    let (counts, mut lines) = match read {
        Ok(read) => read,
        Err(response) => return *response,
    };
    // Active vendors first; the list is already by name.
    lines.sort_by_key(|line| !line.active);
    let t = &state.inner.i18n;
    let rows = lines
        .into_iter()
        .map(|line| {
            let count = counts.get(&line.id).copied().unwrap_or_default();
            OrderVendorRow {
                href: baskets_of(line.id),
                name: line.name,
                active: line.active,
                baskets: t.get_numbers(
                    "baskets-count",
                    &[("open", count.open), ("closed", count.closed)],
                ),
            }
        })
        .collect();
    render(&StaffOrderVendors { t, rows })
}

/// Reads vendor `id`; the answer that ends the request when it is unknown or storage
/// fails.
pub(crate) async fn vendor_of(
    vendors: &Arc<dyn Vendors>,
    id: VendorId,
) -> Result<StoredVendor, Box<Response>> {
    crate::vendors::read(Arc::clone(vendors), id).await
}

/// `GET /equipe/aquisicao/fornecedores/{id}/cestas` (item 24): the vendor's baskets,
/// newest first.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    vendor_baskets(&state, &opened, VendorId(id), Vec::new()).await
}

/// The page of vendor `vendor`'s baskets, with `notices`.
pub(crate) async fn vendor_baskets(
    state: &AppState,
    opened: &Opened,
    vendor: VendorId,
    notices: Vec<Notice>,
) -> Response {
    let stored = match vendor_of(&opened.vendors, vendor).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let baskets = Arc::clone(&opened.baskets);
    let lines = match blocking(move || baskets.baskets(vendor)).await {
        Ok(lines) => lines,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rows = lines
        .into_iter()
        .map(|line| BasketRow {
            href: basket_page(line.id),
            name: line.name,
            created: shown(t, line.created_on),
            state: match line.closed_on {
                Some(day) => t.get_with("basket-state-closed", "day", &shown(t, day)),
                None if line.standing => t.get("basket-state-standing"),
                None => t.get("basket-state-open"),
            },
            closed: line.closed_on.is_some(),
        })
        .collect();
    render(&StaffVendorBaskets {
        t,
        heading: t.get_with("baskets-of", "vendor", &stored.vendor.name),
        vendor_page: opened
            .session
            .identity
            .can(Permission::Vendors)
            .then(|| page_of(vendor)),
        new_basket: stored
            .vendor
            .active
            .then(|| format!("{}/nova", baskets_of(vendor))),
        groups_page: crate::basket_groups::keeps_groups(state, &opened.session)
            .then(|| crate::basket_groups::groups_of(vendor)),
        notices,
        rows,
    })
}

/// The branches, the vendor's contracts and the staff accounts a form offers.
struct Offered {
    branches: Vec<(BranchId, String)>,
    contracts: Vec<StoredContract>,
    /// Active accounts with `orders` or `all_orders`, and the basket's users, by login.
    staff: Vec<(StaffId, String)>,
    /// Every account by number, to name a basket's creator.
    logins: Vec<(StaffId, String)>,
}

/// Reads what a form of vendor `vendor`'s basket offers; `users` stay offered even when
/// their account no longer is.
async fn offered(
    state: &AppState,
    vendors: &Arc<dyn Vendors>,
    vendor: VendorId,
    users: &[StaffId],
) -> Result<Offered, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let profiles = state.staff_profiles.clone();
    let vendors = Arc::clone(vendors);
    let read = blocking(move || {
        let branches = catalog.codes().map_err(|_| ())?.branches;
        let contracts = vendors.contracts(vendor).map_err(|_| ())?;
        // Without the staff directory the form offers nobody to name.
        let members = match profiles {
            Some(profiles) => profiles.members().map_err(|_| ())?,
            None => Vec::new(),
        };
        Ok::<_, ()>((branches, contracts, members))
    })
    .await?;
    let (branches, contracts, mut members) = read;
    members.sort_by(|left, right| left.login.cmp(&right.login));
    let staff = members
        .iter()
        .filter(|member| {
            users.contains(&member.id)
                || (member.active
                    && (member.permissions.contains(&Permission::Orders)
                        || member.permissions.contains(&Permission::AllOrders)))
        })
        .map(|member| (member.id, member.login.clone()))
        .collect();
    Ok(Offered {
        branches: branches
            .into_iter()
            .map(|branch| (branch.id, branch.name))
            .collect(),
        contracts,
        staff,
        logins: members
            .into_iter()
            .map(|member| (member.id, member.login))
            .collect(),
    })
}

/// The basket form as posted, field by field.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Posted {
    csrf: String,
    row_version: Option<i64>,
    /// The name of this sending of a new basket's form (item 29).
    send: String,
    name: String,
    note: String,
    vendor_note: String,
    billing_branch: String,
    delivery_branch: String,
    managing_branch: String,
    standing: bool,
    items_made: String,
    contract: String,
    users: Vec<String>,
    /// Whether closing puts the basket in a new group (item 9).
    group: bool,
}

impl Posted {
    /// The fields as posted; `None` for too many fields.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        if pairs.len() > MAX_FIELDS {
            return None;
        }
        let mut posted = Self::default();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => posted.csrf = value,
                "row_version" => posted.row_version = value.parse().ok(),
                "send" => posted.send = value,
                "name" => posted.name = value,
                "note" => posted.note = value,
                "vendor_note" => posted.vendor_note = value,
                "billing_branch" => posted.billing_branch = value,
                "delivery_branch" => posted.delivery_branch = value,
                "managing_branch" => posted.managing_branch = value,
                "standing" => posted.standing = true,
                "items_made" => posted.items_made = value,
                "contract" => posted.contract = value,
                "users" => posted.users.push(value),
                "grupo" => posted.group = true,
                _ => {}
            }
        }
        Some(posted)
    }

    /// The header typed; a choice that cannot be read counts as none.
    fn header(&self) -> BasketHeader {
        let id = |text: &str| text.trim().parse::<i64>().ok();
        BasketHeader {
            basket: BasketDraft {
                name: self.name.clone(),
                note: self.note.clone(),
                vendor_note: self.vendor_note.clone(),
                billing_branch: id(&self.billing_branch).map(BranchId),
                delivery_branch: id(&self.delivery_branch).map(BranchId),
                managing_branch: id(&self.managing_branch).map(BranchId),
                standing: self.standing,
                items_made: ItemsMade::from_name(&self.items_made),
            },
            contract: id(&self.contract).map(ContractId),
        }
    }

    /// The users ticked, each once; `None` when one cannot be read.
    fn users(&self) -> Option<Vec<StaffId>> {
        let mut seen = BTreeSet::new();
        self.users
            .iter()
            .map(|text| text.trim().parse::<i64>().ok().map(StaffId))
            .filter(|user| user.is_none_or(|user| seen.insert(user)))
            .collect()
    }

    /// The fields of a stored header, as the form shows them.
    fn of(header: &BasketHeader, row_version: Option<i64>) -> Self {
        let id = |id: Option<i64>| id.map(|id| id.to_string()).unwrap_or_default();
        let basket = &header.basket;
        Self {
            row_version,
            name: basket.name.clone(),
            note: basket.note.clone(),
            vendor_note: basket.vendor_note.clone(),
            billing_branch: id(basket.billing_branch.map(|branch| branch.0)),
            delivery_branch: id(basket.delivery_branch.map(|branch| branch.0)),
            managing_branch: id(basket.managing_branch.map(|branch| branch.0)),
            standing: basket.standing,
            items_made: basket
                .items_made
                .map(|made| made.as_str().to_owned())
                .unwrap_or_default(),
            contract: id(header.contract.map(|contract| contract.0)),
            ..Self::default()
        }
    }
}

/// A select's choices: "none" first, then `values`, `chosen` selected.
fn choices(
    none: String,
    values: impl Iterator<Item = (String, String)>,
    chosen: &str,
) -> Vec<BasketChoice> {
    let mut list = vec![BasketChoice {
        value: String::new(),
        label: none,
        selected: chosen.is_empty(),
    }];
    list.extend(values.map(|(value, label)| BasketChoice {
        selected: value == chosen,
        value,
        label,
    }));
    list
}

/// The header form with `posted`'s values: the contracts in force on `today`, and the one
/// the basket names (item 1).
fn form(
    t: &I18n,
    action: String,
    posted: &Posted,
    offered: &Offered,
    named: Option<ContractId>,
    today: Date,
    library: ItemsMade,
) -> BasketForm {
    let branches = |chosen: &str| {
        choices(
            t.get("basket-no-branch"),
            offered
                .branches
                .iter()
                .map(|(id, name)| (id.0.to_string(), name.clone())),
            chosen,
        )
    };
    let contracts = offered
        .contracts
        .iter()
        .filter(|stored| Some(stored.id) == named || !stored.contract.ended(today))
        .map(|stored| (stored.id.0.to_string(), stored.contract.name.clone()));
    BasketForm {
        action,
        row_version: posted.row_version,
        send: match posted.row_version {
            Some(_) => String::new(),
            None => sending(&posted.send),
        },
        name: posted.name.clone(),
        note: posted.note.clone(),
        vendor_note: posted.vendor_note.clone(),
        billing_branches: branches(&posted.billing_branch),
        delivery_branches: branches(&posted.delivery_branch),
        managing_branches: branches(&posted.managing_branch),
        standing: posted.standing,
        items_made: choices(
            t.get_with(
                "basket-items-made-default",
                "moment",
                &t.get(&format!("basket-items-made-{}", library.as_str())),
            ),
            ItemsMade::ALL.into_iter().map(|made| {
                (
                    made.as_str().to_owned(),
                    t.get(&format!("basket-items-made-{}", made.as_str())),
                )
            }),
            &posted.items_made,
        ),
        contracts: choices(t.get("basket-no-contract"), contracts, &posted.contract),
        refused_field: String::new(),
    }
}

/// The field a refusal names.
const fn refused_field(refusal: BasketChangeRefusal) -> &'static str {
    match refusal {
        BasketChangeRefusal::Invalid(BasketRefusal::NameMissing | BasketRefusal::NameTooLong) => {
            "name"
        }
        BasketChangeRefusal::Invalid(BasketRefusal::NoteTooLong) => "note",
        BasketChangeRefusal::Invalid(BasketRefusal::VendorNoteTooLong) => "vendor_note",
        BasketChangeRefusal::UnknownContract(_) | BasketChangeRefusal::ContractEnded => "contract",
        _ => "",
    }
}

/// The name a new basket starts with: the vendor's name, cut to fit, and the day (item 1).
fn default_name(t: &I18n, vendor: &str, today: Date) -> String {
    let day = shown(t, today);
    let room = MAX_BASKET_NAME.saturating_sub(day.chars().count() + 1);
    let vendor: String = vendor.trim().chars().take(room).collect();
    let name = t.get_texts(
        "basket-default-name",
        &[("vendor", vendor.trim_end()), ("day", day.as_str())],
    );
    // Fluent may wrap the values in isolation marks, which the name does not keep.
    name.chars()
        .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
        .collect()
}

/// What a page of one basket shows.
struct Page {
    heading: String,
    vendor: StoredVendor,
    notices: Vec<Notice>,
    facts: Vec<BasketFact>,
    managed_by: Option<String>,
    form: Option<BasketForm>,
    users: Option<BasketUsersForm>,
    closing: Option<BasketClosing>,
    deleting: Option<BasketDeleting>,
    send_order: Option<String>,
    edi: Option<elzevir_web_templates::EdiOrdersPart>,
    history: Option<String>,
    documents: Option<PurchaseFilesLink>,
    fields: Option<PurchaseFilesLink>,
    lines: Option<Vec<OrderLineRow>>,
    sheet: Option<OrderSheetChoice>,
    new_line: Option<String>,
    totals: Option<BasketTotalsView>,
}

fn basket_response(state: &AppState, session: &ActiveSession, page: Page) -> Response {
    let refusal = page.notices.iter().any(|notice| notice.refused);
    let t = &state.inner.i18n;
    let mut response = render(&StaffBasket {
        t,
        csrf: &session.csrf,
        heading: page.heading,
        vendor: page.vendor.vendor.name.clone(),
        baskets_page: baskets_of(page.vendor.id),
        notices: page.notices,
        facts: page.facts,
        managed_by: page.managed_by,
        form: page.form,
        users: page.users,
        closing: page.closing,
        deleting: page.deleting,
        send_order: page.send_order,
        edi: page.edi,
        history: page.history,
        documents: page.documents,
        fields: page.fields,
        lines: page.lines,
        sheet: page.sheet,
        new_line: page.new_line,
        totals: page.totals,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/fornecedores/{id}/cestas/nova` (item 1): the form of a new
/// basket of an active vendor, its name offered.
pub(crate) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let vendor = match vendor_of(&opened.vendors, VendorId(id)).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    if !vendor.vendor.active {
        return Redirect::to(&baskets_of(vendor.id)).into_response();
    }
    let posted = Posted {
        name: default_name(&state.inner.i18n, &vendor.vendor.name, today(&state)),
        ..Posted::default()
    };
    new_page(&state, &opened, vendor, &posted, None).await
}

async fn new_page(
    state: &AppState,
    opened: &Opened,
    vendor: StoredVendor,
    posted: &Posted,
    refusal: Option<BasketChangeRefusal>,
) -> Response {
    let offered = match offered(state, &opened.vendors, vendor.id, &[]).await {
        Ok(offered) => offered,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let action = format!("{}/nova", baskets_of(vendor.id));
    let mut form = form(
        t,
        action,
        posted,
        &offered,
        None,
        today(state),
        state.technical().create_items().value,
    );
    let notices = refusal.map_or_else(Vec::new, |refusal| {
        refused_field(refusal).clone_into(&mut form.refused_field);
        vec![refused(t.get(refusal.message_key()))]
    });
    let heading = t.get_with("basket-new", "vendor", &vendor.vendor.name);
    let page = Page {
        heading,
        vendor,
        notices,
        facts: Vec::new(),
        managed_by: None,
        form: Some(form),
        users: None,
        closing: None,
        deleting: None,
        send_order: None,
        edi: None,
        history: None,
        documents: None,
        fields: None,
        sheet: None,
        lines: None,
        new_line: None,
        totals: None,
    };
    basket_response(state, &opened.session, page)
}

/// Reads a posted form, checking its token; the answer that ends the request otherwise.
pub(crate) fn posted_form(
    session: &ActiveSession,
    pairs: Vec<(String, String)>,
) -> Result<Posted, Box<Response>> {
    let Some(posted) = Posted::read(pairs) else {
        return Err(Box::new(StatusCode::PAYLOAD_TOO_LARGE.into_response()));
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(posted)
}

/// Sends `command` as the operator; the writer's answer.
pub(crate) async fn send(
    opened: &Opened,
    command: BasketCommand,
) -> Result<Result<BasketOutput, BasketChangeRefusal>, Box<Response>> {
    let actor = opened.session.identity.id;
    let writer = Arc::clone(&opened.baskets);
    match tokio::task::spawn_blocking(move || writer.change_baskets(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(BasketsError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(BasketsError::Busy | BasketsError::Unavailable(_))) | Err(_) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// `POST /equipe/aquisicao/fornecedores/{id}/cestas/nova` (item 1): creates the basket.
pub(crate) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened.session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let vendor = match vendor_of(&opened.vendors, VendorId(id)).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let command = BasketCommand::Add {
        send: SendId::parse(&posted.send),
        vendor: vendor.id,
        header: posted.header(),
        today: today(&state),
    };
    match send(&opened, command).await {
        // The same form sent twice: the basket it made is the answer.
        Ok(
            Ok(BasketOutput::Saved { id, .. } | BasketOutput::OrderMailed(id))
            | Err(BasketChangeRefusal::AlreadySent(id)),
        ) => Redirect::to(&format!("{}?salvo=1", basket_page(id))).into_response(),
        // Not sent from this form.
        Ok(Ok(BasketOutput::Deleted(_) | BasketOutput::Switched(_))) => unavailable(),
        Ok(Err(refusal)) => new_page(&state, &opened, vendor, &posted, Some(refusal)).await,
        Err(response) => *response,
    }
}

/// Query string of a basket's page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct BasketParams {
    #[serde(default)]
    salvo: Option<String>,
    #[serde(default)]
    usuarios: Option<String>,
    #[serde(default, rename = "linha-retirada")]
    line_removed: Option<String>,
    #[serde(default)]
    fechada: Option<String>,
    #[serde(default)]
    reaberta: Option<String>,
    #[serde(default)]
    enviado: Option<String>,
    #[serde(default)]
    copiadas: Option<u64>,
}

/// Whether the operator may manage `stored` (item 4).
pub(crate) fn manages(session: &ActiveSession, stored: &StoredBasket) -> bool {
    may_manage(
        &BasketPeople {
            creator: stored.creator.as_ref(),
            users: &stored.users,
        },
        &OrderManager {
            id: &session.identity.id,
            orders: session.identity.can(Permission::Orders),
            all_orders: session.identity.can(Permission::AllOrders),
        },
    )
}

/// The login of account `id`, or words for one that is gone.
fn login_of(t: &I18n, offered: &Offered, id: Option<StaffId>) -> String {
    id.and_then(|id| offered.logins.iter().find(|(staff, _)| *staff == id))
        .map_or_else(|| t.get("basket-creator-gone"), |(_, login)| login.clone())
}

/// The facts every operator who works with baskets sees.
fn facts(
    t: &I18n,
    stored: &StoredBasket,
    vendor: &StoredVendor,
    offered: &Offered,
    zone: &jiff::tz::TimeZone,
) -> Vec<BasketFact> {
    let fact = |label: &str, value: String| BasketFact {
        label: t.get(label),
        value,
    };
    let mut facts = vec![
        fact("basket-vendor", vendor.vendor.name.clone()),
        fact("basket-created", shown(t, stored.created_on)),
        fact("basket-creator", login_of(t, offered, stored.creator)),
    ];
    if let Some(day) = stored.closed_on {
        facts.push(fact("basket-closed", shown(t, day)));
    }
    if let Some(mailed) = &stored.order_mail {
        let day = mailed.sent_at.to_zoned(zone.clone()).date();
        facts.push(fact(
            "basket-order-mailed",
            t.get_texts(
                "basket-order-mailed-to",
                &[("day", shown(t, day).as_str()), ("address", &mailed.to)],
            ),
        ));
    }
    if let Some(group) = &stored.group {
        let state = t.get(if group.closed {
            "basket-group-state-closed"
        } else {
            "basket-group-state-open"
        });
        facts.push(fact(
            "basket-in-group",
            t.get_texts(
                "basket-in-group-is",
                &[("name", &group.name), ("state", &state)],
            ),
        ));
    }
    facts
}

/// What a basket's page offers beside the lines.
struct Beside {
    sheet: Option<OrderSheetChoice>,
    documents: Option<PurchaseFilesLink>,
    own: crate::purchase_fields::OnPage,
    edi: Option<elzevir_web_templates::EdiOrdersPart>,
}

/// What basket page `page` offers beside the lines: the spreadsheet, which `comes_back`
/// when lines may change, the documents and the library's own fields, which `manage` fills.
async fn beside(
    state: &AppState,
    opened: &Opened,
    stored: &StoredBasket,
    page: &str,
    (manage, comes_back): (bool, bool),
) -> Result<Beside, Box<Response>> {
    let sheet = crate::order_sheets::choice(state, &opened.session, page, comes_back).await?;
    let owner = elzevir_app::purchase_files::PurchaseOwner::Basket(stored.id);
    Ok(Beside {
        sheet,
        documents: crate::purchase_files::link(state, owner.into()).await?,
        own: crate::purchase_fields::on_page(state, owner, manage).await?,
        edi: crate::edi::orders::part(state, stored, manage).await?,
    })
}

/// The form of the staff who may manage the basket too.
fn users_form(stored: &StoredBasket, offered: &Offered, action: &str) -> BasketUsersForm {
    BasketUsersForm {
        action: format!("{action}/usuarios"),
        row_version: stored.row_version,
        staff: offered
            .staff
            .iter()
            .filter(|(id, _)| Some(*id) != stored.creator)
            .map(|(id, login)| BasketChoice {
                value: id.0.to_string(),
                label: login.clone(),
                selected: stored.users.contains(id),
            })
            .collect(),
    }
}

/// The page of `stored`, with `posted` in its header form and `refusal` explained.
pub(crate) async fn basket_page_of(
    state: &AppState,
    opened: &Opened,
    stored: StoredBasket,
    posted: Option<Posted>,
    notices: Vec<Notice>,
    refusal: Option<BasketChangeRefusal>,
) -> Response {
    let vendor = match vendor_of(&opened.vendors, stored.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let offered = match offered(state, &opened.vendors, stored.vendor, &stored.users).await {
        Ok(offered) => offered,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices = notices;
    if let Some(refusal) = refusal {
        notices.push(refused(t.get(refusal.message_key())));
    }
    let mut facts = facts(t, &stored, &vendor, &offered, &state.inner.config.time_zone);
    let manage = manages(&opened.session, &stored);
    let action = basket_page(stored.id);
    let (form, users, managed_by) = if manage {
        let header = BasketHeader {
            basket: stored.basket.draft(),
            contract: stored.contract,
        };
        let posted = posted.unwrap_or_else(|| Posted::of(&header, Some(stored.row_version)));
        let mut form = form(
            t,
            action.clone(),
            &posted,
            &offered,
            stored.contract,
            today(state),
            state.technical().create_items().value,
        );
        if let Some(refusal) = refusal {
            refused_field(refusal).clone_into(&mut form.refused_field);
        }
        let users = users_form(&stored, &offered, &action);
        (Some(form), Some(users), None)
    } else {
        let creator = login_of(t, &offered, stored.creator);
        (
            None,
            None,
            Some(t.get_with("basket-managed-by", "creator", &creator)),
        )
    };
    let (lines, totals, received) = match basket_lines(state, stored.id).await {
        Ok(Some((lines, totals, received))) => (Some(lines), totals, received),
        Ok(None) => (None, None, 0),
        Err(response) => return *response,
    };
    let new_line =
        (lines.is_some() && manage && stored.closed_on.is_none()).then(|| new_line_of(stored.id));
    let group = crate::basket_groups::keeps_groups(state, &opened.session);
    let closing = closing_of(&stored, manage, group);
    // Koha shows "E-mail order" for a basket with lines; Elzevir also needs the mail
    // server (item 8).
    let send_order = (manage
        && state.order_mail.is_some()
        && lines.as_ref().is_some_and(|lines| !lines.is_empty()))
    .then(|| crate::basket_order_mail::send_order_of(stored.id));
    let changes = (manage, new_line.is_some());
    let beside = match beside(state, opened, &stored, &action, changes).await {
        Ok(beside) => beside,
        Err(response) => return *response,
    };
    facts.extend(beside.own.facts);
    let page = Page {
        heading: stored.basket.name.clone(),
        vendor,
        notices,
        facts,
        managed_by,
        form,
        users,
        closing,
        deleting: deleting_of(t, &opened.session, &stored, (manage, received)),
        send_order,
        edi: beside.edi,
        history: Some(format!(
            "/equipe/aquisicao/cestas/{}/historico",
            stored.id.0
        )),
        documents: beside.documents,
        fields: beside.own.link,
        lines,
        sheet: beside.sheet,
        new_line,
        totals,
    };
    basket_response(state, &opened.session, page)
}

/// The button that closes or reopens `stored`, for staff who `manage` it; none for a
/// standing basket, which is never closed (items 5 and 6). Closing offers a new group to
/// staff who `group` baskets; a grouped basket says why it is not reopened (item 9).
fn closing_of(stored: &StoredBasket, manage: bool, group: bool) -> Option<BasketClosing> {
    let close = stored.closed_on.is_none();
    (manage && !(close && stored.basket.standing)).then(|| BasketClosing {
        action: format!(
            "{}/{}",
            basket_page(stored.id),
            if close { "fechar" } else { "reabrir" }
        ),
        row_version: stored.row_version,
        close,
        offer_group: close && group,
        grouped: stored.group.is_some(),
    })
}

/// The form that deletes `stored`, for staff with `delete_baskets` who `manage` it, or why
/// it stays while `received` of its lines arrived (item 7).
fn deleting_of(
    t: &I18n,
    session: &ActiveSession,
    stored: &StoredBasket,
    (manage, received): (bool, u64),
) -> Option<BasketDeleting> {
    (manage && session.identity.can(Permission::DeleteBaskets)).then(|| BasketDeleting {
        action: format!("{}/apagar", basket_page(stored.id)),
        row_version: stored.row_version,
        kept: (received > 0).then(|| t.get_numbers("basket-delete-kept", &[("count", received)])),
    })
}

/// The rows and totals of a basket's lines, and how many of them were received.
type BasketLines = (Vec<OrderLineRow>, Option<BasketTotalsView>, u64);

/// The lines of basket `id`; `None` when the library keeps no lines.
async fn basket_lines(
    state: &AppState,
    id: BasketId,
) -> Result<Option<BasketLines>, Box<Response>> {
    let Some(lines) = state.order_lines.clone() else {
        return Ok(None);
    };
    let (stored, said) = blocking(move || {
        let stored = lines.lines(id)?;
        lines.vendor_said(id).map(|said| (stored, said))
    })
    .await?;
    let currency = match state.currencies.clone() {
        Some(currencies) => blocking(move || currencies.currencies())
            .await?
            .into_iter()
            .find(|currency| currency.state == CurrencyState::Active)
            .map(|currency| currency.code.as_str().to_owned()),
        None => None,
    };
    let t = &state.inner.i18n;
    let rounding = state.technical().price_rounding().value;
    let received = stored
        .iter()
        .filter(|line| line.status == LineStatus::Complete)
        .count();
    Ok(Some((
        line_rows(t, &stored, &said, rounding),
        totals_view(t, &stored, rounding, currency),
        u64::try_from(received).unwrap_or(u64::MAX),
    )))
}

/// Reads basket `id`; the answer that ends the request when it is unknown or storage
/// fails.
pub(crate) async fn stored_basket(
    opened: &Opened,
    id: BasketId,
) -> Result<StoredBasket, Box<Response>> {
    let baskets = Arc::clone(&opened.baskets);
    match blocking(move || baskets.basket(id)).await? {
        Some(stored) => Ok(stored),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// `GET /equipe/aquisicao/cestas/{id}` (items 1, 4 and 24): the basket; its forms for
/// staff who may manage it, a line saying who does for the others.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<BasketParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match stored_basket(&opened, BasketId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    let page = basket_page(stored.id);
    notices.extend(crate::cash::notice(
        &state,
        &headers,
        &opened.session,
        &page,
    ));
    if params.salvo.is_some() {
        notices.push(ok(t.get("basket-saved")));
    }
    if params.usuarios.is_some() {
        notices.push(ok(t.get("basket-users-saved")));
    }
    if params.line_removed.is_some() {
        notices.push(ok(t.get("basket-line-removed")));
    }
    if params.fechada.is_some() {
        notices.push(ok(t.get("basket-closed-now")));
    }
    if params.reaberta.is_some() {
        notices.push(ok(t.get("basket-reopened")));
    }
    if params.enviado.is_some() {
        notices.push(ok(t.get("basket-order-mail-sent")));
    }
    if let Some(count) = params.copiadas {
        notices.push(ok(t.get_numbers("basket-lines-copied", &[("count", count)])));
    }
    basket_page_of(&state, &opened, stored, None, notices, None).await
}

/// `POST /equipe/aquisicao/cestas/{id}` (item 1): saves the basket's header.
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened.session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = BasketId(id);
    let command = BasketCommand::Edit {
        id,
        row_version,
        header: posted.header(),
        today: today(&state),
    };
    changed(&state, &opened, id, command, "salvo", Some(posted)).await
}

/// `POST /equipe/aquisicao/cestas/{id}/usuarios` (item 4): replaces the basket's users.
pub(crate) async fn users(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened.session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let (Some(row_version), Some(users)) = (posted.row_version, posted.users()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = BasketId(id);
    let command = BasketCommand::SetUsers {
        id,
        row_version,
        users,
    };
    changed(&state, &opened, id, command, "usuarios", None).await
}

/// `POST /equipe/aquisicao/cestas/{id}/fechar` (item 5): closes the basket.
pub(crate) async fn close(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let today = today(&state);
    closing(state, headers, id, pairs, |id, row_version, group| {
        (
            BasketCommand::Close {
                id,
                row_version,
                today,
                group,
            },
            "fechada",
        )
    })
    .await
}

/// `POST /equipe/aquisicao/cestas/{id}/reabrir` (item 6): reopens the basket.
pub(crate) async fn reopen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    closing(state, headers, id, pairs, |id, row_version, _| {
        (BasketCommand::Reopen { id, row_version }, "reaberta")
    })
    .await
}

/// Sends the closing or reopening `command` makes of basket `id`, the version posted and
/// whether a new group was asked.
async fn closing(
    state: AppState,
    headers: HeaderMap,
    id: i64,
    pairs: Vec<(String, String)>,
    command: impl FnOnce(BasketId, i64, bool) -> (BasketCommand, &'static str),
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let posted = match posted_form(&opened.session, pairs) {
        Ok(posted) => posted,
        Err(response) => return *response,
    };
    let Some(row_version) = posted.row_version else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = BasketId(id);
    let (command, flag) = command(id, row_version, posted.group);
    changed(&state, &opened, id, command, flag, None).await
}

/// Sends a change of basket `id`: back to its page with `flag` when saved, or the page
/// with the refusal and `posted` kept.
async fn changed(
    state: &AppState,
    opened: &Opened,
    id: BasketId,
    command: BasketCommand,
    flag: &str,
    posted: Option<Posted>,
) -> Response {
    match send(opened, command).await {
        Ok(Ok(
            BasketOutput::Saved { .. } | BasketOutput::OrderMailed(_) | BasketOutput::Deleted(_),
        )) => Redirect::to(&format!("{}?{flag}=1", basket_page(id))).into_response(),
        // Only the switch writes Koha's baskets.
        Ok(Ok(BasketOutput::Switched(_))) => unavailable(),
        Ok(Err(BasketChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            let stored = match stored_basket(opened, id).await {
                Ok(stored) => stored,
                Err(response) => return *response,
            };
            // A stale form starts again from what is stored now.
            let kept = posted.filter(|_| refusal != BasketChangeRefusal::Stale);
            basket_page_of(state, opened, stored, kept, Vec::new(), Some(refusal)).await
        }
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
    fn a_posted_form_reads_its_header_and_users() {
        let posted = Posted::read(pairs(&[
            ("csrf", "x"),
            ("row_version", "3"),
            ("name", "Livros"),
            ("billing_branch", "2"),
            ("delivery_branch", ""),
            ("managing_branch", "a"),
            ("standing", "1"),
            ("items_made", "receiving"),
            ("contract", "7"),
            ("users", "4"),
            ("users", "4"),
            ("users", "5"),
        ]))
        .unwrap();
        assert_eq!(posted.row_version, Some(3));
        let header = posted.header();
        assert_eq!(header.basket.name, "Livros");
        assert_eq!(header.basket.billing_branch, Some(BranchId(2)));
        assert_eq!(header.basket.delivery_branch, None);
        assert_eq!(header.basket.managing_branch, None);
        assert!(header.basket.standing);
        assert_eq!(header.basket.items_made, Some(ItemsMade::Receiving));
        assert_eq!(header.contract, Some(ContractId(7)));
        assert_eq!(posted.users(), Some(vec![StaffId(4), StaffId(5)]));
        let odd = Posted::read(pairs(&[("users", "ana")])).unwrap();
        assert_eq!(odd.users(), None);
        assert_eq!(Posted::of(&header, Some(3)).header(), header);
        let many = vec![("users".to_owned(), "1".to_owned()); MAX_FIELDS + 1];
        assert!(Posted::read(many).is_none());
    }

    #[test]
    fn a_new_basket_is_named_after_its_vendor_and_the_day() {
        let t = I18n::english().unwrap();
        let day = jiff::civil::date(2027, 3, 10);
        assert_eq!(default_name(&t, "Livraria", day), "Livraria 2027-03-10");
        let long = default_name(&t, &"x".repeat(80), day);
        assert_eq!(long.chars().count(), MAX_BASKET_NAME);
        assert!(long.ends_with(" 2027-03-10"));
    }

    #[test]
    fn refusals_name_their_field() {
        assert_eq!(
            refused_field(BasketChangeRefusal::Invalid(BasketRefusal::NameTooLong)),
            "name"
        );
        assert_eq!(
            refused_field(BasketChangeRefusal::ContractEnded),
            "contract"
        );
        assert_eq!(refused_field(BasketChangeRefusal::Stale), "");
    }
}
