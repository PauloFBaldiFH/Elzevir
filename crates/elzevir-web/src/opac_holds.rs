// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's holds on the OPAC, and their choice about the reading history
//! (docs/specs/opac/patron-account.md, items 21 to 27).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::catalog::{CodeLists, ItemView, LoanedUntil, Named};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::hold_requests::AnyEditionRefusal;
use elzevir_app::holds::{
    ComesFrom, GivingUp, HoldCancellation, HoldCancellationRequest, HoldId, HoldLevel, HoldRefused,
    HoldRequest, HoldSuspensionRequest, PatronHold, PickupChangeRefusal, Suspension,
    SuspensionChange,
};
use elzevir_app::opac;
use elzevir_app::patron_account::{PatronAccountError, PatronIdentity};
use elzevir_app::patrons::{HistoryPart, ReadingHistory};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::{Found, HoldRefusal};
use elzevir_domain::hold_days::{HoldDaysRefusal, HoldDaysRules};
use elzevir_domain::hold_note::HoldNoteRefusal;
use elzevir_domain::hold_volume::HoldVolume;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use elzevir_web_templates::{
    HoldDayField, HoldGivingUp, HoldItemChoice, HoldSuspensionAction, I18n, OpacAnyEditionLink,
    OpacHoldForm, OpacHoldRow, PickupChoice,
};
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::now;
use crate::hold_fee_texts::{Reader, of_title, with_fee};
use crate::hold_volume_form::{self, VolumeAsked};
use crate::opac_rules::{Viewer, viewer};
use crate::patron_login::{current_patron, no_store};
use crate::patrons::shown;
use crate::security::{sending, tokens_match};
use crate::session::Live;
use crate::{AppState, render};

/// The routes of the patron's holds.
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/conta/reservar/{id}", get(hold_form).post(place_hold))
        .route("/conta/reservas/{hold}/cancelar", post(cancel_hold))
        .route(
            "/conta/reservas/{hold}/pedir-cancelamento",
            post(ask_to_cancel),
        )
        .route("/conta/reservas/{hold}/suspender", post(suspend_hold))
        .route("/conta/reservas/{hold}/retomar", post(resume_hold))
}

/// A hold as the patron's account page shows it, with the suspension buttons when the
/// library lets patrons suspend (`suspend`) and the note when it lets them write one (`notes`).
pub(crate) fn row(t: &I18n, hold: &PatronHold, (suspend, notes): (bool, bool)) -> OpacHoldRow {
    OpacHoldRow {
        id: hold.id.0,
        title: hold_volume_form::titled(&hold.title, hold.volume.as_deref()),
        pickup: hold.pickup.clone(),
        status: status(t, hold),
        days: crate::patron_holds::days(t, hold),
        note: hold
            .note
            .as_deref()
            .filter(|_| notes)
            .map(|note| t.get_with("holds-note-of", "note", note)),
        giving_up: match hold.giving_up {
            GivingUp::Cancel => HoldGivingUp::Cancel,
            GivingUp::Ask => HoldGivingUp::Ask,
            GivingUp::Asked => HoldGivingUp::Asked,
            GivingUp::AtTheDesk => HoldGivingUp::Desk,
        },
        suspension: match (suspend, hold.found, hold.suspended) {
            (false, _, _) | (true, Some(_), _) => HoldSuspensionAction::None,
            (true, None, Some(_)) => HoldSuspensionAction::Resume,
            (true, None, None) => HoldSuspensionAction::Suspend,
        },
        pickup_may_change: hold.pickup_may_change,
        recall: None,
        editions: Vec::new(),
    }
}

/// Where the hold stands, as the patron reads it.
fn status(t: &I18n, hold: &PatronHold) -> String {
    let position = hold.priority.to_string();
    match (hold.found, hold.expires_on, hold.suspended) {
        (Some(Found::Waiting), Some(until), _) => {
            t.get_with("opac-hold-waiting", "date", &shown(t, until))
        }
        (Some(_), _, _) => match &hold.comes_from {
            Some(ComesFrom::Left(branch, day)) => t.get_texts(
                "holds-in-transit-from",
                &[("branch", branch), ("date", &shown(t, *day))],
            ),
            _ => t.get("holds-in-transit"),
        },
        (None, _, Some(Suspension::Until(day))) => t.get_texts(
            "holds-suspended-until",
            &[("date", &shown(t, day)), ("position", &position)],
        ),
        (None, _, Some(Suspension::Indefinite)) => {
            t.get_with("holds-suspended", "position", &position)
        }
        (None, _, None) => match &hold.comes_from {
            Some(ComesFrom::Asked(branch)) => t.get_texts(
                "holds-position-asked",
                &[("position", &position), ("branch", branch)],
            ),
            _ => t.get_with("holds-position", "position", &position),
        },
    }
}

