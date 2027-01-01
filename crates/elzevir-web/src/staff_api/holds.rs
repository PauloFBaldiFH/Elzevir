// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds for another system to read, place and change (docs/specs/operations/staff-api.md,
//! items 24 and 25). Each write is the command of the desk, sent by the account of the system.
//!
//! Koha: `Koha::REST::V1::Holds`.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::circulation_rules::{CirculationCommand, CirculationRefusal};
use elzevir_app::commands::WriteCommand;
use elzevir_app::desk_exceptions::{DeskException, GivenReason};
use elzevir_app::hold_queue::HoldMove;
use elzevir_app::hold_reasons::CancellationReasonId;
use elzevir_app::holds::{
    HoldCancellation, HoldExceptionRefusal, HoldLevel, HoldPickupChange, HoldRefused, HoldRequest,
    HoldSuspensionRequest, Suspension, SuspensionChange,
};
use elzevir_app::patrons::PatronCommand;
use elzevir_app::staff::StaffId;
use elzevir_app::staff_api_reads::{HoldLine, HoldState, HoldsAsked, ItemNamed, MOST_PER_PAGE};
use elzevir_app::system_accounts::Caller;
use elzevir_app::system_requests::Made;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::{Found, HoldId, HoldRefusal};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::fields::Lists;
use super::gate::OpenedPatrons;
use super::refusals::refused_as;
use super::unavailable;
use super::writes::{Asking, WriteFailed, asked, bad_request, not_found, seen};
use crate::AppState;
use crate::api::{PlacedFee, hold_reason};

const PENDING: &str = "pending";
const IN_TRANSIT: &str = "in_transit";
const WAITING: &str = "waiting";

/// A hold: of whom, on what and where it stands, and nothing of who the person is.
#[derive(Serialize)]
struct HoldJson {
    hold: i64,
    patron: i64,
    instance: i64,
    title: String,
    /// The Item it asks for, or that is set aside for it.
    item: Option<i64>,
    /// Whether only that Item serves.
    item_only: bool,
    pickup_id: i64,
    pickup: String,
    placed_on: String,
    starts_on: Option<String>,
    status: &'static str,
    position: u32,
    expires_on: Option<String>,
    suspended: bool,
    suspended_until: Option<String>,
}

impl From<HoldLine> for HoldJson {
    fn from(line: HoldLine) -> Self {
        let text = |day: Option<Date>| day.map(|day| day.to_string());
        Self {
            hold: line.id.0,
            patron: line.patron.0,
            instance: line.instance.0,
            title: line.title,
            item: line.item.map(|item| item.0),
            item_only: line.item_only,
            pickup_id: line.pickup.0,
            pickup: line.pickup_name,
            placed_on: line.placed_on.to_string(),
            starts_on: text(line.starts_on),
            status: match line.state {
                HoldState::Pending => PENDING,
                HoldState::SetAside(Found::InTransit) => IN_TRANSIT,
                HoldState::SetAside(Found::Waiting) => WAITING,
            },
            position: line.position,
            expires_on: text(line.expires_on),
            suspended: line.suspended.is_some(),
            suspended_until: match line.suspended {
                Some(Suspension::Until(day)) => Some(day.to_string()),
                Some(Suspension::Indefinite) | None => None,
            },
        }
    }
}

#[derive(Serialize)]
struct ListJson {
    total: u64,
    page: usize,
    has_next: bool,
    holds: Vec<HoldJson>,
}

/// Which holds of `GET /api/v1/staff/holds`: one of the first three at least.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ListAsked {
    patron: Option<i64>,
    instance: Option<i64>,
    pickup_id: Option<i64>,
    status: Option<String>,
    page: Option<usize>,
    per_page: Option<usize>,
}

impl ListAsked {
    fn holds(&self) -> Option<HoldsAsked> {
        let state = match self.status.as_deref() {
            None => None,
            Some(PENDING) => Some(HoldState::Pending),
            Some(IN_TRANSIT) => Some(HoldState::SetAside(Found::InTransit)),
            Some(WAITING) => Some(HoldState::SetAside(Found::Waiting)),
            Some(_) => return None,
        };
        let asked = HoldsAsked {
            hold: None,
            patron: self.patron.map(PatronId),
            instance: self.instance.map(InstanceId),
            pickup: self.pickup_id.map(BranchId),
            state,
        };
        let narrow = asked.patron.is_some() || asked.instance.is_some() || asked.pickup.is_some();
        narrow.then_some(asked)
    }
}

