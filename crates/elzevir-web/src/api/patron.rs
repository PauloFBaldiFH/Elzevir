// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's account through the API, with bearer tokens (docs/specs/opac/api.md,
//! items 8 to 17).
//!
//! The token is a session like the OPAC's, kept in its own store: it travels in the
//! `Authorization` header and never in a cookie, so no anti-forgery token is needed.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::{AccountLine, LineKind};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::hold_requests::AnyEditionRefusal;
use elzevir_app::holds::{
    GivingUp, HoldCancellation, HoldCancellationRequest, HoldId, HoldLevel, HoldPickupChange,
    HoldRefused, HoldRequest, HoldSuspensionRequest, PatronHold, PickupChangeRefusal, Suspension,
    SuspensionChange,
};
use elzevir_app::loan_notes::{LoanNote, LoanNoteRefusal};
use elzevir_app::loans::{LoanDesk, PatronLoan, RenewRequest};
use elzevir_app::opac;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::patrons::ReadingHistory;
use elzevir_app::recalls::RowRecall;
use elzevir_app::restrictions::{HeldRestriction, RestrictionCause};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::hold::{Found, HoldRefusal};
use elzevir_domain::hold_days::HoldDaysRefusal;
use elzevir_domain::hold_fee::HoldFeeDue;
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::suspension::{RestrictionKind, SuspensionEnd};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::error;
use super::recalls::RecallJson;
use crate::AppState;
use crate::circulation::now;
use crate::opac_account::refusal_code;
use crate::patron_login::{NotSignedIn, PATRON_IDLE, checked, visitor};

