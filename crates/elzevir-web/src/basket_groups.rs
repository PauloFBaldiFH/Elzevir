// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of basket groups (docs/specs/acquisitions/orders.md, item 9): a vendor's groups,
//! a new group, and one group, whose form shows while it is open and whose facts show once
//! it is closed. Staff with the permission `basket_groups` see them (Koha:
//! `acqui/basketgroup.pl`, with `acquisition.group_manage`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::basket_groups::{
    BasketGroups, GroupChangeRefusal, GroupCommand, GroupId, GroupOutput, GroupsError,
    MAX_GROUP_BASKETS, StoredGroup,
};
use elzevir_app::baskets::{BasketId, BasketLine, Baskets};
use elzevir_app::staff::Permission;
use elzevir_app::vendors::{StoredVendor, VendorId, Vendors};
use elzevir_domain::acquisitions::basket_group::{Delivery, GroupDraft, GroupRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BasketChoice, BasketFact, BasketGroupForm, BasketGroupRow, EdiGroupOrders, GroupActions,
    GroupBasketLink, I18n, Notice, OrderSheetChoice, StaffBasketGroup, StaffBasketGroups,
};
use serde::Deserialize;

use crate::baskets::{basket_page, blocking, unavailable, vendor_of};
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::vendors::page_of;
use crate::{AppState, render};

/// Where groups' own pages start.
const GROUPS: &str = "/equipe/aquisicao/grupos";

/// Most fields a group form may post: its fields and one box per basket.
const MAX_FIELDS: usize = MAX_GROUP_BASKETS + 20;

/// Where vendor `id`'s groups are.
pub(crate) fn groups_of(id: VendorId) -> String {
    format!("{}/grupos", page_of(id))
}

/// Where group `id`'s page is.
pub(crate) fn group_page(id: GroupId) -> String {
    format!("{GROUPS}/{}", id.0)
}

/// Whether the operator keeps basket groups.
pub(crate) fn keeps_groups(state: &AppState, session: &ActiveSession) -> bool {
    state.basket_groups.is_some() && session.identity.can(Permission::BasketGroups)
}

/// Whether the operator may open the groups' pages, as `open` checks it: the groups, the
/// baskets and the vendors connected, and the basket groups permission.
pub(crate) fn opens_groups(state: &AppState, session: &ActiveSession) -> bool {
    keeps_groups(state, session) && state.baskets.is_some() && state.vendors.is_some()
}

/// What a group page reads through.
pub(crate) struct Opened {
    pub(crate) session: ActiveSession,
    pub(crate) groups: Arc<dyn BasketGroups>,
    pub(crate) baskets: Arc<dyn Baskets>,
    pub(crate) vendors: Arc<dyn Vendors>,
}

/// The signed-in operator who keeps basket groups and the stores; or the answer that ends
/// the request.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let (Some(groups), Some(baskets), Some(vendors)) = (
        state.basket_groups.clone(),
        state.baskets.clone(),
        state.vendors.clone(),
    ) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::BasketGroups) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::BasketGroups])));
    }
    Ok(Opened {
        session,
        groups,
        baskets,
        vendors,
    })
}

/// The library's branches by number, with their names.
pub(crate) async fn branches(
    state: &AppState,
) -> Result<BTreeMap<BranchId, String>, Box<Response>> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = blocking(move || catalog.codes()).await?;
    Ok(codes
        .branches
        .into_iter()
        .map(|branch| (branch.id, branch.name))
        .collect())
}

/// Where a group's Items go, in words.
pub(crate) fn delivery_shown(
    t: &I18n,
    delivery: &Delivery,
    branches: &BTreeMap<BranchId, String>,
) -> String {
    match delivery {
        Delivery::Unsaid => t.get("basket-group-delivery-unsaid"),
        Delivery::Branch(branch) => branches
            .get(branch)
            .cloned()
            .unwrap_or_else(|| t.get("basket-group-delivery-unsaid")),
        Delivery::Place(place) => place.clone(),
    }
}

fn state_shown(t: &I18n, closed: bool) -> String {
    t.get(if closed {
        "basket-group-state-closed"
    } else {
        "basket-group-state-open"
    })
}