/// A hold refusal told to the patron.
pub(crate) const fn refusal_key(refusal: &HoldRefused) -> &'static str {
    match refusal {
        // Setting aside is the desk's; its refusals never reach a patron.
        HoldRefused::UnknownPatron
        // The page answers a form sent twice as the first one.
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
        | HoldRefused::NotPastLastDay(_) => "opac-hold-unavailable",
        HoldRefused::NoVolumes => "hold-volume-gone",
        HoldRefused::Days(refusal) => match refusal {
            HoldDaysRefusal::LastDayPast(_) => "opac-hold-last-day-past",
            HoldDaysRefusal::FirstDayPast(_) => "opac-hold-first-day-past",
            HoldDaysRefusal::LaterDayNotAllowed => "opac-hold-later-day-not-allowed",
            HoldDaysRefusal::LastBeforeFirst { .. } => "opac-hold-last-before-first",
            HoldDaysRefusal::FirstDayMissing => "opac-hold-first-day-missing",
            HoldDaysRefusal::LastDayMissing => "opac-hold-last-day-missing",
        },
        HoldRefused::Note(HoldNoteRefusal::NotAllowed) => "opac-hold-note-not-allowed",
        HoldRefused::Note(HoldNoteRefusal::TooLong(_)) => "opac-hold-note-too-long",
        HoldRefused::NoPickupThere => "opac-hold-no-pickup-there",
        // A transfer limit keeps the Item from that branch, so another may serve.
        HoldRefused::UnknownBranch
        | HoldRefused::Rules(HoldRefusal::PickupNotValid | HoldRefusal::CannotBeTransferred) => {
            "opac-hold-pickup"
        }
        // A patron gives no reason; a reason that is gone reads as the hold being gone.
        HoldRefused::UnknownHold | HoldRefused::UnknownReason | HoldRefused::NotInRequest => {
            "opac-hold-unknown"
        }
        HoldRefused::AnyEdition(refusal) => match refusal {
            AnyEditionRefusal::Off => "opac-any-edition-off",
            AnyEditionRefusal::Serial | AnyEditionRefusal::InParts => "opac-any-edition-parts",
            AnyEditionRefusal::TooFew { .. } => "opac-any-edition-few",
        },
        HoldRefused::NotSetAside => "opac-hold-back-in-queue",
        HoldRefused::PickupChange(refusal) => match refusal {
            PickupChangeRefusal::Waiting => "opac-hold-pickup-waiting",
            PickupChangeRefusal::NotAllowed => "opac-hold-pickup-off",
        },
        HoldRefused::SetAside | HoldRefused::SuspendSetAside => "opac-hold-set-aside",
        HoldRefused::Rules(refusal) => match refusal {
            HoldRefusal::Expired => "opac-hold-expired",
            HoldRefusal::Restricted => "opac-hold-restricted",
            HoldRefusal::DebtLimit { .. } => "opac-hold-debt",
            HoldRefusal::ItemAlreadyOnHold | HoldRefusal::TooManyHoldsForThisRecord { .. } => {
                "opac-hold-already"
            }
            HoldRefusal::HoldLimit { .. }
            | HoldRefusal::TooManyReservesToday { .. }
            | HoldRefusal::TooManyReserves { .. } => "opac-hold-too-many",
            HoldRefusal::OnShelf | HoldRefusal::OtherOnShelf => "opac-hold-on-shelf",
            HoldRefusal::ItemChoiceNotAllowed => "opac-hold-item-not-allowed",
            HoldRefusal::ItemChoiceRequired => "opac-hold-item-required",
            HoldRefusal::AlreadyLent => "opac-hold-already-lent",
            HoldRefusal::TooYoung { .. } => "opac-hold-too-young",
            HoldRefusal::TitleAtPickup => "opac-hold-title-at-pickup",
            _ => "opac-hold-not-allowed",
        },
    }
}