/// What the request brings in the `Authorization` header.
pub(crate) fn bearer_text(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

/// The token of the request and the patron behind it, while the token lives.
pub(crate) fn bearer(state: &AppState, headers: &HeaderMap) -> Option<(String, PatronIdentity)> {
    let token = bearer_text(headers)?;
    let live = state.inner.api_tokens.touch(token)?;
    Some((token.to_owned(), live.identity))
}

pub(crate) fn unauthorized() -> Response {
    let mut response = error(StatusCode::UNAUTHORIZED, "unauthorized");
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// Answers with a patron's data are never stored by a cache (item 12).
pub(super) fn private<T: Serialize>(status: StatusCode, body: &T) -> Response {
    let mut response = (status, Json(body)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn no_content() -> Response {
    empty(StatusCode::NO_CONTENT)
}

/// The request is kept, and the staff act on it later.
fn accepted() -> Response {
    empty(StatusCode::ACCEPTED)
}

fn empty(status: StatusCode) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn unavailable() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

pub(super) fn bad_request() -> Response {
    error(StatusCode::BAD_REQUEST, "bad_request")
}

/// A refusal of circulation: `{"error": "refused", "reason": code}` (item 17).
pub(super) fn refused(reason: &'static str) -> Response {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
        reason: &'static str,
    }
    (
        StatusCode::CONFLICT,
        Json(Body {
            error: "refused",
            reason,
        }),
    )
        .into_response()
}

pub(super) fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found")
}

/// Body of a token request.
#[derive(Deserialize)]
pub(crate) struct Credentials {
    card: String,
    password: String,
}

#[derive(Serialize)]
struct Issued {
    token: String,
    expires_in: u64,
}

/// `POST /api/v1/patron/tokens` (items 8, 9 and 13).
pub(crate) async fn issue(
    State(state): State<AppState>,
    parts: Parts,
    body: Result<Json<Credentials>, JsonRejection>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return not_found();
    };
    let Ok(Json(credentials)) = body else {
        return bad_request();
    };
    let card = credentials.card.trim();
    let from = visitor(&parts);
    let identity = match checked(&state, card, credentials.password, from).await {
        Ok(identity) => identity,
        Err(NotSignedIn::Locked) => return error(StatusCode::TOO_MANY_REQUESTS, "locked"),
        Err(NotSignedIn::Invalid) => return unauthorized(),
        Err(NotSignedIn::Unavailable) => return unavailable(),
    };
    let patron = identity.id;
    let Ok(token) = state.inner.api_tokens.start(identity) else {
        return unavailable();
    };
    let day = crate::patrons::today(&state);
    // A day that cannot be written is given up: a busy store does not keep a patron out.
    let _unnoted = tokio::task::spawn_blocking(move || {
        accounts.note_activity(patron, Activity::ApiVerify, day)
    })
    .await;
    private(
        StatusCode::CREATED,
        &Issued {
            token,
            expires_in: PATRON_IDLE.as_secs(),
        },
    )
}

/// `DELETE /api/v1/patron/tokens/current` (item 11).
pub(crate) async fn revoke(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some((token, _)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    state.inner.api_tokens.end(&token);
    no_content()
}

#[derive(Serialize)]
struct AccountJson {
    name: String,
    card: String,
    branch: String,
    category: String,
    expires: String,
    restrictions: Vec<Restriction>,
    owed: i64,
    keeps_history: bool,
}

#[derive(Serialize)]
struct Restriction {
    kind: &'static str,
    /// The day it ends; `null` when only the staff lift it.
    until: Option<String>,
    /// What the staff wrote for the patron on a restriction they placed; never the staff's
    /// own reason.
    message: Option<String>,
}

/// A restriction as the patron's application reads it.
fn restriction(held: HeldRestriction) -> Restriction {
    let (kind, message) = match held.cause {
        RestrictionCause::Rule(made) => (
            match made.kind {
                RestrictionKind::Suspension => "suspension",
                RestrictionKind::Overdues => "overdues",
                RestrictionKind::FailedNotice => "failed_notice",
            },
            None,
        ),
        RestrictionCause::Staff(placed) => ("staff", placed.patron_text),
        RestrictionCause::Closing(_) => ("closing", None),
    };
    Restriction {
        kind,
        until: match held.end {
            SuspensionEnd::Day(day) => Some(day.to_string()),
            SuspensionEnd::WhenLifted => None,
        },
        message,
    }
}

/// `GET /api/v1/patron/account` (item 14).
pub(crate) async fn account(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return not_found();
    };
    let Some((token, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let desk = state.loans.clone();
    let today = now(&state).date();
    let read = tokio::task::spawn_blocking(move || {
        let Some(account) = accounts.account(patron.id).map_err(drop)? else {
            return Ok(None);
        };
        let (restrictions, owed) = match desk {
            Some(desk) => (
                desk.restrictions(patron.id, today).map_err(drop)?,
                desk.owed(patron.id).map_err(drop)?.0,
            ),
            None => (Vec::new(), 0),
        };
        Ok::<_, ()>(Some(AccountJson {
            name: account.name,
            card: account.cardnumber,
            branch: account.branch_name,
            category: account.category_name,
            expires: account.expires.to_string(),
            restrictions: restrictions.into_iter().map(restriction).collect(),
            owed,
            keeps_history: account.reading_history == ReadingHistory::Kept,
        }))
    })
    .await;
    match read {
        Ok(Ok(Some(account))) => private(StatusCode::OK, &account),
        // The patron was removed after the token was issued.
        Ok(Ok(None)) => {
            state.inner.api_tokens.end(&token);
            unauthorized()
        }
        Ok(Err(())) | Err(_) => unavailable(),
    }
}

/// Reads with the patron's desk off the async runtime, and answers with `shape` of it.
async fn read_own<T, B, R>(
    state: &AppState,
    headers: &HeaderMap,
    read: R,
    shape: fn(T) -> B,
) -> Response
where
    T: Send + 'static,
    B: Serialize,
    R: FnOnce(&dyn LoanDesk, PatronId) -> Result<Vec<T>, CirculationDeskError> + Send + 'static,
{
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(state, headers) else {
        return unauthorized();
    };
    let patron = patron.id;
    match tokio::task::spawn_blocking(move || read(desk.as_ref(), patron)).await {
        Ok(Ok(rows)) => {
            let rows: Vec<B> = rows.into_iter().map(shape).collect();
            private(StatusCode::OK, &rows)
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

#[derive(Serialize)]
struct LoanJson {
    item: i64,
    title: String,
    call_number: Option<String>,
    branch: String,
    due: String,
    due_at: String,
    renewals: u32,
    renewals_left: u32,
    /// What renewing it would cost, in cents; absent when nothing
    /// (docs/specs/circulation/rental-fees.md, item 10).
    #[serde(skip_serializing_if = "Option::is_none")]
    renewal_fee: Option<i64>,
    on_site: bool,
    /// Whether somebody waits for it and it was asked back (recall.md, item 34).
    asked_back: bool,
    note: Option<NoteJson>,
}

/// The patron's note about a loan.
#[derive(Serialize)]
struct NoteJson {
    text: String,
    written_at: String,
}

fn loan_json(loan: PatronLoan, notes: &[(ItemId, LoanNote)]) -> LoanJson {
    LoanJson {
        note: notes
            .iter()
            .find(|(item, _)| *item == loan.item)
            .map(|(_, note)| NoteJson {
                text: note.text.clone(),
                written_at: note.at.to_string(),
            }),
        item: loan.item.0,
        title: loan.title,
        call_number: loan.call_number,
        branch: loan.branch_name,
        due: loan.due.date().to_string(),
        due_at: loan.due.timestamp().to_string(),
        renewals: loan.renewals,
        renewals_left: loan.renewals_left,
        renewal_fee: loan.renewal_fee.map(|fee| fee.0),
        on_site: loan.on_site,
        asked_back: loan.recalled_from.is_some(),
    }
}

/// `GET /api/v1/patron/loans` (item 15).
pub(crate) async fn loans(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let notes = state.loan_words.notes.clone();
    let at = now(&state);
    read_own(
        &state,
        &headers,
        move |desk, patron| {
            let written = match notes {
                Some(notes) if notes.taken()? => notes.of_patron(patron)?,
                _ => Vec::new(),
            };
            let loans = desk.loans_with_fees(patron, None, &at)?;
            Ok(loans
                .into_iter()
                .map(|loan| loan_json(loan, &written))
                .collect())
        },
        std::convert::identity,
    )
    .await
}

/// Body of a note about a loan.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoteBody {
    text: String,
}

/// `PUT /api/v1/patron/loans/{item}/note` (item 17b): the patron's note about a loan of
/// their own; an empty text removes it.
pub(crate) async fn write_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item): Path<String>,
    body: Result<Json<NoteBody>, JsonRejection>,
) -> Response {
    let Some(notes) = state.loan_words.notes.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let Ok(item) = item.parse::<i64>() else {
        return not_found();
    };
    let Ok(Json(body)) = body else {
        return bad_request();
    };
    let at = now(&state);
    let written = tokio::task::spawn_blocking(move || {
        notes.write_note(patron.id, ItemId(item), &body.text, at)
    });
    match written.await {
        Ok(Ok(_)) => no_content(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::LoanNote(refusal)))) => {
            match refusal {
                LoanNoteRefusal::Off => refused("not_allowed"),
                LoanNoteRefusal::TooLong { .. } => refused("too_long"),
                _ => not_found(),
            }
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

#[derive(Serialize)]
struct DebtJson {
    date: String,
    kind: String,
    amount: i64,
    outstanding: i64,
    reason: Option<String>,
}

fn debt_json(line: AccountLine) -> DebtJson {
    DebtJson {
        date: line.day.to_string(),
        kind: match line.kind {
            LineKind::Debit(debit) => debit.code(),
            LineKind::Credit(credit) => credit.code(),
        }
        .to_ascii_lowercase(),
        amount: line.amount.0,
        outstanding: line.outstanding.0,
        reason: line.reason,
    }
}

/// `GET /api/v1/patron/debts` (item 15).
pub(crate) async fn debts(State(state): State<AppState>, headers: HeaderMap) -> Response {
    read_own(
        &state,
        &headers,
        |desk, patron| desk.account(patron),
        debt_json,
    )
    .await
}

#[derive(Serialize)]
struct HoldJson {
    hold: i64,
    title: String,
    pickup: String,
    placed_on: String,
    starts_on: Option<String>,
    status: &'static str,
    position: u32,
    expires_on: Option<String>,
    suspended: bool,
    suspended_until: Option<String>,
    cancellation: &'static str,
    pickup_may_change: bool,
    note: Option<String>,
    request: Option<i64>,
    /// The volume it asks for (docs/specs/circulation/volume-holds.md, item 15).
    volume: Option<String>,
    recall: Option<RecallJson>,
}

fn hold_json((hold, recall): (PatronHold, Option<RowRecall>)) -> HoldJson {
    HoldJson {
        hold: hold.id.0,
        title: hold.title,
        pickup: hold.pickup,
        placed_on: hold.placed_on.to_string(),
        starts_on: hold.starts_on.map(|day| day.to_string()),
        status: match hold.found {
            Some(Found::Waiting) => "waiting",
            Some(Found::InTransit) => "in_transit",
            None => "pending",
        },
        position: hold.priority,
        expires_on: hold.expires_on.map(|day| day.to_string()),
        suspended: hold.suspended.is_some(),
        suspended_until: match hold.suspended {
            Some(Suspension::Until(day)) => Some(day.to_string()),
            Some(Suspension::Indefinite) | None => None,
        },
        cancellation: match hold.giving_up {
            GivingUp::Cancel => "cancel",
            GivingUp::Ask => "request",
            GivingUp::Asked => "requested",
            GivingUp::AtTheDesk => "desk",
        },
        pickup_may_change: hold.pickup_may_change,
        note: hold.note,
        request: hold.request.map(|request| request.0),
        volume: hold.volume,
        recall: recall.map(RecallJson::from),
    }
}

/// `GET /api/v1/patron/holds` (item 16), with the notes where the library lets patrons write
/// one.
pub(crate) async fn holds(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Ok(policy) = crate::policy_in_force::read(&state).await else {
        return unavailable();
    };
    let shape = if policy.patron_hold_notes().value {
        hold_json
    } else {
        |(hold, recall)| hold_json((PatronHold { note: None, ..hold }, recall))
    };
    let at = now(&state);
    let recalls = state.modules.has_recalls();
    read_own(
        &state,
        &headers,
        move |desk, patron| {
            let mut asked = if recalls {
                desk.patron_recalls(patron, &at)?
            } else {
                BTreeMap::new()
            };
            let holds = desk.holds(patron, at.date())?.into_iter();
            Ok(holds
                .map(|hold| {
                    let recall = asked.remove(&hold.id);
                    (hold, recall)
                })
                .collect())
        },
        shape,
    )
    .await
}

/// Body of a hold request.
#[derive(Deserialize)]
pub(crate) struct HoldBody {
    instance: i64,
    /// The pickup branch; not read where the library chooses it (holds.md, item 5a).
    #[serde(default)]
    pickup: Option<i64>,
    /// The Item chosen; absent for the next Item available (`opacitemholds`).
    #[serde(default)]
    item: Option<i64>,
    /// An Item of the volume wanted, for any Item of that volume; never beside `item`.
    #[serde(default)]
    volume_of: Option<i64>,
    /// The day it enters the queue (holds.md, item 3b).
    #[serde(default)]
    first_day: Option<Date>,
    /// The last day the patron still wants it (holds.md, item 9a).
    #[serde(default)]
    last_day: Option<Date>,
    /// What the patron wrote for the library (holds.md, item 7a).
    #[serde(default)]
    note: Option<String>,
}

#[derive(Serialize)]
struct Placed {
    hold: i64,
    position: u32,
    /// The name of the pickup branch.
    pickup: String,
    /// Absent when the hold has none (docs/specs/circulation/hold-fees.md, item 12).
    #[serde(skip_serializing_if = "Option::is_none")]
    fee: Option<PlacedFee>,
}

/// What the hold costs, in cents, and when it goes to the account.
#[derive(Serialize)]
pub(crate) struct PlacedFee {
    amount: i64,
    charged: &'static str,
}

impl From<(HoldFeeDue, Money)> for PlacedFee {
    fn from((due, amount): (HoldFeeDue, Money)) -> Self {
        Self {
            amount: amount.0,
            charged: match due {
                HoldFeeDue::Now => "now",
                HoldFeeDue::AtPickup => "at_pickup",
            },
        }
    }
}

/// The code of a hold refusal (item 16), in the groups the OPAC tells apart.
pub(crate) const fn hold_reason(refusal: &HoldRefused) -> &'static str {
    match refusal {
        // Setting aside is the desk's; its refusals never reach a patron.
        HoldRefused::UnknownPatron
        // The API has no form to send twice.
        | HoldRefused::AlreadySent
        | HoldRefused::UnknownBarcode
        | HoldRefused::WrongItem
        | HoldRefused::OfPartner
        | HoldRefused::ItemOnLoan
        | HoldRefused::ItemForAnother
        | HoldRefused::ItemWithdrawn
        | HoldRefused::ItemLost
        | HoldRefused::ItemOutOfUse
        | HoldRefused::OtherEdition
        // The list of waiting holds and the order of a queue are the desk's too.
        | HoldRefused::Move(_)
        | HoldRefused::MoveReason(_)
        // Only the staff open an exception.
        | HoldRefused::Exception(_)
        | HoldRefused::TooManyAtOnce { .. }
        | HoldRefused::NoWaitingHold
        | HoldRefused::NotPastLastDay(_) => "unavailable",
        HoldRefused::NoVolumes => "volume",
        HoldRefused::Days(
            HoldDaysRefusal::LastDayPast(_)
            | HoldDaysRefusal::LastBeforeFirst { .. }
            | HoldDaysRefusal::LastDayMissing,
        ) => "last_day",
        HoldRefused::Days(
            HoldDaysRefusal::FirstDayPast(_)
            | HoldDaysRefusal::LaterDayNotAllowed
            | HoldDaysRefusal::FirstDayMissing,
        ) => "first_day",
        HoldRefused::Note(_) => "note",
        HoldRefused::UnknownBranch
        | HoldRefused::NoPickupThere
        | HoldRefused::Rules(HoldRefusal::PickupNotValid | HoldRefusal::CannotBeTransferred) => {
            "pickup"
        }
        // A patron gives no reason; a reason that is gone reads as the hold being gone.
        HoldRefused::UnknownHold | HoldRefused::UnknownReason | HoldRefused::NotInRequest => {
            "unknown_hold"
        }
        HoldRefused::AnyEdition(refusal) => match refusal {
            AnyEditionRefusal::Off => "not_allowed",
            AnyEditionRefusal::Serial | AnyEditionRefusal::InParts => "in_parts",
            AnyEditionRefusal::TooFew { .. } => "too_few_editions",
        },
        HoldRefused::SetAside
        | HoldRefused::NotSetAside
        | HoldRefused::SuspendSetAside
        | HoldRefused::PickupChange(PickupChangeRefusal::Waiting) => "set_aside",
        HoldRefused::PickupChange(PickupChangeRefusal::NotAllowed) => "not_allowed",
        HoldRefused::Rules(refusal) => match refusal {
            HoldRefusal::Expired => "expired",
            HoldRefusal::Restricted => "restricted",
            HoldRefusal::DebtLimit { .. } => "debt",
            HoldRefusal::ItemAlreadyOnHold | HoldRefusal::TooManyHoldsForThisRecord { .. } => {
                "already_held"
            }
            HoldRefusal::HoldLimit { .. }
            | HoldRefusal::TooManyReservesToday { .. }
            | HoldRefusal::TooManyReserves { .. } => "too_many",
            HoldRefusal::OnShelf | HoldRefusal::OtherOnShelf => "on_shelf",
            HoldRefusal::ItemChoiceNotAllowed => "item_not_allowed",
            HoldRefusal::ItemChoiceRequired => "item_required",
            HoldRefusal::AlreadyLent => "already_on_loan",
            HoldRefusal::TooYoung { .. } => "too_young",
            HoldRefusal::TitleAtPickup => "on_shelf_at_pickup",
            _ => "not_allowed",
        },
    }
}

/// The name of a branch.
fn branch_name(
    catalog: &dyn elzevir_app::catalog::CatalogReader,
    branch: BranchId,
) -> Result<String, ()> {
    let codes = catalog.codes().map_err(drop)?;
    let named = codes.branches.into_iter().find(|named| named.id == branch);
    named.map(|named| named.name).ok_or(())
}

/// `POST /api/v1/patron/holds` (item 16).
pub(crate) async fn place_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<HoldBody>, JsonRejection>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    if !state.inner.i18n.portal().holds {
        return refused("not_offered");
    }
    let patron = patron.id;
    let Ok(Json(body)) = body else {
        return bad_request();
    };
    let library_chooses = match crate::policy_in_force::read(&state).await {
        Ok(policy) => !policy.patrons_choose_pickup().value,
        Err(_) => return unavailable(),
    };
    if (body.pickup.is_none() && !library_chooses)
        || (body.item.is_some() && body.volume_of.is_some())
    {
        return bad_request();
    }
    let at = now(&state);
    let placed = tokio::task::spawn_blocking(move || {
        let catalog = &*state.inner.opac.catalog;
        let sight = crate::opac_rules::sight_of(&state, crate::opac_rules::Viewer::patron(patron));
        let asked = InstanceId(body.instance);
        let Some(page) = opac::standing_record(catalog, asked, sight).map_err(drop)? else {
            return Ok(None);
        };
        // A record hold names the record through any of its Items, as on the OPAC; an Item
        // hold names the Item chosen, which must be the record's.
        let (chosen, one) = match body.volume_of {
            Some(item) => (Some(item), HoldLevel::Volume),
            None => (body.item, HoldLevel::Item),
        };
        let asked = match chosen {
            None => page
                .items
                .into_iter()
                .find_map(|item| item.barcode)
                .map(|barcode| (barcode, HoldLevel::Record)),
            Some(chosen) => page
                .items
                .into_iter()
                .find(|item| item.id.0 == chosen)
                .and_then(|item| item.barcode)
                .map(|barcode| (barcode, one)),
        };
        let Some((barcode, level)) = asked else {
            return Ok(Some(Err("unavailable")));
        };
        let pickup = if library_chooses {
            crate::opac_holds::own_branch(&state, patron)?.id
        } else {
            BranchId(body.pickup.ok_or(())?)
        };
        let command = CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode,
            level,
            pickup,
            from: body.first_day,
            until: body.last_day,
            note: body.note,
            at,
            send: None,
            by_patron: true,
        });
        Ok::<_, ()>(Some(match desk.patron_hold(command) {
            Ok(CirculationOutput::HoldPlaced(placed)) => {
                let pickup = branch_name(catalog, placed.pickup)?;
                Ok((placed, pickup))
            }
            Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal))) => {
                Err(hold_reason(&refusal))
            }
            Ok(_) | Err(_) => return Err(()),
        }))
    })
    .await;
    match placed {
        Ok(Ok(Some(Ok((placed, pickup))))) => private(
            StatusCode::CREATED,
            &Placed {
                hold: placed.hold.0,
                position: placed.priority,
                pickup,
                fee: placed.fee.map(PlacedFee::from),
            },
        ),
        Ok(Ok(Some(Err(reason)))) => refused(reason),
        Ok(Ok(None)) => error(StatusCode::NOT_FOUND, "not_found"),
        Ok(Err(())) | Err(_) => unavailable(),
    }
}