/// `GET /api/v1/staff/holds`: each patron of the page counts as one read in a list (item 27).
pub(super) async fn list(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    asked: Result<Query<ListAsked>, QueryRejection>,
) -> Response {
    let Ok(Query(asked)) = asked else {
        return bad_request();
    };
    let (page, limit) = (
        asked.page.unwrap_or(1),
        asked.per_page.unwrap_or(MOST_PER_PAGE),
    );
    let Some(holds) = asked.holds() else {
        return bad_request();
    };
    if page == 0 || limit == 0 || limit > MOST_PER_PAGE {
        return bad_request();
    }
    let (Some(api), Some(desk)) = (state.modules.staff_api().cloned(), state.patrons.clone())
    else {
        return not_found();
    };
    let actor = caller.staff;
    let offset = (page - 1).saturating_mul(limit);
    let read = tokio::task::spawn_blocking(move || {
        let found = (api.reads)
            .holds(actor, &holds, (offset, limit))
            .map_err(drop)?;
        let mut patrons: Vec<PatronId> = found.lines.iter().map(|line| line.patron).collect();
        patrons.sort_unstable();
        patrons.dedup();
        if !patrons.is_empty() {
            let viewed = PatronCommand::ViewListed {
                patrons: patrons.clone(),
            };
            desk.apply(actor, viewed).map_err(drop)?;
        }
        Ok::<_, ()>((found, patrons))
    });
    let Ok(Ok((found, patrons))) = read.await else {
        return unavailable();
    };
    let lines = offset.saturating_add(found.lines.len());
    let body = ListJson {
        total: found.total,
        page,
        has_next: found.total > u64::try_from(lines).unwrap_or(u64::MAX),
        holds: found.lines.into_iter().map(HoldJson::from).collect(),
    };
    about(Json(body).into_response(), patrons)
}

/// `response`, with whom it is about for the record of the call.
fn about(mut response: Response, patrons: Vec<PatronId>) -> Response {
    response.extensions_mut().insert(OpenedPatrons(patrons));
    response
}

/// An exception to what the rules refuse (item 25).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Except {
    /// The name of one of the library's reasons, asked for while it has any.
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    note: String,
}

/// The body of `POST /api/v1/staff/holds`: on a record or on an Item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Placing {
    patron: i64,
    #[serde(default)]
    instance: Option<i64>,
    #[serde(default)]
    item: Option<i64>,
    #[serde(default)]
    pickup_id: Option<i64>,
    #[serde(default)]
    pickup: Option<String>,
    #[serde(default)]
    first_day: Option<Date>,
    #[serde(default)]
    last_day: Option<Date>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    exception: Option<Except>,
}

/// A new hold.
#[derive(Serialize)]
struct PlacedJson {
    hold: i64,
    patron: i64,
    position: u32,
    pickup_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    fee: Option<PlacedFee>,
}

/// `POST /api/v1/staff/holds`.
pub(super) async fn place(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match placed(&state, &caller, &headers, &body).await {
        Ok(response) | Err(response) => response,
    }
}