/// Query string of the groups' pages.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct GroupParams {
    #[serde(default)]
    salvo: Option<String>,
    #[serde(default)]
    fechado: Option<String>,
    #[serde(default)]
    reaberto: Option<String>,
    #[serde(default)]
    apagado: Option<String>,
}

impl GroupParams {
    /// What the last change did, in words.
    fn notices(&self, t: &I18n) -> Vec<Notice> {
        [
            (&self.salvo, "basket-group-saved"),
            (&self.fechado, "basket-group-closed"),
            (&self.reaberto, "basket-group-reopened"),
            (&self.apagado, "basket-group-deleted"),
        ]
        .into_iter()
        .filter(|(flag, _)| flag.is_some())
        .map(|(_, key)| ok(t.get(key)))
        .collect()
    }
}

/// `GET /equipe/aquisicao/fornecedores/{id}/grupos`: the vendor's groups, open ones first.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<GroupParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let vendor = VendorId(id);
    let stored = match vendor_of(&opened.vendors, vendor).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let groups = Arc::clone(&opened.groups);
    let found = match blocking(move || groups.groups(vendor)).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let names = match branches(&state).await {
        Ok(names) => names,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let rows = found
        .into_iter()
        .map(|group| BasketGroupRow {
            href: group_page(group.id),
            baskets: t.get_numbers(
                "basket-group-count",
                &[(
                    "count",
                    u64::try_from(group.baskets.len()).unwrap_or(u64::MAX),
                )],
            ),
            delivery: delivery_shown(t, &group.group.delivery, &names),
            state: state_shown(t, group.closed),
            closed: group.closed,
            name: group.group.name,
        })
        .collect();
    render(&StaffBasketGroups {
        t,
        heading: t.get_with("basket-groups-of", "vendor", &stored.vendor.name),
        baskets_page: format!("{}/cestas", page_of(vendor)),
        new_group: format!("{}/novo", groups_of(vendor)),
        notices: params.notices(t),
        rows,
    })
}

/// The group form as posted, field by field.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Posted {
    csrf: String,
    row_version: Option<i64>,
    name: String,
    billing_branch: String,
    delivery_branch: String,
    delivery_place: String,
    delivery_comment: String,
    baskets: Vec<String>,
    close: bool,
}

/// Why a posted group was refused before or by the writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Problem {
    /// A delivery branch and a place, both.
    DeliveryBoth,
    /// The writer's refusal.
    Refused(GroupChangeRefusal),
}

impl Problem {
    fn message_key(self) -> &'static str {
        match self {
            Self::DeliveryBoth => "basket-group-error-delivery-both",
            Self::Refused(refusal) => refusal.message_key(),
        }
    }

    /// The field the problem names, to mark it.
    fn field(self) -> Option<&'static str> {
        match self {
            Self::DeliveryBoth => Some("delivery"),
            Self::Refused(GroupChangeRefusal::Invalid(refusal)) => Some(match refusal {
                GroupRefusal::NameMissing | GroupRefusal::NameTooLong => "name",
                GroupRefusal::PlaceTooLong => "delivery",
                GroupRefusal::CommentTooLong => "delivery_comment",
            }),
            Self::Refused(
                GroupChangeRefusal::UnknownBasket(_)
                | GroupChangeRefusal::OtherVendor(_)
                | GroupChangeRefusal::BasketOpen(_)
                | GroupChangeRefusal::TooManyBaskets,
            ) => Some("baskets"),
            Self::Refused(GroupChangeRefusal::UnknownBranch(_)) => Some("billing_branch"),
            Self::Refused(_) => None,
        }
    }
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
                "name" => posted.name = value,
                "billing_branch" => posted.billing_branch = value,
                "delivery_branch" => posted.delivery_branch = value,
                "delivery_place" => posted.delivery_place = value,
                "delivery_comment" => posted.delivery_comment = value,
                "cestas" => posted.baskets.push(value),
                "fechar" => posted.close = true,
                // Unknown fields are ignored, as a browser may add its own.
                _ => {}
            }
        }
        Some(posted)
    }

    /// The posted fields as a draft; a branch that is not a number is no branch, which
    /// only a forged form sends.
    fn draft(&self) -> Result<GroupDraft, Problem> {
        let branch = |value: &str| value.trim().parse().ok().map(BranchId);
        let delivery = match (
            branch(&self.delivery_branch),
            self.delivery_place.trim().is_empty(),
        ) {
            (Some(_), false) => return Err(Problem::DeliveryBoth),
            (Some(id), true) => Delivery::Branch(id),
            (None, false) => Delivery::Place(self.delivery_place.clone()),
            (None, true) => Delivery::Unsaid,
        };
        Ok(GroupDraft {
            name: self.name.clone(),
            billing_branch: branch(&self.billing_branch),
            delivery,
            delivery_comment: self.delivery_comment.clone(),
        })
    }

    /// The ticked baskets; numbers that are not are dropped, as only a forged form sends
    /// them.
    fn baskets(&self) -> Vec<BasketId> {
        self.baskets
            .iter()
            .filter_map(|value| value.parse().ok().map(BasketId))
            .collect()
    }

    /// The form of a stored group, as a fresh post.
    fn of(stored: &StoredGroup) -> Self {
        let (delivery_branch, delivery_place) = match &stored.group.delivery {
            Delivery::Unsaid => (String::new(), String::new()),
            Delivery::Branch(branch) => (branch.0.to_string(), String::new()),
            Delivery::Place(place) => (String::new(), place.clone()),
        };
        Self {
            csrf: String::new(),
            row_version: Some(stored.row_version),
            name: stored.group.name.clone(),
            billing_branch: stored
                .group
                .billing_branch
                .map(|branch| branch.0.to_string())
                .unwrap_or_default(),
            delivery_branch,
            delivery_place,
            delivery_comment: stored.group.delivery_comment.clone(),
            baskets: stored
                .baskets
                .iter()
                .map(|basket| basket.0.to_string())
                .collect(),
            close: false,
        }
    }
}