/// `DELETE /api/v1/patron/holds/{id}` (item 16).
pub(crate) async fn cancel_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let patron = patron.id;
    let Ok(hold) = hold.parse::<i64>() else {
        return not_found();
    };
    let hold = HoldId(hold);
    let at = now(&state);
    let done = tokio::task::spawn_blocking(move || {
        let cancel = HoldCancellation {
            patron,
            hold,
            at: at.clone(),
            by_patron: true,
            reason: None,
        };
        match desk.patron_hold(CirculationCommand::CancelHold(cancel)) {
            // A hold waiting for pickup is asked about instead, where the rule lets the
            // patron ask (holds.md, items 41 to 43).
            Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::SetAside))) => {
                desk.patron_hold(CirculationCommand::RequestHoldCancellation(
                    HoldCancellationRequest {
                        at_terminal: false,
                        patron,
                        hold,
                        at,
                    },
                ))
            }
            done => done,
        }
    });
    match done.await {
        Ok(Ok(CirculationOutput::HoldCancellationRequested)) => accepted(),
        Ok(Ok(_)) => no_content(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::SetAside)))) => {
            refused("set_aside")
        }
        // Someone else's hold, or one already gone.
        Ok(Err(CirculationDeskError::Refused(_))) => error(StatusCode::NOT_FOUND, "not_found"),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