async fn placed(
    state: &AppState,
    caller: &Caller,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Response, Response> {
    let text = std::str::from_utf8(body).map_err(|_| bad_request())?;
    let asked: Placing = asked(body).map_err(|answer| *answer)?;
    let asking =
        Asking::read(state, caller, headers, (super::HOLDS, text)).map_err(|answer| *answer)?;
    if let Some(made) = asking.earlier().await? {
        return Ok(created(&made));
    }
    let patron = seen(state, caller.staff, PatronId(asked.patron)).await?.id;
    let pickup = pickup(state, asked.pickup_id, asked.pickup.as_deref()).await?;
    let (barcode, level) = held(state, asked.instance, asked.item).await?;
    let exception = match asked.exception {
        Some(except) => Some(exception(state, except).await?),
        None => None,
    };
    let command = CirculationCommand::PlaceHold(HoldRequest {
        patron,
        barcode,
        level,
        pickup,
        from: asked.first_day,
        until: asked.last_day,
        note: asked.note,
        at: crate::circulation::now(state),
        by_patron: false,
        exception,
        // The key of the request already keeps one sent twice from placing two.
        send: None,
    });
    match asking.write(WriteCommand::Circulation(command)).await {
        Ok((_, made)) => Ok(created(&made)),
        Err(WriteFailed::Circulation(refusal)) => Err(refused(&refusal)),
        Err(WriteFailed::Refused(_)) => Err(not_found()),
        Err(WriteFailed::Answer(answer)) => Err(*answer),
    }
}

/// `201` with what was made, the same each time the same is asked.
fn created(made: &Made) -> Response {
    let Made::Hold {
        patron,
        hold,
        position,
        pickup,
        fee,
    } = made
    else {
        return unavailable();
    };
    let body = PlacedJson {
        hold: hold.0,
        patron: patron.0,
        position: *position,
        pickup_id: pickup.0,
        fee: fee.map(PlacedFee::from),
    };
    about(
        (StatusCode::CREATED, Json(body)).into_response(),
        vec![*patron],
    )
}

/// The pickup branch, by its number or its name.
async fn pickup(
    state: &AppState,
    id: Option<i64>,
    name: Option<&str>,
) -> Result<BranchId, Response> {
    let lists = Lists::read(state).await.map_err(|()| unavailable())?;
    match lists.branch(id, name) {
        Ok(Some(branch)) => Ok(branch),
        Ok(None) => Err(bad_request()),
        Err(problem) => Err(problem.answer(&lists)),
    }
}

/// The barcode that names what is held: of the Item, or of any Item of the record.
async fn held(
    state: &AppState,
    instance: Option<i64>,
    item: Option<i64>,
) -> Result<(String, HoldLevel), Response> {
    let Some(api) = state.modules.staff_api().cloned() else {
        return Err(not_found());
    };
    let (instance, item) = match (instance, item) {
        (Some(instance), None) => (Some(InstanceId(instance)), None),
        (None, Some(item)) => (None, Some(ItemId(item))),
        _ => return Err(bad_request()),
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let instance = match (instance, item) {
            (Some(instance), _) => Some(instance),
            (None, Some(item)) => {
                let found = api.reads.item(&ItemNamed::Id(item)).map_err(drop)?;
                found.map(|(instance, _)| instance)
            }
            (None, None) => None,
        };
        let Some(instance) = instance else {
            return Ok(None);
        };
        if api.reads.waiting(instance).map_err(drop)?.is_none() {
            return Ok(None);
        }
        let items = catalog.items(instance).map_err(drop)?;
        let barcode = items
            .into_iter()
            .filter(|one| item.is_none_or(|item| one.id == item))
            .find_map(|one| one.barcode);
        Ok::<_, ()>(Some(barcode))
    });
    let level = if item.is_some() {
        HoldLevel::Item
    } else {
        HoldLevel::Record
    };
    match read.await {
        Ok(Ok(Some(Some(barcode)))) => Ok((barcode, level)),
        // A record without an Item to fill it takes no hold, as at the desk.
        Ok(Ok(Some(None))) => Err(refused_as("unavailable")),
        Ok(Ok(None)) => Err(not_found()),
        Ok(Err(())) | Err(_) => Err(unavailable()),
    }
}

/// The exception, with the reason of the library's that has the name sent.
async fn exception(state: &AppState, except: Except) -> Result<DeskException, Response> {
    let reason = match except.reason {
        None => None,
        Some(name) => {
            let Some(settings) = state.circulation_settings.clone() else {
                return Err(unavailable());
            };
            let read = tokio::task::spawn_blocking(move || settings.exception_reasons()).await;
            let Ok(Ok(reasons)) = read else {
                return Err(unavailable());
            };
            let known = reasons.into_iter().find(|one| one.name == name.trim());
            let known = known.ok_or_else(|| refused_as("exception_reason"))?;
            Some(GivenReason {
                id: known.id,
                name: known.name,
            })
        }
    };
    Ok(DeskException {
        reason,
        note: except.note.trim().to_owned(),
        authorized_by: None,
    })
}

/// The code of a refusal: the one of the patron's own holds, and for what only the desk does,
/// one of its own.
fn refused(refusal: &CirculationRefusal) -> Response {
    let CirculationRefusal::Hold(refusal) = refusal else {
        return refused_as("not_allowed");
    };
    match refusal {
        HoldRefused::UnknownHold | HoldRefused::UnknownPatron | HoldRefused::UnknownBarcode => {
            not_found()
        }
        HoldRefused::Exception(HoldExceptionRefusal::Needed(rule)) => {
            excepted(*rule, Some("possible"))
        }
        HoldRefused::Exception(HoldExceptionRefusal::NotPermitted(rule)) => {
            excepted(*rule, Some("not_permitted"))
        }
        HoldRefused::Exception(HoldExceptionRefusal::Reason(_)) => refused_as("exception_reason"),
        HoldRefused::UnknownReason | HoldRefused::MoveReason(_) => refused_as("reason"),
        HoldRefused::Move(_) => refused_as("position"),
        HoldRefused::Rules(rule) => excepted(*rule, None),
        other => refused_as(hold_reason(other)),
    }
}

