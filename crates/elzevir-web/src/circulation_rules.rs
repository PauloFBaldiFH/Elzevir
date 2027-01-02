// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation rules screen: the scopes with rules, and the rules of one scope with
//! the value that applies and where it comes from (docs/specs/circulation/rules.md,
//! items 8 to 15).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::{Named, Place};
use elzevir_app::circulation_rules::{
    CirculationDeskError, CirculationRefusal, RuleBook, RuleChange, RuleKind,
};
use elzevir_app::loss_charges::{LossCharge, LossChargeChange, LossChargeRefusal};
use elzevir_app::registries::BranchContact;
use elzevir_app::staff::Permission;
use elzevir_data::RuleScope;
use elzevir_domain::account::{fine_without_interval, recall_charges_nothing};
use elzevir_domain::catalog::{BranchId, CollectionId, PolicyId, SublocationId};
use elzevir_domain::checkout::loan_rule;
use elzevir_domain::circulation_rules::{
    CirculationRule, RuleEffect, RuleScopeKey, charges_or_blocks, explain_rule, rule_effect,
};
use elzevir_domain::due_date::HardDueDateCompare;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_domain::suspension::{lends_by_the_hour, longest_is_zero};
use elzevir_web_templates::{
    Choice, I18n, LossPart, RuleGroupPart, RuleRow, ScopeLine, StaffCirculationRules,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PATH: &str = "/equipe/admin/regras";

/// The rules the overview shows, one column each (spec, item 9).
const OVERVIEW: [&str; 5] = [
    "issuelength",
    "maxissueqty",
    "renewalsallowed",
    "fine",
    "reservesallowed",
];

/// The page with the rules of a patron category, for any branch and item type.
pub(crate) fn address_of_category(id: PatronCategoryId) -> String {
    format!("{PATH}?category={}", id.0)
}

/// The groups of the screen, each with its rules by name; every kind is in one group.
const GROUPS: [(&str, &[&str]); 10] = [
    (
        "rules-group-loans",
        &[
            "issuelength",
            "lengthunit",
            "daysmode",
            "hardduedate",
            "hardduedatecompare",
            "maxissueqty",
            "maxonsiteissueqty",
            "patron_maxissueqty",
            "patron_maxonsiteissueqty",
            "decreaseloanholds",
            "note",
        ],
    ),
    (
        "rules-group-renewals",
        &[
            "renewalsallowed",
            "renewalperiod",
            "unseen_renewals_allowed",
            "norenewalbefore",
            "auto_renew",
            "noautorenewalbefore",
            "no_auto_renewal_after",
            "no_auto_renewal_after_hard_limit",
        ],
    ),
    (
        "rules-group-fines",
        &[
            "fine",
            "chargeperiod",
            "chargeperiod_charge_at",
            "firstremind",
            "overduefinescap",
            "cap_fine_to_replacement_price",
            "finedays",
            "maxsuspensiondays",
            "suspension_chargeperiod",
        ],
    ),
    (
        "rules-group-fees",
        &[
            "enrolment_fee",
            "rental_fee",
            "rental_fee_daily",
            "rental_fee_hourly",
            "rentaldiscount",
            "hold_fee",
            "expire_reserves_charge",
        ],
    ),
    (
        "rules-group-holds",
        &[
            "reservesallowed",
            "holds_per_record",
            "holds_per_day",
            "max_holds",
            "holdallowed",
            "hold_fulfillment_policy",
            "onshelfholds",
            "opacitemholds",
            "holds_pickup_period",
            "waiting_hold_cancellation",
            "fill_other_biblio_holds_policy",
        ],
    ),
    (
        "rules-group-returns",
        &[
            "returnbranch",
            "lostreturn",
            "processingreturn",
            "lost_item_processing_fee",
        ],
    ),
    (
        "rules-group-interlibrary",
        &[
            "interlibrary_requests",
            "interlibrary_patron_open",
            "interlibrary_patron_year",
            "interlibrary_branch_open",
            "interlibrary_branch_year",
        ],
    ),
    (
        "rules-group-recalls",
        &[
            "recalls_allowed",
            "recalls_per_record",
            "on_shelf_recalls",
            "recall_due_date_interval",
            "recall_overdue_fine",
            "recall_shelf_time",
        ],
    ),
    (
        "rules-group-bookings",
        &["bookings_lead_period", "bookings_trail_period"],
    ),
    (
        "rules-group-articles",
        &[
            "article_requests",
            "article_request_fee",
            "open_article_requests_limit",
        ],
    ),
];

/// The session and the rule book for who may change some rule, or the response that stops
/// the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn RuleBook>), Box<Response>> {
    open_for(state, headers, &crate::staff_bar::POLICIES)
}