#[derive(Serialize)]
struct RenewedJson {
    item: i64,
    due: String,
    due_at: String,
    renewals: u32,
    /// What it cost, in cents; absent when nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    fee: Option<i64>,
}

/// `POST /api/v1/patron/loans/{item}/renewal` (item 17): only a loan of the patron's own,
/// found among their loans, so that another patron's Item is `not_found`.
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item): Path<String>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    if !state.inner.i18n.portal().renewals {
        return refused("not_offered");
    }
    let patron = patron.id;
    let Ok(item) = item.parse::<i64>().map(ItemId) else {
        return not_found();
    };
    let at = now(&state);
    let done = tokio::task::spawn_blocking(move || {
        let loans = desk.loans(patron, None, at.date())?;
        let Some(loan) = loans.into_iter().find(|loan| loan.item == item) else {
            return Ok(None);
        };
        let request = RenewRequest {
            barcode: loan.barcode,
            override_limit: false,
            exception: None,
            desk: None,
            at,
            by_patron: Some(patron),
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: true,
            chosen_due: None,
        };
        desk.renew_own(patron, request).map(Some)
    })
    .await;
    match done {
        Ok(Ok(Some(renewed))) => private(
            StatusCode::OK,
            &RenewedJson {
                item: item.0,
                due: renewed.due.date().to_string(),
                due_at: renewed.due.timestamp().to_string(),
                renewals: renewed.renewals,
                fee: renewed.rental.total().map(|fee| fee.0),
            },
        ),
        Ok(Ok(None)) => error(StatusCode::NOT_FOUND, "not_found"),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Renew(refusal)))) => {
            refused(refusal_code(&refusal))
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// Body of a suspension: the day it ends, or none.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuspensionBody {
    /// `YYYY-MM-DD`.
    #[serde(default)]
    until: Option<String>,
}