/// What decided `refusal`, when it was one choice or one circulation rule of the library.
const fn decided_by(refusal: &HoldRefusal) -> Option<&'static str> {
    match refusal {
        HoldRefusal::DebtLimit { .. } => Some("circulation.debt.hold_debt_limit"),
        HoldRefusal::HoldLimit { .. } => Some("circulation.holds.total_holds_limit"),
        HoldRefusal::Expired => Some("circulation.enrolment.expired_patron_may_not"),
        HoldRefusal::Damaged => Some("circulation.holds.holds_on_damaged_items"),
        HoldRefusal::AlreadyLent => Some("circulation.holds.holds_on_own_loans"),
        HoldRefusal::TitleAtPickup => Some("circulation.holds.pickup_where_on_shelf"),
        HoldRefusal::TooManyHoldsForThisRecord { .. } => Some("circulation_rules.holds_per_record"),
        HoldRefusal::TooManyReservesToday { .. } => Some("circulation_rules.holds_per_day"),
        HoldRefusal::NotReservable | HoldRefusal::BranchNotInHoldGroup => {
            Some("circulation_rules.holdallowed")
        }
        HoldRefusal::PickupNotInHoldGroup => Some("circulation_rules.hold_fulfillment_policy"),
        HoldRefusal::OnShelf | HoldRefusal::OtherOnShelf => Some("circulation_rules.onshelfholds"),
        _ => None,
    }
}

/// What the rules refuse; when an exception would pass it, whether this account may open one.
fn excepted(rule: HoldRefusal, exception: Option<&'static str>) -> Response {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
        reason: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        exception: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rule: Option<&'static str>,
    }
    let body = Body {
        error: "refused",
        reason: hold_reason(&HoldRefused::Rules(rule)),
        exception,
        rule: decided_by(&rule),
    };
    (StatusCode::CONFLICT, Json(body)).into_response()
}

/// The hold of `id`, when the account sees its patron.
async fn found(state: &AppState, actor: StaffId, id: &str) -> Result<HoldLine, Response> {
    let hold = id.parse().map(HoldId).map_err(|_| not_found())?;
    let Some(api) = state.modules.staff_api().cloned() else {
        return Err(not_found());
    };
    let asked = HoldsAsked {
        hold: Some(hold),
        ..HoldsAsked::default()
    };
    match tokio::task::spawn_blocking(move || api.reads.holds(actor, &asked, (0, 1))).await {
        Ok(Ok(found)) => found.lines.into_iter().next().ok_or_else(not_found),
        Ok(Err(_)) | Err(_) => Err(unavailable()),
    }
}

