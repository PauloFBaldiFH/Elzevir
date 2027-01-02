// SPDX-License-Identifier: GPL-3.0-or-later
//! The status of an Item at the desk, and the names of the status numbers
//! (docs/specs/circulation/lost-items.md, items 2 and 3).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::item_status::{
    ItemAtTheDesk, ItemStatusChange, ItemStatusChanged, ItemStatusDesk, LastBorrower, NotCharged,
    StatusKind, StatusName, StatusNameChange,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patrons::PatronDesk;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, ItemStatusView, LastBorrowerLine, LossWorth, Notice, StaffItemStatus, StaffStatusNames,
    StatusForm, StatusKindNames,
};
use serde::Deserialize;

use crate::circulation::{due_text, money, now, ok, refusal_notices, refused};
use crate::patrons::full_name;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the operator may open the item status pages, as `open` checks it: the
/// circulation test and the status reads connected.
pub(crate) fn marks_items(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::backs_circulation(state, session) && state.item_statuses.is_some()
}

pub(crate) type Opened = (ActiveSession, Arc<dyn LoanDesk>, Arc<dyn ItemStatusDesk>);

/// The back office of circulation, the desk and the status reads, or the answer to give.
pub(crate) fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let (session, _, loans) =
        crate::circulation::open_for(state, headers, Permission::CirculationBackOffice)?;
    let Some(statuses) = state.item_statuses.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, loans, statuses))
}

/// The generic name of a kind (item 2).
pub(crate) const fn generic_key(kind: StatusKind) -> &'static str {
    match kind {
        StatusKind::Lost => "item-status-lost",
        StatusKind::Damaged => "item-status-damaged",
        StatusKind::Withdrawn => "item-status-withdrawn",
        StatusKind::NotForLoan => "item-status-not-for-loan",
        StatusKind::Restricted => "item-status-restricted",
    }
}

/// The name of a number: the library's, or the generic one with the number.
pub(crate) fn label(t: &I18n, names: &[StatusName], kind: StatusKind, number: i64) -> String {
    if number == 0 {
        return t.get("item-status-none");
    }
    let found = names
        .iter()
        .find(|name| name.kind == kind && name.number == number);
    match found {
        Some(name) => name.label.clone(),
        // An Item made when its order line was saved (orders.md, item 18).
        None if kind == StatusKind::NotForLoan
            && number == elzevir_app::order_line_items::ON_ORDER =>
        {
            t.get("item-status-on-order")
        }
        None => format!("{} ({number})", t.get(generic_key(kind))),
    }
}

fn view(t: &I18n, item: ItemAtTheDesk, names: &[StatusName]) -> ItemStatusView {
    let statuses = item
        .statuses
        .iter()
        .map(|line| {
            let mut numbers: Vec<i64> = std::iter::once(0)
                .chain(
                    names
                        .iter()
                        .filter(|name| name.kind == line.kind)
                        .map(|name| name.number),
                )
                .collect();
            // A new library names nothing yet: the generic first number is always offered.
            numbers.push(1);
            numbers.push(line.number);
            numbers.sort_unstable();
            numbers.dedup();
            let mut shown = label(t, names, line.kind, line.number);
            if let Some(since) = &line.since {
                shown = format!(
                    "{shown}, {}",
                    t.get_with("item-status-since", "date", &due_text(t, since))
                );
            }
            StatusForm {
                kind: line.kind.code(),
                name: t.get(generic_key(line.kind)),
                current: line.number,
                shown,
                options: numbers
                    .into_iter()
                    .map(|number| (number, label(t, names, line.kind, number)))
                    .collect(),
            }
        })
        .collect();
    ItemStatusView {
        history: format!("/equipe/circulacao/exemplar/{}/historico", item.item.0),
        pieces: crate::kit_pieces::address(&item.barcode),
        barcode: item.barcode,
        title: item.title,
        call_number: item.call_number.unwrap_or_default(),
        holding: item.holding_name,
        worth: match item.not_charged {
            Some(NotCharged::NoPrice { bought_for }) => Some(worth(t, bought_for)),
            _ => None,
        },
        loan: item.due.map_or_else(String::new, |due| {
            t.get_with("item-status-on-loan", "date", &due_text(t, &due))
        }),
        statuses,
    }
}

/// What the page asks before an Item without a replacement price is lost (item 4b).
fn worth(t: &I18n, bought_for: Option<Money>) -> LossWorth {
    LossWorth {
        suggested: bought_for
            .map(|Money(cents)| format!("{},{:02}", cents / 100, cents % 100))
            .unwrap_or_default(),
        hint: t.get(if bought_for.is_some() {
            "item-status-worth-bought"
        } else {
            "item-status-worth-unknown"
        }),
    }
}

/// A patron who returned the Item, as the page names them.
struct Named {
    patron: PatronId,
    name: String,
    returned: jiff::civil::Date,
}