/// `PUT /api/v1/patron/holds/{id}/suspension` (item 16a): suspends a hold of the patron's
/// own not yet set aside, until a day or not.
pub(crate) async fn suspend_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
    body: Result<Json<SuspensionBody>, JsonRejection>,
) -> Response {
    let (patron, hold) = match suspension_target(&state, &headers, &hold).await {
        Ok(Some(target)) => target,
        Ok(None) => return suspension_denied(&state, &headers),
        Err(_) => return unavailable(),
    };
    let Ok(Json(body)) = body else {
        return bad_request();
    };
    let suspension = match body.until.as_deref().map(str::parse) {
        None => Suspension::Indefinite,
        Some(Ok(day)) => Suspension::Until(day),
        Some(Err(_)) => return bad_request(),
    };
    change_suspension(&state, patron, hold, SuspensionChange::Suspend(suspension)).await
}

/// `DELETE /api/v1/patron/holds/{id}/suspension` (item 16a): resumes a hold of the
/// patron's own.
pub(crate) async fn resume_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
) -> Response {
    let (patron, hold) = match suspension_target(&state, &headers, &hold).await {
        Ok(Some(target)) => target,
        Ok(None) => return suspension_denied(&state, &headers),
        Err(_) => return unavailable(),
    };
    change_suspension(&state, patron, hold, SuspensionChange::Resume).await
}