/// `204` once `command` of a hold of `patron` is done.
async fn done(
    state: &AppState,
    actor: StaffId,
    patron: PatronId,
    command: CirculationCommand,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    match tokio::task::spawn_blocking(move || desk.circulate(actor, command)).await {
        Ok(Ok(_)) => about(StatusCode::NO_CONTENT.into_response(), vec![patron]),
        Ok(Err(CirculationDeskError::Refused(refusal))) => refused(&refusal),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// The body of `PUT /api/v1/staff/holds/{id}/suspension`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Suspending {
    #[serde(default)]
    until: Option<Date>,
}

/// `PUT /api/v1/staff/holds/{id}/suspension`.
pub(super) async fn suspend(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let Ok(Suspending { until }) = asked(&body) else {
        return bad_request();
    };
    let suspension = until.map_or(Suspension::Indefinite, Suspension::Until);
    suspension_of(&state, &caller, &id, SuspensionChange::Suspend(suspension)).await
}

/// `DELETE /api/v1/staff/holds/{id}/suspension`.
pub(super) async fn resume(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Response {
    suspension_of(&state, &caller, &id, SuspensionChange::Resume).await
}

async fn suspension_of(
    state: &AppState,
    caller: &Caller,
    id: &str,
    change: SuspensionChange,
) -> Response {
    let line = match found(state, caller.staff, id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    let command = CirculationCommand::SuspendHold(HoldSuspensionRequest {
        patron: line.patron,
        hold: line.id,
        change,
    });
    done(state, caller.staff, line.patron, command).await
}

/// The body of `PUT /api/v1/staff/holds/{id}/pickup`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickingUp {
    #[serde(default)]
    pickup_id: Option<i64>,
    #[serde(default)]
    pickup: Option<String>,
}

/// `PUT /api/v1/staff/holds/{id}/pickup`.
pub(super) async fn move_pickup(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let Ok(asked) = asked::<PickingUp>(&body) else {
        return bad_request();
    };
    let line = match found(&state, caller.staff, &id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    let pickup = match pickup(&state, asked.pickup_id, asked.pickup.as_deref()).await {
        Ok(pickup) => pickup,
        Err(response) => return response,
    };
    let command = CirculationCommand::ChangeHoldPickup(HoldPickupChange {
        patron: line.patron,
        hold: line.id,
        pickup,
        at: crate::circulation::now(&state),
    });
    done(&state, caller.staff, line.patron, command).await
}

/// The body of `PUT /api/v1/staff/holds/{id}/position`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Moving {
    position: u32,
    reason: String,
}

/// `PUT /api/v1/staff/holds/{id}/position`.
pub(super) async fn move_in_queue(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let Ok(Moving { position, reason }) = asked(&body) else {
        return bad_request();
    };
    let line = match found(&state, caller.staff, &id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    let command = CirculationCommand::MoveHold(HoldMove {
        hold: line.id,
        from: line.position,
        to: position,
        reason: reason.trim().to_owned(),
    });
    done(&state, caller.staff, line.patron, command).await
}

/// Why a hold is cancelled, by the name of one of the library's reasons.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Cancelling {
    reason: Option<String>,
}

/// `DELETE /api/v1/staff/holds/{id}`.
pub(super) async fn cancel(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    asked: Result<Query<Cancelling>, QueryRejection>,
) -> Response {
    let Ok(Query(Cancelling { reason })) = asked else {
        return bad_request();
    };
    let line = match found(&state, caller.staff, &id).await {
        Ok(line) => line,
        Err(response) => return response,
    };
    let reason = match reason {
        None => None,
        Some(name) => match cancellation_reason(&state, name).await {
            Ok(reason) => Some(reason),
            Err(response) => return response,
        },
    };
    let command = CirculationCommand::CancelHold(HoldCancellation {
        patron: line.patron,
        hold: line.id,
        at: crate::circulation::now(&state),
        by_patron: false,
        reason,
    });
    done(&state, caller.staff, line.patron, command).await
}

async fn cancellation_reason(
    state: &AppState,
    name: String,
) -> Result<CancellationReasonId, Response> {
    let Some(desk) = state.loans.clone() else {
        return Err(not_found());
    };
    let read = tokio::task::spawn_blocking(move || desk.cancellation_reasons()).await;
    let Ok(Ok(reasons)) = read else {
        return Err(unavailable());
    };
    let known = reasons.into_iter().find(|one| one.name == name.trim());
    known
        .map(|reason| reason.id)
        .ok_or_else(|| refused_as("reason"))
}

#[cfg(test)]
mod tests {
    use elzevir_data::RuleKind;

    use super::*;

    const CHOICES: &str = include_str!("../../../../data/elzevir/policy-choices.json");

    #[test]
    fn what_decided_is_a_choice_or_a_rule_that_exists() {
        let (limit, owed) = (1, elzevir_domain::catalog::Money(0));
        for refusal in [
            HoldRefusal::DebtLimit { owed, limit: owed },
            HoldRefusal::HoldLimit { limit },
            HoldRefusal::Expired,
            HoldRefusal::Damaged,
            HoldRefusal::AlreadyLent,
            HoldRefusal::TitleAtPickup,
            HoldRefusal::TooManyHoldsForThisRecord { limit },
            HoldRefusal::TooManyReservesToday { limit },
            HoldRefusal::NotReservable,
            HoldRefusal::PickupNotInHoldGroup,
            HoldRefusal::OnShelf,
        ] {
            let key = decided_by(&refusal).unwrap();
            let known = match key.strip_prefix("circulation_rules.") {
                Some(rule) => RuleKind::from_koha_name(rule).is_some(),
                None => CHOICES.contains(&format!("\"key\": \"{key}\"")),
            };
            assert!(known, "{key}");
        }
        // Two rules allow any number of holds, so neither is named.
        assert_eq!(decided_by(&HoldRefusal::TooManyReserves { limit }), None);
    }
}