/// The last borrowers `actor` may see: one of a branch whose patrons the account does not
/// see is left out.
fn named(desk: &dyn PatronDesk, actor: StaffId, last: Vec<LastBorrower>) -> Vec<Named> {
    last.into_iter()
        .filter(|one| matches!(desk.out_of_sight(actor, one.patron), Ok(None)))
        .filter_map(|one| {
            let found = desk.patron(one.patron).ok().flatten()?;
            let name = full_name(&found.fields.surname, found.fields.called());
            Some(Named {
                patron: one.patron,
                name: format!("{name} · {}", found.fields.cardnumber),
                returned: one.returned,
            })
        })
        .collect()
}

fn borrower_line(t: &I18n, one: Named) -> LastBorrowerLine {
    let day = crate::patrons::shown(t, one.returned);
    LastBorrowerLine {
        record: format!("/equipe/leitores/{}", one.patron.0),
        name: one.name,
        returned: t.get_with("item-status-returned-on", "date", &day),
    }
}

/// The page for `barcode`, with the notices of the last change.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    statuses: Arc<dyn ItemStatusDesk>,
    barcode: &str,
    mut notices: Vec<Notice>,
) -> Response {
    let wanted = barcode.trim().to_owned();
    let desk = state
        .patrons
        .clone()
        .filter(|_| crate::patrons::sees_patrons(session));
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || {
        let item = if wanted.is_empty() {
            None
        } else {
            statuses.item_at_the_desk(&wanted)?
        };
        let last = match (&item, desk) {
            (Some(item), Some(desk)) => named(&*desk, actor, statuses.last_borrowers(item.item)?),
            _ => Vec::new(),
        };
        Ok::<_, CirculationDeskError>((item, statuses.status_names()?, last))
    })
    .await;
    let Ok(Ok((item, names, last))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let missing = item.is_none() && !barcode.trim().is_empty();
    if missing {
        notices.push(refused(t.get_with(
            "item-status-not-found",
            "barcode",
            barcode.trim(),
        )));
    }
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffItemStatus {
        t,
        csrf: &session.csrf,
        barcode: barcode.trim(),
        notices,
        item: item.map(|item| view(t, item, &names)),
        last_borrowers: last.into_iter().map(|one| borrower_line(t, one)).collect(),
    });
    if response.status() == StatusCode::OK {
        if missing {
            *response.status_mut() = StatusCode::NOT_FOUND;
        } else if refusal {
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
        }
    }
    response
}

/// The barcode asked for.
#[derive(Deserialize)]
pub(crate) struct Lookup {
    #[serde(default)]
    codigo: String,
}

/// `GET /equipe/circulacao/exemplar`.
pub(crate) async fn item_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(lookup): Query<Lookup>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, _, statuses)) => {
            page(&state, &session, statuses, &lookup.codigo, Vec::new()).await
        }
        Err(response) => *response,
    }
}

/// One status changed from the page.
#[derive(Deserialize)]
pub(crate) struct StatusChangeForm {
    csrf: String,
    codigo: String,
    kind: String,
    from: i64,
    to: i64,
    /// What a lost Item is worth, as typed (item 4b).
    #[serde(default)]
    price: String,
}

/// The amount typed for a lost Item; `None` when nothing is to be charged.
fn typed_price(form: &StatusChangeForm, kind: StatusKind) -> Result<Option<Money>, ()> {
    let typed = form.price.trim();
    if kind != StatusKind::Lost || form.to <= 0 || typed.is_empty() {
        return Ok(None);
    }
    let price = elzevir_app::items::typed_money(typed).ok_or(())?;
    Ok((price.0 > 0).then_some(price))
}

fn changed_notices(t: &I18n, done: &ItemStatusChanged) -> Vec<Notice> {
    let mut notices = vec![ok(t.get("item-status-saved"))];
    notices.extend(rule_notices(t, done));
    notices
}

/// What the circulation rules did on a status change (lost-items.md, items 4 to 15),
/// as the desk tells it; the item batches result tells it the same way.
pub(crate) fn rule_notices(t: &I18n, done: &ItemStatusChanged) -> Vec<Notice> {
    let mut notices = Vec::new();
    for (_, amount) in &done.charged {
        notices.push(ok(t.get_with(
            "item-status-charged",
            "amount",
            &money(t, *amount),
        )));
    }
    if let Some(why) = done.not_charged {
        notices.push(ok(not_charged(t, why)));
    }
    if let Some(amount) = done.forgiven {
        notices.push(ok(t.get_with(
            "item-status-forgiven",
            "amount",
            &money(t, amount),
        )));
    }
    if done.loan_ended {
        notices.push(ok(t.get("item-status-loan-ended")));
    }
    if done.transfer_cancelled {
        notices.push(ok(t.get("item-status-transfer-cancelled")));
    }
    if done.hold_back {
        notices.push(ok(t.get("hold-back-in-queue")));
    }
    notices.extend(crate::circulation::found_notices(t, &done.found));
    notices
}

/// Why the replacement was not charged, and what to do (item 4b).
fn not_charged(t: &I18n, why: NotCharged) -> String {
    match why {
        NotCharged::NoPrice {
            bought_for: Some(price),
        } => t.get_with("item-status-not-charged-bought", "amount", &money(t, price)),
        NotCharged::NoPrice { bought_for: None } => t.get("item-status-not-charged"),
        NotCharged::ByChoice => t.get("item-status-not-charged-by-choice"),
        NotCharged::Already => t.get("item-status-charged-before"),
    }
}