/// What the hold form shows: the title, the barcode a record hold is placed through, the
/// pickup branches with the patron's own chosen, and what `opacitemholds` lets the patron
/// choose.
struct Record {
    title: String,
    barcode: Option<String>,
    pickups: Vec<PickupChoice>,
    any_item: bool,
    /// The volumes the patron may ask for; none for a title without any.
    volumes: Vec<HoldVolume>,
    items: Vec<HoldItemChoice>,
    /// Whether the patron may choose several of them.
    several_items: bool,
    /// What a hold on the title costs, when it does.
    fee: Option<String>,
    /// Each Item of the record with its barcode, to place an Item hold.
    barcodes: Vec<(ItemId, Option<String>)>,
    /// What the library lets and makes the patron say about the days.
    days: HoldDaysRules,
    /// Whether the library lets the patron write a note.
    notes: bool,
    /// The request for any edition of its Work, when it is offered.
    any_edition: Option<OpacAnyEditionLink>,
    /// The patron's own branch, when the library chooses where the hold is picked up.
    library_pickup: Option<LibraryPickup>,
}

/// The patron's own branch, where a hold goes when the library chooses the pickup branch
/// (docs/specs/circulation/holds.md, item 5a). An Item held by itself may go elsewhere.
#[derive(Clone)]
pub(crate) struct LibraryPickup {
    pub(crate) id: BranchId,
    pub(crate) name: String,
}

/// The own branch of `patron`, by the name their account gives it.
pub(crate) fn own_branch(state: &AppState, patron: PatronId) -> Result<LibraryPickup, ()> {
    let accounts = state.accounts.as_ref().ok_or(())?;
    let account = accounts.account(patron).map_err(drop)?.ok_or(())?;
    let codes = state.inner.opac.catalog.codes().map_err(drop)?;
    codes
        .branches
        .into_iter()
        .find(|branch| branch.name == account.branch_name)
        .map(|branch| LibraryPickup {
            id: branch.id,
            name: branch.name,
        })
        .ok_or(())
}

impl Record {
    /// Where the hold is asked for: the branch the patron chose, or their own where the library
    /// chooses, whatever a form left open says. The writer decides it again.
    fn pickup(&self, asked: Option<BranchId>) -> Option<BranchId> {
        match &self.library_pickup {
            Some(own) => Some(own.id),
            None => asked,
        }
    }

    /// The barcode an Item of the record is held by.
    fn barcode_of(&self, wanted: ItemId) -> Option<String> {
        self.barcodes
            .iter()
            .find(|(item, _)| *item == wanted)
            .and_then(|(_, barcode)| barcode.clone())
    }
}

fn read_record(
    state: &AppState,
    patron: PatronId,
    viewer: Viewer,
    id: InstanceId,
    (days, notes): (HoldDaysRules, bool),
) -> Result<Option<Record>, ()> {
    let catalog = &*state.inner.opac.catalog;
    let sight = crate::opac_rules::sight_of(state, viewer);
    // A form open since before a merge holds the record that stayed.
    let Some(page) = opac::standing_record(catalog, id, sight).map_err(drop)? else {
        return Ok(None);
    };
    let codes = catalog.codes().map_err(drop)?;
    let home = state
        .accounts
        .as_ref()
        .and_then(|accounts| accounts.account(patron).ok().flatten())
        .map(|account| account.branch_name);
    let today = now(state).date();
    let (choices, fees) = match &state.loans {
        Some(desk) => (
            desk.hold_choices(patron, id, today).map_err(drop)?,
            desk.hold_fees(patron, id, today).map_err(drop)?,
        ),
        None => (None, None),
    };
    let volumes = match &state.loans {
        Some(desk) => desk.hold_volumes(id, Some((patron, today))).map_err(drop)?,
        None => Vec::new(),
    };
    let (any_item, chosen, closed) = choices.map_or_else(
        || (true, Vec::new(), Vec::new()),
        |choices| (choices.any_item, choices.items, choices.closed),
    );
    let t = &state.inner.i18n;
    Ok(Some(Record {
        title: page.instance.title,
        // A record hold names the record through any of its Items (Koha: `opac-reserve.pl`
        // holds the record, not an Item).
        barcode: page.items.iter().find_map(|item| item.barcode.clone()),
        items: page
            .items
            .iter()
            .filter(|item| chosen.contains(&item.id))
            .map(|item| HoldItemChoice {
                id: item.id.0,
                label: with_fee(t, item_label(t, &codes, item), item.id, fees.as_ref()),
                chosen: false,
                why: None,
            })
            .collect(),
        several_items: false,
        fee: any_item
            .then(|| of_title(t, Reader::Patron, fees.as_ref()))
            .flatten(),
        any_item,
        volumes,
        any_edition: None,
        barcodes: page
            .items
            .into_iter()
            .map(|item| (item.id, item.barcode))
            .collect(),
        pickups: codes
            .pickup_branches()
            .map(|branch| PickupChoice {
                selected: home.as_deref() == Some(branch.name.as_str())
                    && !closed.contains(&branch.id),
                closed: closed.contains(&branch.id),
                id: branch.id.0,
                name: branch.name.clone(),
            })
            .collect(),
        days,
        notes,
        library_pickup: None,
    }))
}