/// The session and the rule book for who has any of `needed`, or the response that stops
/// the request.
pub(crate) fn open_for(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Arc<dyn RuleBook>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !needed.iter().any(|needed| session.identity.can(*needed)) {
        return Err(Box::new(crate::refusal::lacks(needed)));
    }
    let Some(book) = state.rules.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, book))
}

/// One scope id as the lists send it: `0` or nothing is "any".
pub(crate) fn chosen(id: Option<i64>) -> Option<i64> {
    id.filter(|id| *id != 0)
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct RulesParams {
    branch: Option<i64>,
    category: Option<i64>,
    policy: Option<i64>,
    saved: Option<String>,
}

impl RulesParams {
    /// The scope asked for, at the branch the page opens at.
    fn scope(&self, branch: Option<BranchId>) -> RuleScopeKey {
        RuleScopeKey {
            branch,
            category: chosen(self.category).map(PatronCategoryId),
            policy: chosen(self.policy).map(PolicyId),
        }
    }
}

/// The page's address for `scope`.
fn url_of(scope: &RuleScopeKey) -> String {
    format!(
        "{PATH}?branch={}&category={}&policy={}",
        scope.branch.map_or(0, |id| id.0),
        scope.category.map_or(0, |id| id.0),
        scope.policy.map_or(0, |id| id.0),
    )
}

/// `GET /equipe/admin/regras`.
pub(crate) async fn rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<RulesParams>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, book)) => {
            let branch =
                crate::active_branch::rules_open_at(&state, &session, params.branch, |policy| {
                    policy.loan_rules_at_session_branch().value
                })
                .await;
            let shown = Shown {
                scope: params.scope(branch),
                typed: None,
                loss: None,
                saved: params.saved.is_some(),
                refused: None,
            };
            page(&state, &session, book, shown, StatusCode::OK).await
        }
        Err(response) => *response,
    }
}

/// What a value field holds: the text and whether an empty text is kept on purpose.
pub(crate) type Typed = BTreeMap<RuleKind, (String, bool)>;

/// What the page showed of each rule, `None` for no rule at the scope.
type Seen = BTreeMap<RuleKind, Option<String>>;

/// The posted form.
struct RulesForm {
    csrf: String,
    scope: RuleScopeKey,
    typed: Typed,
    seen: Seen,
}

impl RulesForm {
    /// Leaves in the fields only what the person changed, so that a page shown again has the
    /// saved value of the others, which someone else may have changed (spec, item 12a).
    fn changed_alone(self) -> Typed {
        let Self {
            mut typed, seen, ..
        } = self;
        typed.retain(|kind, field| {
            seen.get(kind)
                .is_none_or(|was| wanted(*kind, field) != *was)
        });
        typed
    }
}

/// How the page writes what it shows of a rule in the hidden field `w.<rule>`.
fn seen_field(value: Option<&str>) -> String {
    value.map_or_else(String::new, |value| format!("={value}"))
}

/// The posted form: the scope, then `v.<rule>` for each value, `b.<rule>` for each empty
/// value kept on purpose and `w.<rule>` for what the page showed ([`seen_field`]).
fn read_form(fields: &[(String, String)]) -> Option<RulesForm> {
    let mut csrf = String::new();
    let mut scope = RuleScopeKey::default();
    let (mut typed, mut seen) = (Typed::new(), Seen::new());
    for (name, value) in fields {
        let id = || value.parse::<i64>().ok().map(Some).map(chosen);
        match name.as_str() {
            "csrf" => csrf.clone_from(value),
            "branch" => scope.branch = id()?.map(BranchId),
            "category" => scope.category = id()?.map(PatronCategoryId),
            "policy" => scope.policy = id()?.map(PolicyId),
            _ => {
                if let Some(rule) = name.strip_prefix("v.") {
                    let kind = RuleKind::from_koha_name(rule)?;
                    value
                        .trim()
                        .clone_into(&mut typed.entry(kind).or_default().0);
                } else if let Some(rule) = name.strip_prefix("b.") {
                    let kind = RuleKind::from_koha_name(rule)?;
                    typed.entry(kind).or_default().1 = true;
                } else if let Some(rule) = name.strip_prefix("w.") {
                    let kind = RuleKind::from_koha_name(rule)?;
                    seen.insert(kind, value.strip_prefix('=').map(str::to_owned));
                }
            }
        }
    }
    Some(RulesForm {
        csrf,
        scope,
        typed,
        seen,
    })
}

/// The value a field asks for: text, an empty text kept on purpose, or no rule.
fn wanted(kind: RuleKind, (text, blank): &(String, bool)) -> Option<String> {
    if !text.is_empty() || (*blank && kind.info().can_be_blank) {
        Some(text.clone())
    } else {
        None
    }
}