/// The posted form, its token checked; or the answer that ends the request.
fn posted_form(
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

/// What a form offers: the branches, and the vendor's closed baskets that are in no group
/// but `group` (Koha lists the ungrouped closed baskets beside the group's own).
struct Offered {
    branches: BTreeMap<BranchId, String>,
    baskets: Vec<BasketLine>,
}

async fn offered(
    state: &AppState,
    opened: &Opened,
    vendor: VendorId,
    group: Option<GroupId>,
) -> Result<Offered, Box<Response>> {
    let branches = branches(state).await?;
    let baskets = Arc::clone(&opened.baskets);
    let groups = Arc::clone(&opened.groups);
    let (lines, found) = blocking(move || {
        let lines = baskets.baskets(vendor).map_err(|_| ())?;
        let found = groups.groups(vendor).map_err(|_| ())?;
        Ok::<_, ()>((lines, found))
    })
    .await?;
    let elsewhere: BTreeSet<BasketId> = found
        .into_iter()
        .filter(|stored| Some(stored.id) != group)
        .flat_map(|stored| stored.baskets)
        .collect();
    let baskets = lines
        .into_iter()
        .filter(|line| line.closed_on.is_some() && !elsewhere.contains(&line.id))
        .collect();
    Ok(Offered { branches, baskets })
}

/// The choices of a branch select, `chosen` selected.
fn branch_choices(
    t: &I18n,
    branches: &BTreeMap<BranchId, String>,
    chosen: &str,
) -> Vec<BasketChoice> {
    std::iter::once(BasketChoice {
        value: String::new(),
        label: t.get("basket-no-branch"),
        selected: chosen.trim().is_empty(),
    })
    .chain(branches.iter().map(|(id, name)| {
        let value = id.0.to_string();
        BasketChoice {
            selected: chosen.trim() == value,
            value,
            label: name.clone(),
        }
    }))
    .collect()
}

/// The form of `posted`, posting to `action`.
fn form(
    t: &I18n,
    offered: &Offered,
    action: String,
    posted: &Posted,
    problem: Option<Problem>,
) -> BasketGroupForm {
    let ticked: BTreeSet<&str> = posted.baskets.iter().map(String::as_str).collect();
    BasketGroupForm {
        action,
        row_version: posted.row_version,
        name: posted.name.clone(),
        billing_branches: branch_choices(t, &offered.branches, &posted.billing_branch),
        delivery_branches: branch_choices(t, &offered.branches, &posted.delivery_branch),
        delivery_place: posted.delivery_place.clone(),
        delivery_comment: posted.delivery_comment.clone(),
        baskets: offered
            .baskets
            .iter()
            .map(|line| {
                let value = line.id.0.to_string();
                BasketChoice {
                    selected: ticked.contains(value.as_str()),
                    value,
                    label: line.name.clone(),
                }
            })
            .collect(),
        close: posted.close,
        refused_field: problem.and_then(Problem::field),
    }
}

/// A group page: the form of a new group or an open one, or a closed group's facts.
struct GroupView {
    heading: String,
    vendor: StoredVendor,
    notices: Vec<Notice>,
    form: Option<BasketGroupForm>,
    facts: Vec<BasketFact>,
    baskets: Vec<GroupBasketLink>,
    actions: Option<GroupActions>,
    sheet: Option<OrderSheetChoice>,
    edi: Option<EdiGroupOrders>,
}

fn group_response(state: &AppState, opened: &Opened, view: GroupView, refusal: bool) -> Response {
    let t = &state.inner.i18n;
    let mut response = render(&StaffBasketGroup {
        t,
        csrf: opened.session.csrf.clone(),
        heading: view.heading,
        groups_page: groups_of(view.vendor.id),
        vendor: view.vendor.vendor.name,
        notices: view.notices,
        form: view.form,
        facts: view.facts,
        baskets: view.baskets,
        actions: view.actions,
        sheet: view.sheet,
        edi: view.edi,
        print_on_close: state.printer.is_some(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The page of a new group of `vendor`, with `posted` and its problem.
async fn new_page(
    state: &AppState,
    opened: &Opened,
    vendor: StoredVendor,
    posted: &Posted,
    problem: Option<Problem>,
) -> Response {
    let offered = match offered(state, opened, vendor.id, None).await {
        Ok(offered) => offered,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let view = GroupView {
        heading: t.get_with("basket-group-new-title", "vendor", &vendor.vendor.name),
        notices: problem
            .map(|problem| vec![refused(t.get(problem.message_key()))])
            .unwrap_or_default(),
        form: Some(form(t, &offered, groups_of(vendor.id), posted, problem)),
        facts: Vec::new(),
        baskets: Vec::new(),
        actions: None,
        sheet: None,
        edi: None,
        vendor,
    };
    group_response(state, opened, view, problem.is_some())
}

/// `GET /equipe/aquisicao/fornecedores/{id}/grupos/novo`: the form of a new group.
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
    new_page(&state, &opened, vendor, &Posted::default(), None).await
}

/// Sends `command` as the operator; the writer's answer.
async fn send(
    opened: &Opened,
    command: GroupCommand,
) -> Result<Result<GroupOutput, GroupChangeRefusal>, Box<Response>> {
    let actor = opened.session.identity.id;
    let writer = Arc::clone(&opened.groups);
    match tokio::task::spawn_blocking(move || writer.change_groups(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(GroupsError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(GroupsError::Busy | GroupsError::Unavailable(_))) | Err(_) => {
            Err(Box::new(unavailable()))
        }
    }
}

/// `POST /equipe/aquisicao/fornecedores/{id}/grupos`: makes the group, closed at once when
/// asked (Koha: `closedbg`).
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
    let group = match posted.draft() {
        Ok(group) => group,
        Err(problem) => return new_page(&state, &opened, vendor, &posted, Some(problem)).await,
    };
    let command = GroupCommand::Add {
        vendor: vendor.id,
        group,
        baskets: posted.baskets(),
        closed: posted.close,
    };
    match send(&opened, command).await {
        Ok(Ok(GroupOutput::Saved { id, .. })) => saved_redirect(id, "salvo"),
        // Not sent from this form.
        Ok(Ok(GroupOutput::Deleted(_))) => unavailable(),
        Ok(Err(refusal)) => {
            new_page(
                &state,
                &opened,
                vendor,
                &posted,
                Some(Problem::Refused(refusal)),
            )
            .await
        }
        Err(response) => *response,
    }
}

fn saved_redirect(id: GroupId, flag: &str) -> Response {
    Redirect::to(&format!("{}?{flag}=1", group_page(id))).into_response()
}

/// Reads group `id`; 404 when there is none.
pub(crate) async fn stored_group(
    opened: &Opened,
    id: GroupId,
) -> Result<StoredGroup, Box<Response>> {
    let groups = Arc::clone(&opened.groups);
    match blocking(move || groups.group(id)).await? {
        Some(stored) => Ok(stored),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// The page of stored group `stored`: its form while open, with `posted` when a save was
/// refused, or its facts once closed.
async fn group_page_of(
    state: &AppState,
    opened: &Opened,
    stored: StoredGroup,
    notices: Vec<Notice>,
    posted: Option<(&Posted, Problem)>,
) -> Response {
    let vendor = match vendor_of(&opened.vendors, stored.vendor).await {
        Ok(vendor) => vendor,
        Err(response) => return *response,
    };
    let offered = match offered(state, opened, stored.vendor, Some(stored.id)).await {
        Ok(offered) => offered,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let page = group_page(stored.id);
    let actions = Some(GroupActions {
        row_version: stored.row_version,
        print: (stored.closed && state.printer.is_some()).then(|| format!("{page}/pdf")),
        close: (!stored.closed).then(|| format!("{page}/fechar")),
        reopen: stored.closed.then(|| format!("{page}/reabrir")),
        delete: format!("{page}/apagar"),
    });
    let refusal = posted.is_some();
    let edi = crate::edi::orders::of_group(state, &opened.session, &stored).await;
    let (id, closed) = (stored.id, stored.closed);
    let view = if closed {
        closed_view(
            t,
            opened,
            vendor,
            stored,
            &offered.branches,
            notices,
            actions,
        )
        .await
    } else {
        let fresh = Posted::of(&stored);
        let (shown, problem) =
            posted.map_or((&fresh, None), |(posted, problem)| (posted, Some(problem)));
        Ok(GroupView {
            heading: stored.group.name.clone(),
            notices,
            form: Some(form(t, &offered, page, shown, problem)),
            facts: Vec::new(),
            baskets: Vec::new(),
            actions,
            sheet: None,
            edi: None,
            vendor,
        })
    };
    // A closed group's lines go to a spreadsheet (order-sheets.md, item 1).
    let sheet = if closed {
        crate::order_sheets::choice(state, &opened.session, &group_page(id), false).await
    } else {
        Ok(None)
    };
    match view.and_then(|view| {
        Ok(GroupView {
            sheet: sheet?,
            edi: edi?,
            ..view
        })
    }) {
        Ok(view) => group_response(state, opened, view, refusal),
        Err(response) => *response,
    }
}

/// The facts of closed group `stored`, its baskets named.
async fn closed_view(
    t: &I18n,
    opened: &Opened,
    vendor: StoredVendor,
    stored: StoredGroup,
    branches: &BTreeMap<BranchId, String>,
    notices: Vec<Notice>,
    actions: Option<GroupActions>,
) -> Result<GroupView, Box<Response>> {
    let baskets = Arc::clone(&opened.baskets);
    let vendor_id = stored.vendor;
    let lines = blocking(move || baskets.baskets(vendor_id)).await?;
    let names: BTreeMap<BasketId, String> =
        lines.into_iter().map(|line| (line.id, line.name)).collect();
    let none = t.get("basket-no-branch");
    let billing = stored
        .group
        .billing_branch
        .and_then(|branch| branches.get(&branch).cloned())
        .unwrap_or(none);
    let mut facts = vec![
        BasketFact {
            label: t.get("basket-billing-branch"),
            value: billing,
        },
        BasketFact {
            label: t.get("basket-group-delivery"),
            value: delivery_shown(t, &stored.group.delivery, branches),
        },
        BasketFact {
            label: t.get("vendors-state"),
            value: state_shown(t, true),
        },
    ];
    if !stored.group.delivery_comment.is_empty() {
        facts.push(BasketFact {
            label: t.get("basket-group-delivery-comment"),
            value: stored.group.delivery_comment.clone(),
        });
    }
    Ok(GroupView {
        heading: stored.group.name.clone(),
        notices,
        form: None,
        facts,
        baskets: stored
            .baskets
            .iter()
            .map(|id| GroupBasketLink {
                href: basket_page(*id),
                name: names.get(id).cloned().unwrap_or_else(|| id.0.to_string()),
            })
            .collect(),
        actions,
        sheet: None,
        edi: None,
        vendor,
    })
}

/// `GET /equipe/aquisicao/grupos/{id}`: the group.
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<GroupParams>,
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match stored_group(&opened, GroupId(id)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let notices = params.notices(&state.inner.i18n);
    group_page_of(&state, &opened, stored, notices, None).await
}

/// `POST /equipe/aquisicao/grupos/{id}`: saves the open group's fields and whole list of
/// baskets, then closes it when asked (Koha: `ModBasketgroup`).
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
    let id = GroupId(id);
    let result = match posted.draft() {
        Ok(group) => {
            let command = GroupCommand::Edit {
                id,
                row_version,
                group,
                baskets: posted.baskets(),
            };
            match send(&opened, command).await {
                Ok(Ok(GroupOutput::Saved { row_version, .. })) if posted.close => {
                    send(&opened, GroupCommand::Close { id, row_version }).await
                }
                Ok(answer) => Ok(answer),
                Err(response) => return *response,
            }
        }
        Err(problem) => return refused_page(&state, &opened, id, &posted, problem).await,
    };
    match result {
        Ok(Ok(_)) => saved_redirect(id, if posted.close { "fechado" } else { "salvo" }),
        Ok(Err(GroupChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            refused_page(&state, &opened, id, &posted, Problem::Refused(refusal)).await
        }
        Err(response) => *response,
    }
}

/// The page of `group` once something was done with it, or was not.
pub(crate) async fn told(
    state: &AppState,
    opened: &Opened,
    group: GroupId,
    notice: Notice,
) -> Response {
    let refusal = notice.refused;
    let stored = match stored_group(opened, group).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let mut response = group_page_of(state, opened, stored, vec![notice], None).await;
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The group's page again, with `posted` and `problem`.
async fn refused_page(
    state: &AppState,
    opened: &Opened,
    id: GroupId,
    posted: &Posted,
    problem: Problem,
) -> Response {
    let stored = match stored_group(opened, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let notices = vec![refused(state.inner.i18n.get(problem.message_key()))];
    group_page_of(state, opened, stored, notices, Some((posted, problem))).await
}

/// The version a button posts, and whether closing goes on to the order's PDF (Koha:
/// `closeandprint`).
#[derive(Deserialize)]
pub(crate) struct VersionForm {
    csrf: String,
    row_version: i64,
    #[serde(default)]
    imprimir: Option<String>,
}

/// Sends the change `command` makes of group `id` and the version posted; back to its page
/// with `flag`, or to the vendor's groups once deleted.
async fn changed(
    state: AppState,
    headers: HeaderMap,
    id: i64,
    form: VersionForm,
    command: impl FnOnce(GroupId, i64) -> (GroupCommand, &'static str),
) -> Response {
    let opened = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = GroupId(id);
    let stored = match stored_group(&opened, id).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let (command, flag) = command(id, form.row_version);
    match send(&opened, command).await {
        Ok(Ok(GroupOutput::Saved { .. })) if form.imprimir.is_some() => {
            Redirect::to(&format!("{}/pdf", group_page(id))).into_response()
        }
        Ok(Ok(GroupOutput::Saved { .. })) => saved_redirect(id, flag),
        Ok(Ok(GroupOutput::Deleted(_))) => {
            Redirect::to(&format!("{}?{flag}=1", groups_of(stored.vendor))).into_response()
        }
        Ok(Err(GroupChangeRefusal::Unknown(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            let notices = vec![refused(state.inner.i18n.get(refusal.message_key()))];
            let mut response = group_page_of(&state, &opened, stored, notices, None).await;
            if response.status() == StatusCode::OK {
                *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            }
            response
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/grupos/{id}/fechar`: closes the group (Koha: `CloseBasketgroup`).
pub(crate) async fn close(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    changed(state, headers, id, form, |id, row_version| {
        (GroupCommand::Close { id, row_version }, "fechado")
    })
    .await
}

/// `POST /equipe/aquisicao/grupos/{id}/reabrir`: reopens the group (Koha:
/// `ReOpenBasketgroup`).
pub(crate) async fn reopen(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    changed(state, headers, id, form, |id, row_version| {
        (GroupCommand::Reopen { id, row_version }, "reaberto")
    })
    .await
}

/// `POST /equipe/aquisicao/grupos/{id}/apagar`: deletes the group; its baskets stay (Koha:
/// `DelBasketgroup`).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<VersionForm>,
) -> Response {
    changed(state, headers, id, form, |id, row_version| {
        (GroupCommand::Delete { id, row_version }, "apagado")
    })
    .await
}