/// Where the patron stands with a record they suggested, once it arrives
/// (docs/specs/acquisitions/suggestions.md, item 6).
pub(crate) enum SuggestedRecord {
    /// The patron already waits for it.
    Waiting,
    /// One press holds the next Item available, for pickup at the patron's own branch.
    MayHold(PickupChoice),
    /// It is in the catalog, and the form would offer no hold of the next Item available.
    InCatalog,
}

/// Where `patron`, with `holds`, stands with the record `id`; `None` when the OPAC does not
/// show it. What may be held is what the hold form offers, so the two never disagree.
pub(crate) fn suggested_record(
    state: &AppState,
    patron: &PatronIdentity,
    viewer: Viewer,
    holds: &[PatronHold],
    id: InstanceId,
) -> Result<Option<SuggestedRecord>, ()> {
    let policy = match &state.circulation_settings {
        Some(settings) => settings.policy_in_force().map_err(drop)?,
        None => CirculationPolicy::koha_defaults(),
    };
    let days = policy.hold_days(HoldPlacer::Patron);
    let notes = policy.patron_hold_notes().value;
    let Some(record) = read_record(state, patron.id, viewer, id, (days, notes))? else {
        return Ok(None);
    };
    if holds.iter().any(|hold| hold.instance == id) {
        return Ok(Some(SuggestedRecord::Waiting));
    }
    // One press names no day and no volume and shows no fee: with any of them, the form has the
    // hold instead.
    let asks_more = days.start_required
        || days.end_required
        || record.fee.is_some()
        || !record.volumes.is_empty();
    let open = state.takes_holds() && record.any_item && record.barcode.is_some() && !asks_more;
    let own = record.pickups.into_iter().find(|pickup| pickup.selected);
    Ok(Some(match own.filter(|_| open) {
        Some(pickup) => SuggestedRecord::MayHold(pickup),
        None => SuggestedRecord::InCatalog,
    }))
}

/// How the patron tells an Item apart on the hold form, as Koha's form lists it: its
/// policy, home branch, call number, barcode and, while lent, the day it is due.
pub(crate) fn item_label(t: &I18n, codes: &CodeLists, item: &ItemView) -> String {
    let mut parts: Vec<String> = [
        name_of(&codes.policies, item.policy),
        name_of(&codes.branches, item.home_branch),
        item.call_number.clone(),
        item.barcode.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(until) = item.due {
        parts.push(match until {
            LoanedUntil::Day(due) => t.get_with("opac-hold-item-due", "date", &shown(t, due)),
            LoanedUntil::Unread => t.get("shelf-signal-on-loan"),
        });
    }
    parts.join(" · ")
}

fn name_of<Id: PartialEq + Copy>(names: &[Named<Id>], id: Id) -> Option<String> {
    names
        .iter()
        .find(|named| named.id == id)
        .map(|named| named.name.clone())
}

fn form_page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    id: InstanceId,
    record: Record,
    refused: Option<(String, Typed)>,
) -> Response {
    let t = &state.inner.i18n;
    let (error, typed) = refused.unzip();
    let typed = typed.unwrap_or_default();
    let note = record.notes.then(|| typed.note.clone());
    let send = sending(&typed.send);
    let others = (record.any_item, !record.items.is_empty());
    let volumes = hold_volume_form::choices(t, &record.volumes, others, typed.volume);
    let (first_day, last_day) = typed.fields(record.days);
    no_store(render(&OpacHoldForm {
        t,
        csrf: &session.csrf,
        send,
        action: format!("/conta/reservar/{}", id.0),
        record_url: format!("/record/{}", id.0),
        title: record.title,
        library_pickup: record.library_pickup.map(|branch| branch.name),
        pickups: record.pickups,
        any_item: record.any_item,
        volumes,
        items: record.items,
        several_items: record.several_items,
        fee: record.fee,
        any_edition: record.any_edition,
        error,
        today: now(state).date().to_string(),
        first_day,
        last_day,
        note,
    }))
}