/// A rule somebody else changed after the page was opened, and that this form changes too.
#[derive(Debug, PartialEq, Eq)]
struct Moved {
    kind: RuleKind,
    /// The value stored now.
    now: Option<String>,
    /// The value the form asks for.
    wanted: Option<String>,
}

/// Only the rules the person changed: those whose value differs from the one the page
/// showed, or from the one stored where the form does not say what it showed (spec, items 12
/// and 12a). A rule also changed by someone else since then is not overwritten: the form is
/// refused with every such rule.
fn changes(stored: &[CirculationRule], form: &RulesForm) -> Result<RuleChange, Vec<Moved>> {
    let (mut values, mut moved) = (Vec::new(), Vec::new());
    for (kind, field) in &form.typed {
        if !settable(*kind, &form.scope) {
            continue;
        }
        let now = stored
            .iter()
            .find(|rule| rule.kind == *kind && rule.scope == form.scope)
            .map(|rule| rule.value.clone());
        let wanted = wanted(*kind, field);
        let was = form.seen.get(kind).unwrap_or(&now);
        if wanted == *was || wanted == now {
            continue;
        }
        if now == *was {
            values.push((kind.koha_name().to_owned(), wanted));
        } else {
            moved.push(Moved {
                kind: *kind,
                now,
                wanted,
            });
        }
    }
    if moved.is_empty() {
        Ok(RuleChange {
            scope: form.scope,
            values,
        })
    } else {
        Err(moved)
    }
}

/// Why a form was not saved.
enum NotSaved {
    /// Somebody else changed the same rules first.
    Moved(Vec<Moved>),
    /// The rule book refused, or could not answer.
    Desk(CirculationDeskError),
}

/// The first dimension `scope` names that `kind` is not set by.
fn unused_dimension(kind: RuleKind, scope: &RuleScopeKey) -> Option<RuleScope> {
    [
        RuleScope::Branch,
        RuleScope::PatronCategory,
        RuleScope::ItemType,
    ]
    .into_iter()
    .find(|dimension| scope.names(*dimension) && !kind.is_scoped_by(*dimension))
}

fn settable(kind: RuleKind, scope: &RuleScopeKey) -> bool {
    unused_dimension(kind, scope).is_none()
}

/// The permission that changes a rule of `kind`.
const fn needed(kind: RuleKind) -> Permission {
    if charges_or_blocks(kind) {
        Permission::MoneyPolicy
    } else {
        Permission::CirculationPolicy
    }
}