/// `POST /equipe/circulacao/exemplar`.
pub(crate) async fn change_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<StatusChangeForm>,
) -> Response {
    let (session, loans, statuses) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = StatusKind::from_code(&form.kind) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let barcode = form.codigo.trim().to_owned();
    let Ok(price) = typed_price(&form, kind) else {
        let wrong = vec![refused(state.inner.i18n.get("item-status-error-price"))];
        return page(&state, &session, statuses, &barcode, wrong).await;
    };
    let lookup = Arc::clone(&statuses);
    let wanted = barcode.clone();
    let found = tokio::task::spawn_blocking(move || lookup.item_at_the_desk(&wanted)).await;
    let item = match found {
        Ok(Ok(Some(item))) => item.item,
        Ok(Ok(None)) => return page(&state, &session, statuses, &barcode, Vec::new()).await,
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let command = CirculationCommand::SetItemStatus(ItemStatusChange {
        item,
        kind,
        from: form.from,
        to: form.to,
        desk: crate::active_branch::active(&state, &session).await,
        price,
        at: now(&state),
    });
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(CirculationOutput::ItemStatusChanged(done))) => changed_notices(t, &done),
        Ok(Ok(_)) => Vec::new(),
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(&state, &session, statuses, &barcode, notices).await
}

/// What a refused change of the names page had typed, for its form to show again.
pub(crate) enum Typed {
    /// Nothing to show again.
    Nothing,
    /// A rule of the status.
    Desk(crate::desk_statuses::RuleForm),
    /// A rule of the location.
    Shelf(crate::shelf_rules::ShelfForm),
    /// Items whose loans are not renewed.
    NoRenewal(crate::no_renewal::NoRenewalForm),
}

/// The names page, with the notices of the last change.
pub(crate) async fn names_page(
    state: &AppState,
    session: &ActiveSession,
    statuses: Arc<dyn ItemStatusDesk>,
    (notices, typed): (Vec<Notice>, Typed),
) -> Response {
    let read = move || {
        Ok::<_, CirculationDeskError>((
            statuses.status_names()?,
            statuses.desk_statuses()?,
            (
                statuses.statuses_without_holds()?,
                statuses.statuses_read_here()?,
            ),
            statuses.shelf_rules()?,
            statuses.no_renewals()?,
        ))
    };
    let Ok(Ok((names, rules, (left_out, read_here), shelves, unrenewed))) =
        tokio::task::spawn_blocking(read).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(scopes) = crate::circulation_rules::names(state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let (desk, shelf, renewal) = match &typed {
        Typed::Nothing => (None, None, None),
        Typed::Desk(form) => (Some(form), None, None),
        Typed::Shelf(form) => (None, Some(form), None),
        Typed::NoRenewal(form) => (None, None, Some(form)),
    };
    let renewals = crate::no_renewal::part(t, session, (&names, &scopes), &unrenewed, renewal);
    let shelves = crate::shelf_rules::part(t, session, &scopes, &shelves, shelf);
    let desk = crate::desk_statuses::part(
        t,
        session,
        (&names, &scopes),
        (&rules, &left_out, &read_here),
        desk,
    );
    let refusal = notices.iter().any(|notice| notice.refused);
    let kinds = StatusKind::ALL
        .into_iter()
        .map(|kind| StatusKindNames {
            kind: kind.code(),
            name: t.get(generic_key(kind)),
            names: names
                .iter()
                .filter(|name| name.kind == kind)
                .map(|name| (name.number, name.label.clone()))
                .collect(),
        })
        .collect();
    let mut response = render(&StaffStatusNames {
        t,
        csrf: &session.csrf,
        notices,
        kinds,
        desk,
        shelves,
        renewals,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/situacoes`.
pub(crate) async fn status_names(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _, statuses)) => {
            names_page(&state, &session, statuses, (Vec::new(), Typed::Nothing)).await
        }
        Err(response) => *response,
    }
}

/// A name set or removed.
#[derive(Deserialize)]
pub(crate) struct NameForm {
    csrf: String,
    kind: String,
    number: i64,
    #[serde(default)]
    label: String,
    #[serde(default)]
    remove: Option<String>,
}

/// `POST /equipe/circulacao/situacoes`.
pub(crate) async fn change_name(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NameForm>,
) -> Response {
    let (session, loans, statuses) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = StatusKind::from_code(&form.kind) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let change = if form.remove.is_some() {
        StatusNameChange::Remove {
            kind,
            number: form.number,
        }
    } else {
        StatusNameChange::Set(StatusName {
            kind,
            number: form.number,
            label: form.label,
        })
    };
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || {
        loans.circulate(actor, CirculationCommand::ChangeStatusName(change))
    })
    .await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(_)) => vec![ok(t.get("item-status-saved"))],
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    names_page(&state, &session, statuses, (notices, Typed::Nothing)).await
}