/// The patron and the hold of a suspension request, when the token is good, the library
/// lets patrons suspend and the id is a number; the error is a policy that cannot be read.
async fn suspension_target(
    state: &AppState,
    headers: &HeaderMap,
    hold: &str,
) -> Result<Option<(PatronId, HoldId)>, StatusCode> {
    if state.loans.is_none() {
        return Ok(None);
    }
    let Some((_, patron)) = bearer(state, headers) else {
        return Ok(None);
    };
    let policy = crate::policy_in_force::read(state).await?;
    let hold = hold.parse().ok().map(HoldId);
    Ok(hold
        .filter(|_| policy.patrons_suspend_holds().value)
        .map(|hold| (patron.id, hold)))
}

/// Why `suspension_target` found nothing: no token, or nothing to act on.
fn suspension_denied(state: &AppState, headers: &HeaderMap) -> Response {
    if state.loans.is_some() && bearer(state, headers).is_none() {
        unauthorized()
    } else {
        not_found()
    }
}

/// Runs `circ.suspend_hold`: 204 when done, `set_aside` for a hold set aside, and
/// `not_found` for another patron's hold or one already gone.
async fn change_suspension(
    state: &AppState,
    patron: PatronId,
    hold: HoldId,
    change: SuspensionChange,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let command = CirculationCommand::SuspendHold(HoldSuspensionRequest {
        patron,
        hold,
        change,
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => no_content(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::SuspendSetAside,
        )))) => refused("set_aside"),
        Ok(Err(CirculationDeskError::Refused(_))) => error(StatusCode::NOT_FOUND, "not_found"),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// Body of a change of pickup branch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PickupBody {
    pickup: i64,
}