/// What the library lets and makes a patron say about the days of a hold, and whether it lets
/// them write a note.
pub(crate) fn patron_takes(policy: &CirculationPolicy) -> (HoldDaysRules, bool) {
    (
        policy.hold_days(HoldPlacer::Patron),
        policy.patron_hold_notes().value,
    )
}

async fn opened(
    state: &AppState,
    session: &Live<PatronIdentity>,
    viewer: Viewer,
    id: i64,
) -> Result<Record, Response> {
    let policy = crate::policy_in_force::read(state)
        .await
        .map_err(IntoResponse::into_response)?;
    let takes = patron_takes(&policy);
    let worker = state.clone();
    let identity = session.identity.clone();
    let chooses = policy.patrons_choose_pickup().value;
    let read = move || {
        let id = InstanceId(id);
        let Some(record) = read_record(&worker, identity.id, viewer, id, takes)? else {
            return Ok::<_, ()>(None);
        };
        Ok(Some(Record {
            any_edition: crate::opac_any_edition::link(&worker, &identity, id),
            library_pickup: if chooses {
                None
            } else {
                Some(own_branch(&worker, identity.id)?)
            },
            ..record
        }))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(Some(mut record))) => {
            record.several_items = policy.several_items().value && record.items.len() > 1;
            Ok(record)
        }
        Ok(Ok(None)) => Err(StatusCode::NOT_FOUND.into_response()),
        Ok(Err(())) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /conta/reservar/{id}`: the hold form of a record (spec, item 21).
async fn hold_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if state.loans.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match opened(&state, &session, viewer(&state, &headers), id).await {
        Ok(record) => form_page(&state, &session, InstanceId(id), record, None),
        Err(response) => response,
    }
}

/// Fields of the hold form.
struct HoldFields {
    csrf: String,
    /// The branch asked for; none where the library chooses it.
    pickup: Option<BranchId>,
    /// The Items chosen, once each and in order; none for the next Item available.
    items: Vec<ItemId>,
    /// The day the hold enters the queue (holds.md, item 3b), the last day the patron still
    /// wants it (item 9a) and what they wrote for the library (item 7a).
    typed: Typed,
}

impl HoldFields {
    /// Reads the posted form; `None` for one no page sends.
    fn read(pairs: &[(String, String)]) -> Option<Self> {
        let field = |wanted: &str| {
            pairs
                .iter()
                .find(|(name, _)| name == wanted)
                .map_or("", |(_, value)| value.as_str())
        };
        let mut items = Vec::new();
        for (_, value) in pairs.iter().filter(|(name, _)| name == "item") {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let item = ItemId(value.parse().ok()?);
            if !items.contains(&item) {
                items.push(item);
            }
        }
        Some(Self {
            csrf: field("csrf").to_owned(),
            pickup: read_pickup(field("pickup")).ok()?,
            items,
            typed: Typed {
                first: field("first_day").trim().to_owned(),
                last: field("last_day").trim().to_owned(),
                note: field("note").to_owned(),
                send: field("send").to_owned(),
                volume: VolumeAsked::read(pairs)?,
            },
        })
    }
}

/// The pickup branch of a posted form, none where the page asks for none; an error for a
/// value no page sends.
pub(crate) fn read_pickup(typed: &str) -> Result<Option<BranchId>, std::num::ParseIntError> {
    if typed.is_empty() {
        return Ok(None);
    }
    typed.parse().map(|id| Some(BranchId(id)))
}

/// The days, the note and the volume as asked, kept when the hold was refused.
pub(crate) struct Typed {
    pub(crate) first: String,
    pub(crate) last: String,
    pub(crate) note: String,
    /// The name of this sending of the form, as posted.
    pub(crate) send: String,
    pub(crate) volume: VolumeAsked,
}

impl Default for Typed {
    fn default() -> Self {
        Self::new("", "", (String::new(), String::new()))
    }
}

impl Typed {
    pub(crate) fn new(first: &str, last: &str, (note, send): (String, String)) -> Self {
        Self {
            first: first.trim().to_owned(),
            last: last.trim().to_owned(),
            note,
            send,
            volume: VolumeAsked::Nothing,
        }
    }

    /// The name of this sending; none for a form that gives none.
    pub(crate) fn sending(&self) -> Option<SendId> {
        SendId::parse(&self.send)
    }

    /// The fields of a form for them, the first day only where the library lets the patron
    /// choose it.
    pub(crate) fn fields(self, rules: HoldDaysRules) -> (Option<HoldDayField>, HoldDayField) {
        let first = rules.may_start_later.then_some(HoldDayField {
            required: rules.start_required,
            typed: self.first,
        });
        let last = HoldDayField {
            required: rules.end_required,
            typed: self.last,
        };
        (first, last)
    }

    /// Both days, each empty for none; `None` when one is no date.
    pub(crate) fn read(&self) -> Option<(Option<Date>, Option<Date>)> {
        let day = |typed: &str| match typed {
            "" => Some(None),
            typed => typed.parse::<Date>().ok().map(Some),
        };
        Some((day(&self.first)?, day(&self.last)?))
    }
}

/// `POST /conta/reservar/{id}`: the patron holds the record (spec, items 21 and 22).
async fn place_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let Some(form) = HoldFields::read(&pairs) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let record = match opened(&state, &session, viewer(&state, &headers), id).await {
        Ok(record) => record,
        Err(response) => return response,
    };
    let Some((from, until)) = form.typed.read() else {
        return (StatusCode::BAD_REQUEST, "invalid date").into_response();
    };
    let Some(pickup) = record.pickup(form.pickup) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let mut form = form;
    match form.typed.volume {
        VolumeAsked::Nothing if !record.volumes.is_empty() => {
            let why = state.inner.i18n.get("hold-volume-choose");
            return refused_form(&state, &session, id, record, (why, form.typed));
        }
        VolumeAsked::Items if form.items.is_empty() => {
            let why = state.inner.i18n.get("opac-hold-items-choose");
            return refused_form(&state, &session, id, record, (why, form.typed));
        }
        VolumeAsked::Any | VolumeAsked::OfItem(_) => form.items.clear(),
        VolumeAsked::Nothing | VolumeAsked::Items => {}
    }
    if form.items.len() > 1 {
        let asked = (pickup, from, until);
        return place_on_items(&state, &session, (id, record), form, asked).await;
    }
    let (chosen, typed) = (form.items.first(), form.typed);
    let t = &state.inner.i18n;
    if chosen.is_none() && record.several_items && !record.any_item {
        let why = t.get("opac-hold-items-choose");
        return refused_form(&state, &session, id, record, (why, typed));
    }
    let asked = match (chosen, typed.volume) {
        (_, VolumeAsked::OfItem(item)) => record
            .barcode_of(item)
            .map(|barcode| (barcode, HoldLevel::Volume)),
        (None, _) => record
            .barcode
            .clone()
            .map(|barcode| (barcode, HoldLevel::Record)),
        (Some(chosen), _) => record
            .barcode_of(*chosen)
            .map(|barcode| (barcode, HoldLevel::Item)),
    };
    let Some((barcode, level)) = asked else {
        let why = t.get("opac-hold-unavailable");
        return refused_form(&state, &session, id, record, (why, typed));
    };
    let command = CirculationCommand::PlaceHold(
        HoldRequest {
            exception: None,
            patron: session.identity.id,
            barcode,
            level,
            pickup,
            from,
            until,
            note: Some(typed.note.clone()),
            at: now(&state),
            by_patron: true,
            send: None,
        }
        .sent_by(typed.sending().as_ref()),
    );
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        // The same form sent twice: the hold is already there.
        Ok(
            Ok(_)
            | Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::AlreadySent))),
        ) => Redirect::to("/conta?aviso=reserva#holds-title").into_response(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
            let why = t.get(refusal_key(&refusal));
            refused_form(&state, &session, id, record, (why, typed))
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// One Item-level hold on each Item chosen, in order, where the library lets the patron
/// choose several (spec, item 23c). The Items held leave the form; the others stay
/// checked, each with why.
///
/// Koha: `opac/opac-reserve.pl` and `reserve/placerequest.pl` with several `checkitem`
async fn place_on_items(
    state: &AppState,
    session: &Live<PatronIdentity>,
    (id, record): (i64, Record),
    form: HoldFields,
    (pickup, from, until): (BranchId, Option<Date>, Option<Date>),
) -> Response {
    if !record.several_items {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let t = &state.inner.i18n;
    let mut left = Vec::new();
    for item in &form.items {
        let request = record.barcode_of(*item).map(|barcode| {
            HoldRequest {
                exception: None,
                patron: session.identity.id,
                barcode,
                level: HoldLevel::Item,
                pickup,
                from,
                until,
                note: Some(form.typed.note.clone()),
                at: now(state),
                by_patron: true,
                send: None,
            }
            .sent_by(form.typed.sending().as_ref())
        });
        if let Err(why) = crate::opac_several_holds::placed(state, request).await {
            left.push((*item, t.get(why)));
        }
    }
    if left.is_empty() {
        return Redirect::to("/conta?aviso=reservas#holds-title").into_response();
    }
    let mut record = record;
    let held = |id: i64| {
        form.items.contains(&ItemId(id)) && !left.iter().any(|(item, _)| *item == ItemId(id))
    };
    record.items.retain(|item| !held(item.id));
    for item in &mut record.items {
        let why = left.iter().find(|(left, _)| *left == ItemId(item.id));
        item.why = why.map(|(_, why)| why.clone());
        item.chosen = why.is_some();
    }
    let done = u64::try_from(form.items.len() - left.len()).unwrap_or(u64::MAX);
    let said = t.get_numbers("opac-hold-items-placed", &[("count", done)]);
    refused_form(state, session, id, record, (said, form.typed))
}

fn refused_form(
    state: &AppState,
    session: &Live<PatronIdentity>,
    id: i64,
    record: Record,
    why: (String, Typed),
) -> Response {
    let mut response = form_page(state, session, InstanceId(id), record, Some(why));
    *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    response
}

/// Fields of a button that only needs the token.
#[derive(Deserialize)]
struct TokenFields {
    csrf: String,
}

/// `POST /conta/reservas/{hold}/cancelar`: the patron cancels a hold not yet set aside
/// (spec, item 25).
async fn cancel_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<TokenFields>,
) -> Response {
    let at = now(&state);
    let command = |patron| {
        CirculationCommand::CancelHold(HoldCancellation {
            patron,
            hold: HoldId(hold),
            at,
            by_patron: true,
            reason: None,
        })
    };
    give_up(&state, &headers, &form.csrf, command).await
}

/// `POST /conta/reservas/{hold}/pedir-cancelamento`: the patron asks the library to cancel
/// a hold waiting for pickup (spec, item 25).
///
/// Koha: `opac/opac-modrequest.pl`, `cud-request_cancellation`
async fn ask_to_cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<TokenFields>,
) -> Response {
    let at = now(&state);
    let command = |patron| {
        CirculationCommand::RequestHoldCancellation(HoldCancellationRequest {
            at_terminal: false,
            patron,
            hold: HoldId(hold),
            at,
        })
    };
    give_up(&state, &headers, &form.csrf, command).await
}

/// Runs the signed-in patron's `command` on one of their holds, and goes back to the
/// account with the notice.
async fn give_up(
    state: &AppState,
    headers: &HeaderMap,
    csrf: &str,
    command: impl FnOnce(PatronId) -> CirculationCommand,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(state, headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let command = command(session.identity.id);
    let code = match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(CirculationOutput::HoldCancellationRequested)) => "cancelamento_pedido",
        Ok(Ok(_)) => "reserva_cancelada",
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(HoldRefused::SetAside)))) => {
            "reserva_separada"
        }
        // It went back to the queue since the page was read.
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::NotSetAside,
        )))) => "reserva_na_fila",
        // Someone else's hold, or one already gone: nothing to tell.
        Ok(Err(CirculationDeskError::Refused(_))) => return Redirect::to("/conta").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    Redirect::to(&format!("/conta?aviso={code}#holds-title")).into_response()
}

/// Fields of the suspend button.
#[derive(Deserialize)]
struct SuspendFields {
    csrf: String,
    /// The day it ends, `YYYY-MM-DD`; empty for no end.
    #[serde(default)]
    until: String,
}

/// `POST /conta/reservas/{hold}/suspender`: the patron suspends a hold not yet set aside,
/// until a day or not (spec, item 25a).
async fn suspend_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<SuspendFields>,
) -> Response {
    let suspension = match form.until.trim() {
        "" => Suspension::Indefinite,
        day => match day.parse() {
            Ok(day) => Suspension::Until(day),
            Err(_) => return (StatusCode::BAD_REQUEST, "invalid date").into_response(),
        },
    };
    change_suspension(
        &state,
        &headers,
        hold,
        &form.csrf,
        SuspensionChange::Suspend(suspension),
    )
    .await
}

/// `POST /conta/reservas/{hold}/retomar`: the patron resumes a suspended hold (spec, item
/// 25a).
async fn resume_hold(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<TokenFields>,
) -> Response {
    change_suspension(&state, &headers, hold, &form.csrf, SuspensionChange::Resume).await
}

/// Runs `circ.suspend_hold` for the signed-in patron's own hold, and goes back to the
/// account with the notice.
async fn change_suspension(
    state: &AppState,
    headers: &HeaderMap,
    hold: i64,
    csrf: &str,
    change: SuspensionChange,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let policy = match crate::policy_in_force::read(state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    if !policy.patrons_suspend_holds().value {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(state, headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let code = match change {
        SuspensionChange::Suspend(_) => "reserva_suspensa",
        SuspensionChange::Resume => "reserva_retomada",
    };
    let command = CirculationCommand::SuspendHold(HoldSuspensionRequest {
        patron: session.identity.id,
        hold: HoldId(hold),
        change,
    });
    let code = match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => code,
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::SuspendSetAside,
        )))) => "suspensao_separada",
        // Someone else's hold, or one already gone: nothing to tell.
        Ok(Err(CirculationDeskError::Refused(_))) => return Redirect::to("/conta").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    Redirect::to(&format!("/conta?aviso={code}#holds-title")).into_response()
}

/// Fields of the reading-history form.
#[derive(Deserialize)]
pub(crate) struct HistoryFields {
    csrf: String,
    /// Present when the patron agrees to keep the history.
    keep: Option<String>,
    /// Present when whoever stops keeping it also forgets what was kept (item 27).
    esquecer: Option<String>,
}

/// `POST /conta/historico`: the patron gives or takes back consent (spec, items 25 to 27).
pub(crate) async fn set_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<HistoryFields>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let choice = if form.keep.is_some() {
        ReadingHistory::Kept
    } else {
        ReadingHistory::NotKept
    };
    let patron = session.identity.id;
    let forgets = choice == ReadingHistory::NotKept && form.esquecer.is_some();
    // The choice first: were the second write to fail, nothing more would be kept.
    let write = move || {
        accounts.set_reading_history(patron, choice)?;
        if forgets {
            accounts.forget_history(patron, HistoryPart::All)?;
        }
        Ok::<_, PatronAccountError>(())
    };
    match tokio::task::spawn_blocking(write).await {
        Ok(Ok(())) => {
            let code = match (choice, forgets) {
                (ReadingHistory::Kept, _) => "historico_sim",
                (ReadingHistory::NotKept, true) => "historico_esquecido",
                (ReadingHistory::NotKept, false) => "historico_nao",
            };
            Redirect::to(&format!("/conta?aviso={code}#history-title")).into_response()
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_on_the_shelf_sends_the_patron_to_the_desk() {
        for refusal in [HoldRefusal::OnShelf, HoldRefusal::OtherOnShelf] {
            assert_eq!(
                refusal_key(&HoldRefused::Rules(refusal)),
                "opac-hold-on-shelf"
            );
        }
        assert_eq!(
            refusal_key(&HoldRefused::Rules(HoldRefusal::OutOfCirculation)),
            "opac-hold-not-allowed"
        );
    }

    #[test]
    fn opacitemholds_tells_the_patron_what_to_choose() {
        assert_eq!(
            refusal_key(&HoldRefused::Rules(HoldRefusal::ItemChoiceNotAllowed)),
            "opac-hold-item-not-allowed"
        );
        assert_eq!(
            refusal_key(&HoldRefused::Rules(HoldRefusal::ItemChoiceRequired)),
            "opac-hold-item-required"
        );
    }
}