/// `POST /equipe/admin/regras`.
pub(crate) async fn set_rules(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(form) = read_form(&fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // The page offers no field of a rule the account cannot change, so only a form made by
    // hand sends one; the writer checks the rules that change once more.
    let lacked = |kind: &&RuleKind| !session.identity.can(needed(**kind));
    if let Some(kind) = form.typed.keys().find(lacked) {
        return crate::refusal::lacks(&[needed(*kind)]);
    }
    let actor = session.identity.id;
    let writer = Arc::clone(&book);
    let outcome = tokio::task::spawn_blocking(move || {
        let saved = writer
            .rules()
            .map_err(NotSaved::Desk)
            .and_then(|stored| changes(&stored, &form).map_err(NotSaved::Moved))
            .and_then(|change| {
                if change.values.is_empty() {
                    return Ok(());
                }
                let done = writer.set_rules(actor, change);
                done.map(|_| ()).map_err(NotSaved::Desk)
            });
        (form, saved)
    })
    .await;
    let t = &state.inner.i18n;
    let (form, message, status) = match outcome {
        Ok((form, Ok(()))) => {
            let url = format!("{}&saved=1#rules-scope", url_of(&form.scope));
            return Redirect::to(&url).into_response();
        }
        Ok((form, Err(NotSaved::Moved(moved)))) => {
            (form, moved_text(t, &moved), StatusCode::CONFLICT)
        }
        Ok((form, Err(NotSaved::Desk(CirculationDeskError::Refused(refusal))))) => {
            let message = refusal_text(t, &refusal);
            (form, message, StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok((_, Err(NotSaved::Desk(_)))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let shown = Shown {
        scope: form.scope,
        typed: Some(form.changed_alone()),
        loss: None,
        saved: false,
        refused: Some(message),
    };
    page(&state, &session, book, shown, status).await
}

/// The rules somebody else changed first, each with the value it has now and the one typed.
fn moved_text(t: &I18n, moved: &[Moved]) -> String {
    let said = |value: &Option<String>| match value.as_deref() {
        None => t.get("rules-origin-none"),
        Some("") => t.get("rules-blank"),
        Some(value) => value.to_owned(),
    };
    let rules: Vec<String> = moved
        .iter()
        .map(|rule| {
            t.get_texts(
                "rules-moved-rule",
                &[
                    ("rule", &label(t, rule.kind)),
                    ("now", &said(&rule.now)),
                    ("wanted", &said(&rule.wanted)),
                ],
            )
        })
        .collect();
    t.get_with("rules-moved", "rules", &rules.join(" "))
}

/// The refusal as the screen says it, with the rule's label where it names one.
fn refusal_text(t: &I18n, refusal: &CirculationRefusal) -> String {
    let rule = match refusal {
        CirculationRefusal::UnknownRule(rule)
        | CirculationRefusal::HiddenRule(rule)
        | CirculationRefusal::BadValue { rule, .. } => {
            RuleKind::from_koha_name(rule).map_or_else(|| rule.clone(), |kind| label(t, kind))
        }
        _ => String::new(),
    };
    if let CirculationRefusal::BadValue {
        error: elzevir_domain::circulation_rules::RuleValueError::Choice(options),
        ..
    } = refusal
    {
        return t.get_texts(
            refusal.message_key(),
            &[("rule", &rule), ("choices", &options.join(", "))],
        );
    }
    t.get_with(refusal.message_key(), "rule", &rule)
}

/// The name of a rule kind.
pub(crate) fn label(t: &I18n, kind: RuleKind) -> String {
    t.get(&format!("rule-kind-{}", kind.koha_name()))
}

/// What the page shows besides the stored rules.
struct Shown {
    scope: RuleScopeKey,
    /// The fields as typed, after a refusal.
    typed: Option<Typed>,
    /// The price and the note of the lost Items as typed, after a refusal.
    loss: Option<(String, String)>,
    saved: bool,
    refused: Option<String>,
}

/// The names of the branches, categories and policies.
#[derive(Default)]
pub(crate) struct Names {
    pub(crate) branches: Vec<Named<BranchId>>,
    /// How people reach each branch that says it.
    pub(crate) contacts: Vec<(BranchId, BranchContact)>,
    pub(crate) categories: Vec<(PatronCategoryId, String)>,
    pub(crate) policies: Vec<Named<PolicyId>>,
    /// The shelving locations of every branch.
    pub(crate) locations: Vec<Place<SublocationId>>,
    /// The collections of every branch.
    pub(crate) collections: Vec<Place<CollectionId>>,
}

impl Names {
    pub(crate) fn branch(&self, t: &I18n, id: Option<BranchId>) -> String {
        name_of(
            t,
            id,
            self.branches.iter().map(|row| (row.id, row.name.as_str())),
        )
    }

    pub(crate) fn category(&self, t: &I18n, id: Option<PatronCategoryId>) -> String {
        name_of(
            t,
            id,
            self.categories
                .iter()
                .map(|(id, name)| (*id, name.as_str())),
        )
    }

    pub(crate) fn policy(&self, t: &I18n, id: Option<PolicyId>) -> String {
        name_of(
            t,
            id,
            self.policies.iter().map(|row| (row.id, row.name.as_str())),
        )
    }

    pub(crate) fn scope(&self, t: &I18n, scope: &RuleScopeKey) -> [String; 3] {
        [
            self.branch(t, scope.branch),
            self.category(t, scope.category),
            self.policy(t, scope.policy),
        ]
    }
}

fn name_of<'a, Id: PartialEq>(
    t: &I18n,
    id: Option<Id>,
    mut rows: impl Iterator<Item = (Id, &'a str)>,
) -> String {
    match id {
        None => t.get("rules-any"),
        Some(id) => rows
            .find(|(row, _)| *row == id)
            .map_or_else(|| t.get("rules-any"), |(_, name)| name.to_owned()),
    }
}

/// The lists of the chooser, "any" first.
pub(crate) fn choices<Id: Copy + PartialEq>(
    t: &I18n,
    rows: impl Iterator<Item = (Id, i64, String)>,
    chosen: Option<Id>,
) -> Vec<Choice> {
    let mut list = vec![Choice {
        id: 0,
        name: t.get("rules-any"),
        chosen: chosen.is_none(),
    }];
    list.extend(rows.map(|(id, key, name)| Choice {
        id: key,
        name,
        chosen: chosen == Some(id),
    }));
    list
}

pub(crate) async fn names(state: &AppState) -> Option<Names> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = tokio::task::spawn_blocking(move || catalog.codes())
        .await
        .ok()?
        .ok()?;
    let categories = match state.patrons.clone() {
        Some(desk) => tokio::task::spawn_blocking(move || desk.categories())
            .await
            .ok()?
            .ok()?
            .into_iter()
            .map(|category| (category.id, category.name))
            .collect(),
        None => Vec::new(),
    };
    Some(Names {
        branches: codes.branches,
        contacts: codes.contacts,
        categories,
        policies: codes.policies,
        locations: codes.locations,
        collections: codes.collections,
    })
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    book: Arc<dyn RuleBook>,
    shown: Shown,
    status: StatusCode,
) -> Response {
    let policy = shown.scope.policy;
    let read = move || {
        let charge = policy.map(|policy| book.loss_charge(policy)).transpose()?;
        Ok::<_, CirculationDeskError>((book.rules()?, charge))
    };
    let Ok(Ok((stored, charge))) = tokio::task::spawn_blocking(read).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(names) = names(state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let scope = shown.scope;
    let mut response = render(&StaffCirculationRules {
        t,
        csrf: &session.csrf,
        overview_columns: OVERVIEW
            .iter()
            .map(|name| format!("rule-kind-{name}"))
            .collect(),
        scopes: overview(t, &names, &stored, &scope),
        branches: choices(
            t,
            names
                .branches
                .iter()
                .map(|row| (row.id, row.id.0, row.name.clone())),
            scope.branch,
        ),
        categories: choices(
            t,
            names
                .categories
                .iter()
                .map(|(id, name)| (*id, id.0, name.clone())),
            scope.category,
        ),
        policies: choices(
            t,
            names
                .policies
                .iter()
                .map(|row| (row.id, row.id.0, row.name.clone())),
            scope.policy,
        ),
        groups: groups(
            t,
            session,
            &names,
            &stored,
            &scope,
            (
                shown.typed.as_ref(),
                [
                    state.modules.has_interlibrary_loan(),
                    state.modules.has_recalls(),
                    state.modules.has_bookings(),
                    state.modules.article_copies().is_some(),
                ],
                crate::circulation::now(state).date(),
            ),
        ),
        loss: charge
            .and_then(|charge| loss_part(t, session, &names, (policy?, charge), shown.loss)),
        saved: shown.saved,
        refused: shown.refused,
    });
    *response.status_mut() = status;
    response
}

/// What the chosen policy says of its lost Items (docs/specs/circulation/lost-items.md,
/// item 4a), as typed after a refusal.
fn loss_part(
    t: &I18n,
    session: &ActiveSession,
    names: &Names,
    (policy, charge): (PolicyId, LossCharge),
    typed: Option<(String, String)>,
) -> Option<LossPart> {
    let name = &names.policies.iter().find(|row| row.id == policy)?.name;
    let refused = typed.is_some();
    let (price, note) = typed.unwrap_or_else(|| {
        (
            charge
                .default_price
                .map(|price| crate::circulation::money(t, price))
                .unwrap_or_default(),
            charge.fee_note.unwrap_or_default(),
        )
    });
    Some(LossPart {
        policy: policy.0,
        title: t.get_with("loss-charge-title", "policy", name),
        refused,
        price,
        note,
        locked: crate::staff_bar::locked(t, session, Permission::MoneyPolicy),
    })
}

/// The form of a policy's lost Items.
#[derive(Deserialize)]
pub(crate) struct LossForm {
    csrf: String,
    policy: i64,
    #[serde(default)]
    price: String,
    #[serde(default)]
    note: String,
}

/// `POST /equipe/admin/regras/perda`: what a policy says of its lost Items.
pub(crate) async fn set_loss_charge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LossForm>,
) -> Response {
    let (session, book) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !session.identity.can(Permission::MoneyPolicy) {
        return crate::refusal::lacks(&[Permission::MoneyPolicy]);
    }
    let scope = RuleScopeKey {
        policy: Some(PolicyId(form.policy)),
        ..RuleScopeKey::default()
    };
    let typed = form.price.trim();
    let refused = match (typed.is_empty(), crate::patron_account::typed_amount(typed)) {
        (false, None) => LossChargeRefusal::BadPrice.into(),
        (_, default_price) => {
            let change = LossChargeChange {
                policy: PolicyId(form.policy),
                charge: LossCharge {
                    default_price,
                    fee_note: Some(form.note.clone()),
                },
            };
            let (actor, writer) = (session.identity.id, Arc::clone(&book));
            match tokio::task::spawn_blocking(move || writer.set_loss_charge(actor, change)).await {
                Ok(Ok(_)) => {
                    let url = format!("{}&saved=1#loss-charge", url_of(&scope));
                    return Redirect::to(&url).into_response();
                }
                Ok(Err(CirculationDeskError::Refused(refusal))) => refusal,
                Ok(Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)))
                | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
    };
    let shown = Shown {
        scope,
        typed: None,
        saved: false,
        refused: Some(refusal_text(&state.inner.i18n, &refused)),
        loss: Some((form.price, form.note)),
    };
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    page(&state, &session, book, shown, status).await
}

/// One line per scope with rules, "any" before a named one (spec, item 9).
fn overview(
    t: &I18n,
    names: &Names,
    stored: &[CirculationRule],
    current: &RuleScopeKey,
) -> Vec<ScopeLine> {
    let mut scopes: BTreeMap<RuleScopeKey, Vec<&CirculationRule>> = BTreeMap::new();
    for rule in stored {
        scopes.entry(rule.scope).or_default().push(rule);
    }
    scopes
        .into_iter()
        .map(|(scope, rules)| {
            let [branch, category, policy] = names.scope(t, &scope);
            ScopeLine {
                url: format!("{}#rules-scope", url_of(&scope)),
                branch,
                category,
                policy,
                values: OVERVIEW
                    .iter()
                    .map(|name| {
                        rules
                            .iter()
                            .find(|rule| rule.kind.koha_name() == *name)
                            .map(|rule| rule.value.clone())
                            .unwrap_or_default()
                    })
                    .collect(),
                count: t.get_numbers(
                    "rules-count",
                    &[("count", u64::try_from(rules.len()).unwrap_or(u64::MAX))],
                ),
                current: scope == *current,
            }
        })
        .collect()
}

/// Every kind shown at `scope`, in its group, with the value that applies and its origin.
/// Hidden kinds are left out, and so is a group left with none (spec, item 17).
fn groups(
    t: &I18n,
    session: &ActiveSession,
    names: &Names,
    stored: &[CirculationRule],
    scope: &RuleScopeKey,
    (typed, [interlibrary, recalls, bookings, copies], today): (Option<&Typed>, [bool; 4], Date),
) -> Vec<RuleGroupPart> {
    GROUPS
        .iter()
        // The rules of a module go with it (docs/specs/operations/modules.md, item 8).
        .filter(|(label_key, _)| match *label_key {
            "rules-group-interlibrary" => interlibrary,
            "rules-group-recalls" => recalls,
            "rules-group-bookings" => bookings,
            "rules-group-articles" => copies,
            _ => true,
        })
        .map(|(label_key, members)| RuleGroupPart {
            label_key,
            rows: members
                .iter()
                .filter_map(|name| RuleKind::from_koha_name(name))
                .filter(|kind| !matches!(rule_effect(*kind), RuleEffect::Hidden(_)))
                .map(|kind| RuleRow {
                    locked: crate::staff_bar::locked(t, session, needed(kind)),
                    ..row(t, names, stored, scope, (typed, today), kind)
                })
                .collect(),
        })
        .filter(|group| !group.rows.is_empty())
        .collect()
}

fn saved_value(t: &I18n, rule: &CirculationRule) -> String {
    if rule.value.is_empty() {
        t.get("rules-blank")
    } else {
        rule.value.clone()
    }
}

fn saved_origin(t: &I18n, names: &Names, rule: &CirculationRule) -> String {
    let [branch, category, policy] = names.scope(t, &rule.scope);
    t.get_texts(
        "rules-origin-from",
        &[
            ("branch", &branch),
            ("category", &category),
            ("policy", &policy),
        ],
    )
}

/// The line of `kind` at `scope`: the value set there or typed, and the one that applies with
/// its origin.
pub(crate) fn row(
    t: &I18n,
    names: &Names,
    stored: &[CirculationRule],
    scope: &RuleScopeKey,
    (typed, today): (Option<&Typed>, Date),
    kind: RuleKind,
) -> RuleRow {
    let here = stored
        .iter()
        .find(|rule| rule.kind == kind && rule.scope == *scope);
    let typed = typed.and_then(|typed| typed.get(&kind)).cloned();
    let (value, blank) = typed.unwrap_or_else(|| {
        here.map_or((String::new(), false), |rule| {
            (rule.value.clone(), rule.value.is_empty())
        })
    });
    let (effective, origin, explanation) = match explain_rule(stored, kind, scope) {
        // Without a rule, `onshelfholds` still decides, as 0 (holds.md, item 4.8).
        None if kind == RuleKind::Onshelfholds => {
            (String::new(), t.get("rules-origin-none-on-shelf"), None)
        }
        // Without a rule, the patron may choose the Item (holds.md, item 4.9).
        None if kind == RuleKind::Opacitemholds => {
            (String::new(), t.get("rules-origin-none-opac-item"), None)
        }
        None => (String::new(), t.get("rules-origin-none"), None),
        Some(result) => {
            let rule = result.effective;
            let origin = if rule.scope == *scope {
                t.get("rules-origin-here")
            } else {
                saved_origin(t, names, rule)
            };
            let explanation = result.alternative.map(|(next, dimension)| {
                let reason = match dimension {
                    RuleScope::Branch => t.get("rules-priority-branch"),
                    RuleScope::PatronCategory => t.get("rules-priority-category"),
                    RuleScope::ItemType => t.get("rules-priority-policy"),
                };
                t.get_texts(
                    "rules-priority-explanation",
                    &[
                        ("reason", &reason),
                        ("value", &saved_value(t, next)),
                        ("origin", &saved_origin(t, names, next)),
                    ],
                )
            });
            (saved_value(t, rule), origin, explanation)
        }
    };
    RuleRow {
        name: kind.koha_name(),
        label: label(t, kind),
        value,
        seen: seen_field(here.map(|rule| rule.value.as_str())),
        blank,
        can_be_blank: kind.info().can_be_blank,
        stored_only: matches!(rule_effect(kind), RuleEffect::StoredWithoutEffect(_)),
        not_scoped: unused_dimension(kind, scope).map(|dimension| {
            t.get(match dimension {
                RuleScope::Branch => "rules-not-scoped-branch",
                RuleScope::PatronCategory => "rules-not-scoped-category",
                RuleScope::ItemType => "rules-not-scoped-policy",
            })
        }),
        locked: None,
        effective,
        origin,
        explanation,
        warning: warning(stored, (scope, today), kind).map(|key| t.get(key)),
    }
}

/// What the rule of `kind` does at `scope` that its value does not say, as a text: that it
/// changes nothing there (spec, item 16a; suspension.md, item 2a), or that a hard due date that
/// has passed makes loans start overdue (checkout.md, item 34a).
fn warning(
    stored: &[CirculationRule],
    (scope, today): (&RuleScopeKey, Date),
    kind: RuleKind,
) -> Option<&'static str> {
    match kind {
        RuleKind::Finedays if lends_by_the_hour(stored, scope) => {
            Some("rules-hourly-never-suspends")
        }
        // As a floor, a day that has passed changes no loan.
        RuleKind::Hardduedate => loan_rule(stored, scope, "")
            .hard_due_date
            .filter(|hard| hard.date < today && hard.compare != HardDueDateCompare::After)
            .map(|_| "rules-hard-due-date-past"),
        RuleKind::Finedays => {
            longest_is_zero(stored, scope).then_some("rules-longest-suspension-zero")
        }
        RuleKind::Fine => {
            fine_without_interval(stored, scope).then_some("rules-fine-without-interval")
        }
        RuleKind::RecallOverdueFine => {
            recall_charges_nothing(stored, scope).then_some("rules-recall-fine-missing")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_in_one_group_and_has_a_label() {
        let mut seen: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, members)| members.iter().copied())
            .collect();
        seen.sort_unstable();
        let mut all: Vec<&str> = RuleKind::ALL.iter().map(|kind| kind.koha_name()).collect();
        all.sort_unstable();
        assert_eq!(seen, all);
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in RuleKind::ALL {
                let key = format!("rule-kind-{}", kind.koha_name());
                assert!(t.has(&key), "{key}");
            }
            for (key, _) in GROUPS {
                assert!(t.has(key), "{key}");
            }
        }
    }

    #[test]
    fn staff_rule_errors_name_the_field_and_show_an_accepted_value() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for (kind, bad, example) in [
                (RuleKind::Lengthunit, "hour", "days, hours"),
                (RuleKind::AutoRenew, "no", "0, 1"),
                (RuleKind::Issuelength, "two", "0"),
                (RuleKind::Hardduedate, "2025-02-29", "2026-12-31"),
                (RuleKind::Rentaldiscount, "-5", "10"),
                (RuleKind::Fine, "1,5.0", "1,50"),
                (
                    RuleKind::HoldFee,
                    "9223372036854775808",
                    "92233720368547758",
                ),
            ] {
                let change = RuleChange {
                    scope: RuleScopeKey::default(),
                    values: vec![(kind.koha_name().to_owned(), Some(bad.to_owned()))],
                };
                let refusal = elzevir_app::circulation_rules::checked_rules(&change).unwrap_err();
                let message = refusal_text(&t, &refusal);
                assert!(
                    message.contains(&label(&t, kind)) && message.contains(example),
                    "{message}"
                );
            }
        }
    }

    #[test]
    fn every_refusal_has_a_message() {
        let t = I18n::english().unwrap();
        for refusal in [
            CirculationRefusal::UnknownRule("x".to_owned()),
            CirculationRefusal::BadValue {
                rule: "fine".to_owned(),
                error: elzevir_domain::circulation_rules::RuleValueError::NotDecimal,
            },
            CirculationRefusal::BadValue {
                rule: "fine".to_owned(),
                error: elzevir_domain::circulation_rules::RuleValueError::TooLong,
            },
            CirculationRefusal::BadValue {
                rule: "fine".to_owned(),
                error: elzevir_domain::circulation_rules::RuleValueError::OutOfScope(
                    RuleScope::Branch,
                ),
            },
            CirculationRefusal::Repeated,
            CirculationRefusal::HiddenRule("bookings_lead_period".to_owned()),
            CirculationRefusal::UnknownBranch,
            CirculationRefusal::UnknownCategory,
            CirculationRefusal::UnknownPolicy,
            CirculationRefusal::BadHolidayTitle,
            CirculationRefusal::BadWeekday,
            CirculationRefusal::BadHours { weekday: 1 },
            CirculationRefusal::BadDates,
        ] {
            assert!(t.has(refusal.message_key()), "{refusal:?}");
        }
        assert_eq!(
            refusal_text(
                &t,
                &CirculationRefusal::BadValue {
                    rule: "fine".to_owned(),
                    error: elzevir_domain::circulation_rules::RuleValueError::NotDecimal,
                }
            ),
            "Fine amount: enter an amount such as 1.50 or 1,50."
        );
    }

    #[test]
    fn only_changed_rules_are_sent() {
        let scope = RuleScopeKey {
            branch: Some(BranchId(1)),
            ..RuleScopeKey::default()
        };
        let stored = vec![
            CirculationRule {
                kind: RuleKind::Issuelength,
                scope,
                value: "14".to_owned(),
            },
            CirculationRule {
                kind: RuleKind::Finedays,
                scope,
                value: String::new(),
            },
        ];
        let typed: Typed = [
            (RuleKind::Issuelength, ("14".to_owned(), false)),
            (RuleKind::Finedays, (String::new(), true)),
            (RuleKind::Fine, ("0.50".to_owned(), false)),
            (RuleKind::Renewalsallowed, (String::new(), false)),
            // An empty value cannot be kept for a kind that cannot be blank.
            (RuleKind::Holdallowed, (String::new(), true)),
            (RuleKind::Maxissueqty, (String::new(), true)),
        ]
        .into_iter()
        .collect();
        let mut form = RulesForm {
            csrf: String::new(),
            scope,
            typed,
            seen: Seen::new(),
        };
        assert_eq!(
            changes(&stored, &form).unwrap().values,
            vec![
                ("fine".to_owned(), Some("0.50".to_owned())),
                ("maxissueqty".to_owned(), Some(String::new())),
            ]
        );
        // The page showed 7 days, and someone made them 14 since: untouched, they stay; typed
        // over, they are asked about (spec, item 12a).
        form.seen
            .insert(RuleKind::Issuelength, Some("7".to_owned()));
        form.typed
            .insert(RuleKind::Issuelength, ("7".to_owned(), false));
        assert_eq!(changes(&stored, &form).unwrap().values.len(), 2);
        form.typed
            .insert(RuleKind::Issuelength, ("21".to_owned(), false));
        let moved = Moved {
            kind: RuleKind::Issuelength,
            now: Some("14".to_owned()),
            wanted: Some("21".to_owned()),
        };
        assert_eq!(changes(&stored, &form), Err(vec![moved]));
        // Both typed the same: nothing to ask.
        form.typed
            .insert(RuleKind::Issuelength, ("14".to_owned(), false));
        assert_eq!(changes(&stored, &form).unwrap().values.len(), 2);
        assert!(!form.changed_alone().is_empty());
    }

    #[test]
    fn the_form_reads_its_scope_and_fields() {
        let fields: Vec<(String, String)> = [
            ("csrf", "token"),
            ("branch", "2"),
            ("category", "0"),
            ("policy", "5"),
            ("v.issuelength", " 7 "),
            ("b.finedays", "1"),
            ("v.finedays", ""),
            ("w.finedays", ""),
            ("w.issuelength", "=14"),
        ]
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
        let RulesForm {
            csrf,
            scope,
            typed,
            seen,
        } = read_form(&fields).unwrap();
        assert_eq!(seen[&RuleKind::Issuelength], Some("14".to_owned()));
        assert_eq!(seen[&RuleKind::Finedays], None);
        assert_eq!(csrf, "token");
        assert_eq!(scope.branch, Some(BranchId(2)));
        assert_eq!(scope.category, None);
        assert_eq!(scope.policy, Some(PolicyId(5)));
        assert_eq!(typed[&RuleKind::Issuelength], ("7".to_owned(), false));
        assert_eq!(typed[&RuleKind::Finedays], (String::new(), true));
        let unknown = vec![("v.itemtype".to_owned(), "BK".to_owned())];
        assert!(read_form(&unknown).is_none());
    }
}