/// `PUT /api/v1/patron/holds/{id}/pickup` (item 16b): moves a hold of the patron's own to
/// another pickup branch.
pub(crate) async fn change_pickup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
    body: Result<Json<PickupBody>, JsonRejection>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let Ok(hold) = hold.parse::<i64>() else {
        return not_found();
    };
    let Ok(Json(body)) = body else {
        return bad_request();
    };
    let command = CirculationCommand::ChangeHoldPickup(HoldPickupChange {
        patron: patron.id,
        hold: HoldId(hold),
        pickup: BranchId(body.pickup),
        at: now(&state),
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => no_content(),
        // Someone else's hold, or one already gone.
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::UnknownHold,
        )))) => not_found(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
            refused(hold_reason(&refusal))
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_on_the_shelf_has_its_own_reason() {
        for refusal in [HoldRefusal::OnShelf, HoldRefusal::OtherOnShelf] {
            assert_eq!(hold_reason(&HoldRefused::Rules(refusal)), "on_shelf");
        }
    }

    #[test]
    fn opacitemholds_has_its_own_reasons() {
        assert_eq!(
            hold_reason(&HoldRefused::Rules(HoldRefusal::ItemChoiceNotAllowed)),
            "item_not_allowed"
        );
        assert_eq!(
            hold_reason(&HoldRefused::Rules(HoldRefusal::ItemChoiceRequired)),
            "item_required"
        );
    }
}
