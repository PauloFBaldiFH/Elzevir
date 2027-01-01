// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's holds on their record: the list, placing and cancelling
//! (docs/specs/circulation/holds.md); and lifting a restriction
//! (docs/specs/circulation/suspension.md).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, RawForm, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::accounts::SendId;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::hold_reasons::CancellationReasonId;
use elzevir_app::hold_requests::{AnyEditionHold, EditionRemoval};
use elzevir_app::holds::{
    ComesFrom, GivingUp, HoldAside, HoldCancellation, HoldExceptionRefusal, HoldId, HoldLevel,
    HoldPlaced, HoldRefused, HoldRequest, HoldSuspensionRequest, PatronHold, PatronTold,
    Suspension, SuspensionChange,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, WorkId};
use elzevir_domain::hold::{Found, HoldPickup};
use elzevir_domain::patron::PatronId;
use elzevir_domain::suspension::RestrictionKind;
use elzevir_web_templates::{
    HoldExceptionForm, HoldRow, HoldSuspensionAction, I18n, Notice, PatronSection, ReadingLine,
};
use jiff::Zoned;
use jiff::civil::Date;
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{
    Outcome, answer, checkin_answer, now, offered_reasons, ok, open, refusal_notices, refused,
};
use crate::on_the_spot::PostedException;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// "from D" and "until D", for a hold not yet waiting that has a first day or ends by itself
/// (holds.md, items 3b and 9a); a waiting one says its last day where it stands.
pub(crate) fn days(t: &I18n, hold: &PatronHold) -> Option<String> {
    if hold.found == Some(Found::Waiting) {
        return None;
    }
    let first = hold.starts_on.map(|day| ("holds-starts", day));
    let last = hold.expires_on.map(|day| ("holds-ends", day));
    let words: Vec<String> = [first, last]
        .into_iter()
        .flatten()
        .map(|(key, day)| t.get_with(key, "date", &shown(t, day)))
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// How many holds the patron has: those of a request for any edition count as one
/// (docs/specs/circulation/any-edition.md, item 6).
pub(crate) fn counted(holds: &[PatronHold]) -> u64 {
    let requests: BTreeSet<_> = holds.iter().filter_map(|hold| hold.request).collect();
    let alone = holds.iter().filter(|hold| hold.request.is_none()).count();
    u64::try_from(alone + requests.len()).unwrap_or(u64::MAX)
}

/// What a hold of a request says of it: that another edition came, or how many editions the
/// patron waits for.
fn request_text(t: &I18n, holds: &[PatronHold], hold: &PatronHold) -> Option<String> {
    let request = hold.request?;
    let others = || holds.iter().filter(|other| other.request == Some(request));
    let came = others().any(|other| other.id != hold.id && other.found.is_some());
    Some(if came {
        t.get("holds-request-came")
    } else {
        let editions = u64::try_from(others().count()).unwrap_or(u64::MAX);
        t.get_numbers("holds-request", &[("count", editions)])
    })
}

/// The patron's holds as shown.
pub(crate) fn hold_rows(t: &I18n, holds: &[PatronHold]) -> Vec<HoldRow> {
    holds
        .iter()
        .map(|hold| HoldRow {
            id: hold.id.0,
            title: crate::hold_volume_form::titled(&hold.title, hold.volume.as_deref()),
            barcode: hold.barcode.clone(),
            pickup: hold.pickup.clone(),
            days: days(t, hold),
            day: shown(t, hold.placed_on),
            status: if hold.giving_up == GivingUp::Asked {
                format!("{} · {}", status(t, hold), t.get("holds-asked-to-cancel"))
            } else if hold.asked_to_cancel && hold.found.is_none() {
                format!("{} · {}", status(t, hold), t.get("holds-asked-in-queue"))
            } else {
                status(t, hold)
            },
            note: hold
                .note
                .as_deref()
                .map(|note| t.get_with("holds-note-of", "note", note)),
            request: request_text(t, holds, hold),
            slip: hold.found.map(|_| crate::hold_slip::url(hold.id.0)),
            queue: hold
                .found
                .is_none()
                .then(|| crate::hold_queue::url(hold.instance.0)),
            suspension: match (hold.found, hold.suspended) {
                (Some(_), _) => HoldSuspensionAction::None,
                (None, Some(_)) => HoldSuspensionAction::Resume,
                (None, None) => HoldSuspensionAction::Suspend,
            },
        })
        .collect()
}

/// The holds ready for pickup, one line for each pickup branch with the first last day.
/// A hold past its day is still on the shelf until it is collected back, so it has a line
/// that says so; one whose cancellation the patron asked for has none
/// (docs/specs/circulation/patrons.md, item 47).
pub(crate) fn ready_lines(t: &I18n, holds: &[PatronHold], today: Date) -> Vec<String> {
    let mut groups: Vec<(&str, bool, Option<Date>, u64)> = Vec::new();
    for hold in holds
        .iter()
        .filter(|hold| hold.found == Some(Found::Waiting) && hold.giving_up != GivingUp::Asked)
    {
        let past = hold.expires_on.is_some_and(|until| until < today);
        match groups
            .iter_mut()
            .find(|(branch, over, ..)| *branch == hold.pickup && *over == past)
        {
            Some((_, _, first, count)) => {
                *first = [*first, hold.expires_on].into_iter().flatten().min();
                *count += 1;
            }
            None => groups.push((&hold.pickup, past, hold.expires_on, 1)),
        }
    }
    groups
        .into_iter()
        .map(|(branch, past, first, count)| {
            let date = first.map(|day| shown(t, day)).unwrap_or_default();
            let key = match (first, past) {
                (None, _) => "patron-ready-open",
                (Some(_), true) => "patron-ready-past",
                (Some(_), false) => "patron-ready-until",
            };
            t.get_numbers_and_texts(
                key,
                &[("count", count)],
                &[("branch", branch), ("date", &date)],
            )
        })
        .collect()
}

/// Where the hold stands, as shown.
fn status(t: &I18n, hold: &PatronHold) -> String {
    let position = hold.priority.to_string();
    match (hold.found, hold.expires_on, hold.suspended) {
        (Some(Found::Waiting), Some(until), _) => {
            t.get_with("holds-waiting", "date", &shown(t, until))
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

/// The checkin desk's button for a hold.
#[derive(Deserialize)]
pub(crate) struct AsideFields {
    csrf: String,
    hold: i64,
    barcode: String,
    desk: i64,
}

/// `POST /equipe/circulacao/devolucao/reserva`: sets the checked-in Item aside for the hold
/// it answers, and shows the checkin desk again with where the Item goes.
pub(crate) async fn set_aside(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawForm(body): RawForm,
) -> Response {
    let Some((form, returns)) = crate::return_when::posted::<AsideFields>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (session, _, loans) = match crate::circulation::back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let desk = BranchId(form.desk);
    if let Err(refusal) = crate::active_branch::within_reach(
        &state,
        &session,
        desk,
        Permission::CirculationBackOffice,
    )
    .await
    {
        return refusal;
    }
    let code = form.barcode.trim().to_owned();
    let command = CirculationCommand::SetHoldAside(HoldAside {
        hold: HoldId(form.hold),
        barcode: form.barcode,
        desk,
        branch_desk: session.desk,
        at: now(&state),
    });
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let mut line = ReadingLine::of(&code, Vec::new());
    match done {
        Ok(Ok(CirculationOutput::HoldSetAside(aside))) => {
            line.notices = vec![ok(t.get("hold-set-aside-done"))];
            line.notices.extend(told_otherwise(t, aside.told));
            if aside.found == Found::Waiting {
                line.notices
                    .extend(crate::branch_desks::put_at(&state, &session, desk).await);
            }
            // Whoever sets an Item aside may print its slip (holds.md, items 50 and 51).
            line.slip = Some(crate::hold_slip::url(form.hold));
            line.next = Some(match aside.expires_on {
                Some(until) if aside.found == Found::Waiting => {
                    t.get_with("hold-set-aside-waiting", "date", &shown(t, until))
                }
                _ => {
                    let catalog = Arc::clone(&state.inner.opac.catalog);
                    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await
                    else {
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    };
                    let branch = codes
                        .branches
                        .into_iter()
                        .find(|branch| branch.id == aside.pickup)
                        .map(|branch| branch.name)
                        .unwrap_or_default();
                    t.get_with("hold-set-aside-transit", "branch", &branch)
                }
            });
        }
        Ok(Ok(_)) => {}
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            line.notices = refusal_notices(t, &refusal);
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            line.notices = vec![refused(t.get("circulation-busy"))];
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    line.title = crate::checkin_line::ItemRead::of(&state, &code).await.title;
    checkin_answer(&state, (&headers, &session), (desk, returns), line).await
}

/// The pickup branch the hold form asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pickup {
    /// This one.
    Branch(BranchId),
    /// The one of the Item, which only its barcode tells: its home, or where it is.
    OfItem(HoldPickup),
}

/// The value the form sends for a pickup branch that comes from the Item (holds.md, item 3a).
pub(crate) const fn pickup_of_item(choice: HoldPickup) -> Option<(&'static str, &'static str)> {
    match choice {
        HoldPickup::Desk => None,
        HoldPickup::ItemHome => Some(("homebranch", "holds-pickup-item-home")),
        HoldPickup::ItemHolding => Some(("holdingbranch", "holds-pickup-item-holding")),
    }
}

impl Pickup {
    /// Reads the field: a branch, or one of the values of [`pickup_of_item`].
    pub(crate) fn read(value: &str) -> Option<Self> {
        match HoldPickup::from_koha(value) {
            Some(HoldPickup::Desk) => None,
            Some(of_item) => Some(Self::OfItem(of_item)),
            None => value.parse().ok().map(|id| Self::Branch(BranchId(id))),
        }
    }

    /// The branch, reading the Item where it comes from it. An unknown barcode has none:
    /// `desk` stands in, and placing the hold refuses the barcode.
    pub(crate) async fn branch(
        self,
        state: &AppState,
        barcode: &str,
        desk: Option<BranchId>,
    ) -> Result<BranchId, CirculationDeskError> {
        let of_item = match self {
            Self::Branch(branch) => return Ok(branch),
            Self::OfItem(of_item) => of_item,
        };
        let unavailable = |why: &str| CirculationDeskError::Unavailable(why.to_owned());
        let Some(items) = state.item_statuses.clone() else {
            return Err(unavailable("no Items to read"));
        };
        let barcode = barcode.trim().to_owned();
        let item = tokio::task::spawn_blocking(move || items.item_at_the_desk(&barcode))
            .await
            .map_err(|error| unavailable(&error.to_string()))??;
        Ok(match item {
            Some(item) if of_item == HoldPickup::ItemHome => item.home,
            Some(item) => item.holding,
            None => desk.unwrap_or(BranchId(0)),
        })
    }
}

/// What a hold is asked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    /// The Item with the barcode, or its record.
    One(HoldLevel),
    /// Any edition of the Work of that Item (any-edition.md, item 22).
    AnyEdition,
}

/// What the hold form asked for.
enum Asked {
    Place {
        barcode: String,
        on: On,
        pickup: Pickup,
        days: (Option<Date>, Option<Date>),
        note: String,
        exception: Option<PostedException>,
        send: Option<SendId>,
    },
    TakeOut(HoldId),
    Cancel(HoldId, Option<CancellationReasonId>),
    Suspension(HoldId, SuspensionChange),
}

impl Asked {
    /// The exception a placing opens, taken out; the note stays for the page to show again.
    fn take_exception(&mut self, outcome: &mut Outcome) -> Option<PostedException> {
        let Self::Place {
            note, exception, ..
        } = self
        else {
            return None;
        };
        outcome.hold_note.clone_from(note);
        exception.take()
    }
}

/// Reads the form: the token, the desk, and what to do; `None` when a field is unknown or
/// missing.
fn read_form(fields: Vec<(String, String)>) -> Option<(String, Option<BranchId>, Asked)> {
    let (mut csrf, mut desk, mut op) = (String::new(), None, None);
    let (mut barcode, mut level, mut pickup) = (String::new(), None, None);
    let (mut first_day, mut last_day) = (None, None);
    let (mut reason, mut note, mut send) = (None, String::new(), None);
    let mut why = PostedException::default();
    let mut until: Vec<(i64, String)> = Vec::new();
    for (name, value) in fields {
        if let Some(hold) = name.strip_prefix("until-") {
            until.push((hold.parse().ok()?, value));
            continue;
        }
        match name.as_str() {
            "csrf" => csrf = value,
            "send" => send = SendId::parse(&value),
            "desk" => desk = value.parse().ok().map(BranchId),
            "barcode" => barcode = value,
            "level" if value == "item" => level = Some(On::One(HoldLevel::Item)),
            "level" if value == "record" => level = Some(On::One(HoldLevel::Record)),
            "level" if value == "volume" => level = Some(On::One(HoldLevel::Volume)),
            "level" if value == "any" => level = Some(On::AnyEdition),
            "pickup" => pickup = Pickup::read(&value),
            // The browser sends an empty date when none was chosen.
            "first-day" | "last-day" if value.trim().is_empty() => {}
            "first-day" => first_day = Some(value.trim().parse::<Date>().ok()?),
            "last-day" => last_day = Some(value.trim().parse::<Date>().ok()?),
            "note" => note = value,
            "exception_reason" => why.reason = value,
            "exception_note" => why.note = value,
            "authorizer_login" => why.login = value,
            "authorizer_password" => why.password = value,
            // The empty choice is a cancellation without a reason.
            "reason" if value.is_empty() => {}
            "reason" => reason = Some(CancellationReasonId(value.parse().ok()?)),
            "op" => op = Some(value),
            _ => return None,
        }
    }
    let asked = match op?.as_str() {
        op @ ("place" | "place-except") => Asked::Place {
            barcode,
            on: level?,
            pickup: pickup?,
            days: (first_day, last_day),
            note,
            exception: (op == "place-except").then_some(why),
            send,
        },
        other => match other.split_once(':')? {
            ("cancel", hold) => Asked::Cancel(HoldId(hold.parse().ok()?), reason),
            ("take_out", hold) => Asked::TakeOut(HoldId(hold.parse().ok()?)),
            ("resume", hold) => {
                Asked::Suspension(HoldId(hold.parse().ok()?), SuspensionChange::Resume)
            }
            ("suspend", hold) => {
                let hold: i64 = hold.parse().ok()?;
                // The browser sends an empty date when none was chosen.
                let day = until
                    .iter()
                    .find(|(id, _)| *id == hold)
                    .map(|(_, day)| day.trim())
                    .filter(|day| !day.is_empty());
                let suspension = match day {
                    None => Suspension::Indefinite,
                    Some(day) => Suspension::Until(day.parse::<Date>().ok()?),
                };
                Asked::Suspension(HoldId(hold), SuspensionChange::Suspend(suspension))
            }
            _ => return None,
        },
    };
    Some((csrf, desk, asked))
}

/// What a hold just placed says: its place in the queue, and its fee.
fn placed_notices(t: &I18n, placed: &HoldPlaced) -> Vec<Notice> {
    let position = [("position", u64::from(placed.priority))];
    let fee = placed
        .fee
        .map(|fee| ok(crate::hold_fee_texts::placed(t, fee)));
    std::iter::once(ok(t.get_numbers("hold-placed", &position)))
        .chain(fee)
        .collect()
}

/// The command for what the form asked, with the pickup branch and the Work read from the Item
/// where they come from it; an Item nobody has is a refusal like the store's.
async fn command_of(
    state: &AppState,
    loans: &Arc<dyn LoanDesk>,
    (asked, exception): (Asked, Option<DeskException>),
    (patron, desk, at): (PatronId, Option<BranchId>, Zoned),
) -> Result<CirculationCommand, CirculationDeskError> {
    Ok(match asked {
        Asked::Place {
            barcode,
            on,
            pickup,
            days: (from, until),
            note,
            send,
            ..
        } => {
            let send = send.as_ref();
            let pickup = pickup.branch(state, &barcode, desk).await?;
            match on {
                On::One(level) => CirculationCommand::PlaceHold(
                    HoldRequest {
                        exception,
                        patron,
                        barcode,
                        level,
                        pickup,
                        from,
                        until,
                        note: Some(note),
                        at,
                        by_patron: false,
                        send: None,
                    }
                    .sent_by(send),
                ),
                // No exception opens it: an edition the rules refuse is left out of it.
                On::AnyEdition => CirculationCommand::HoldAnyEdition(
                    AnyEditionHold {
                        patron,
                        work: work_of(loans, &barcode).await?,
                        pickup,
                        from,
                        until,
                        note: Some(note),
                        at,
                        by_patron: false,
                        without: Vec::new(),
                        send: None,
                    }
                    .sent_by(send),
                ),
            }
        }
        Asked::TakeOut(hold) => CirculationCommand::TakeEditionOut(EditionRemoval { patron, hold }),
        Asked::Cancel(hold, reason) => CirculationCommand::CancelHold(HoldCancellation {
            patron,
            hold,
            at,
            by_patron: false,
            reason,
        }),
        Asked::Suspension(hold, change) => CirculationCommand::SuspendHold(HoldSuspensionRequest {
            patron,
            hold,
            change,
        }),
    })
}

/// The Work of the Item with `barcode`.
async fn work_of(loans: &Arc<dyn LoanDesk>, barcode: &str) -> Result<WorkId, CirculationDeskError> {
    let loans = Arc::clone(loans);
    let barcode = barcode.trim().to_owned();
    tokio::task::spawn_blocking(move || loans.work_of(&barcode))
        .await
        .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))??
        .ok_or(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::UnknownBarcode,
        )))
}

/// `POST /equipe/leitores/{id}/reservas`: places or cancels a hold, and shows the record
/// again.
pub(crate) async fn change(
    State(state): State<AppState>,
    parts: Parts,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let headers = &parts.headers;
    let (session, patrons, loans) = match open(&state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::Holds) {
        return crate::refusal::lacks(&[Permission::Holds]);
    }
    let kept = kept_fields(&fields);
    let Some((csrf, desk, mut asked)) = read_form(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let patron = PatronId(id);
    let at = now(&state);
    let desks = (Arc::clone(&patrons), Arc::clone(&loans));
    let mut outcome = Outcome::of(PatronSection::Holds, desk);
    let posted = asked.take_exception(&mut outcome);
    let exception = match authorized(&state, &session, &parts, posted.as_ref()).await {
        Ok(exception) => exception,
        Err(message) => {
            outcome.notices.push(refused(message));
            outcome.hold_exception = match exception_form(&state, &session, posted, kept).await {
                Ok(form) => Some(form),
                Err(response) => return response,
            };
            return answer(&state, &session, headers, desks, patron, outcome).await;
        }
    };
    let made = command_of(&state, &loans, (asked, exception), (patron, desk, at)).await;
    let actor = session.identity.id;
    let writer = Arc::clone(&loans);
    match tokio::task::spawn_blocking(move || writer.circulate(actor, made?)).await {
        Ok(Ok(output)) => told(t, &mut outcome, &output),
        // The same form sent twice: the hold is already there.
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
            HoldRefused::AlreadySent,
        )))) => {
            outcome.hold_note.clear();
            outcome
                .notices
                .push(ok(t.get(HoldRefused::AlreadySent.message_key())));
        }
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            outcome.notices = refusal_notices(t, &refusal);
            if let CirculationRefusal::Hold(HoldRefused::Exception(refusal)) = &refusal {
                let next = exception_line(refusal).map(|key| refused(t.get(key)));
                outcome.notices.extend(next);
                match exception_form(&state, &session, posted, kept).await {
                    Ok(form) => outcome.hold_exception = Some(form),
                    Err(response) => return response,
                }
            }
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            outcome.notices.push(refused(t.get("circulation-busy")));
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    answer(&state, &session, headers, desks, patron, outcome).await
}

/// What the page says of a change of a hold that was made.
fn told(t: &I18n, outcome: &mut Outcome, output: &CirculationOutput) {
    match output {
        CirculationOutput::HoldPlaced(placed) => {
            outcome.hold_note.clear();
            outcome.notices.extend(placed_notices(t, placed));
        }
        CirculationOutput::AnyEditionHeld(held) => {
            outcome.hold_note.clear();
            let editions = u64::try_from(held.holds.len()).unwrap_or(u64::MAX);
            let placed = t.get_numbers("hold-any-edition-placed", &[("count", editions)]);
            let fee = held.fee.map(|fee| crate::hold_fee_texts::placed(t, fee));
            outcome
                .notices
                .extend([Some(placed), fee].into_iter().flatten().map(ok));
        }
        CirculationOutput::EditionTakenOut => {
            outcome.notices.push(ok(t.get("hold-edition-taken-out")));
        }
        CirculationOutput::HoldCancelled => outcome.notices.push(ok(t.get("hold-cancelled"))),
        CirculationOutput::HoldSuspensionChanged => {
            outcome.notices.push(ok(t.get("hold-suspension-changed")));
        }
        _ => {}
    }
}

/// The exception the form opens, or the line that says why nobody authorized it
/// (desk-exceptions.md, item 40). A hold belongs to no desk.
async fn authorized(
    state: &AppState,
    session: &ActiveSession,
    parts: &Parts,
    posted: Option<&PostedException>,
) -> Result<Option<DeskException>, String> {
    let Some(posted) = posted else {
        return Ok(None);
    };
    let from = (crate::staff::origin(parts), None);
    crate::on_the_spot::given(state, session, from, posted)
        .await
        .map(Some)
}

/// What was asked of the hold, for the form of the exception to ask it again.
fn kept_fields(fields: &[(String, String)]) -> Vec<(String, String)> {
    const ASKED: [&str; 6] = [
        "barcode",
        "level",
        "pickup",
        "first-day",
        "last-day",
        "note",
    ];
    fields
        .iter()
        .filter(|(name, value)| ASKED.contains(&name.as_str()) && !value.is_empty())
        .cloned()
        .collect()
}

/// The line that says how a desk exception would place the refused hold (desk-exceptions.md,
/// item 37); `None` when the refusal is of the exception itself and says it.
const fn exception_line(refusal: &HoldExceptionRefusal) -> Option<&'static str> {
    match refusal {
        HoldExceptionRefusal::NotPermitted(_) => Some("hold-exception-ask"),
        HoldExceptionRefusal::Needed(_) => Some("hold-exception-next"),
        HoldExceptionRefusal::Reason(_) => None,
    }
}

/// The form that asks the refused hold again through a desk exception.
async fn exception_form(
    state: &AppState,
    session: &ActiveSession,
    posted: Option<PostedException>,
    kept: Vec<(String, String)>,
) -> Result<HoldExceptionForm, Response> {
    let posted = posted.unwrap_or_default();
    Ok(HoldExceptionForm {
        kept,
        fields: posted.fields(state, session, offered_reasons(state).await?),
    })
}

/// The lift button of a restriction, posted with the rest of the record's form.
#[derive(Deserialize)]
pub(crate) struct LiftFields {
    csrf: String,
    lift: String,
    desk: Option<i64>,
}

/// `POST /equipe/leitores/{id}/restricoes`: lifts one of the patron's restrictions, and
/// shows the record again.
pub(crate) async fn lift_restriction(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<LiftFields>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::ManageRestrictions) {
        return crate::refusal::lacks(&[Permission::ManageRestrictions]);
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(kind) = RestrictionKind::from_name(&form.lift) else {
        return (StatusCode::BAD_REQUEST, "unknown restriction").into_response();
    };
    let t = &state.inner.i18n;
    let patron = PatronId(id);
    let command = CirculationCommand::LiftRestriction { patron, kind };
    let mut outcome = Outcome {
        desk: form.desk.map(BranchId),
        ..Outcome::default()
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&loans);
    match tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await {
        Ok(Ok(_)) => outcome.notices.push(ok(t.get("restriction-lifted"))),
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            outcome.notices = refusal_notices(t, &refusal);
        }
        Ok(Err(CirculationDeskError::Busy)) => {
            outcome.notices.push(refused(t.get("circulation-busy")));
        }
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    answer(
        &state,
        &session,
        &headers,
        (patrons, loans),
        patron,
        outcome,
    )
    .await
}

/// What the staff do when no message tells the patron that the hold waits
/// (docs/specs/circulation/holds.md, item 15a).
pub(crate) fn told_otherwise(t: &I18n, told: Option<PatronTold>) -> Option<Notice> {
    match told? {
        PatronTold::Message => None,
        PatronTold::Paper => Some(refused(t.get("hold-set-aside-on-paper"))),
        PatronTold::Nothing => Some(refused(t.get("hold-set-aside-not-told"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn hold(pickup: &str, found: Option<Found>, expires_on: Option<&str>) -> PatronHold {
        PatronHold {
            id: HoldId(1),
            instance: elzevir_domain::catalog::InstanceId(1),
            title: "Dom Casmurro".to_owned(),
            barcode: None,
            pickup: pickup.to_owned(),
            placed_on: "2026-12-01".parse().unwrap(),
            starts_on: None,
            priority: 0,
            found,
            expires_on: expires_on.map(|day| day.parse().unwrap()),
            suspended: None,
            note: None,
            giving_up: GivingUp::Ask,
            asked_to_cancel: false,
            pickup_may_change: false,
            date: None,
            request: None,
            comes_from: None,
            volume: None,
        }
    }

    #[test]
    fn ready_holds_are_told_by_pickup_branch_and_last_day() {
        let t = I18n::english().unwrap();
        let today = "2026-12-21".parse().unwrap();
        let waiting = Some(Found::Waiting);
        let holds = [
            hold("Central", waiting, Some("2026-12-30")),
            hold("Central", None, None),
            hold("Central", Some(Found::InTransit), None),
            hold("Central", waiting, Some("2026-12-21")),
            hold("Central", waiting, Some("2026-12-20")),
            hold("Norte", waiting, None),
            PatronHold {
                giving_up: GivingUp::Asked,
                asked_to_cancel: true,
                pickup_may_change: false,
                ..hold("Central", waiting, Some("2026-12-22"))
            },
        ];
        assert_eq!(
            ready_lines(&t, &holds, today),
            [
                "2 holds ready for pickup at Central, the first until 2026-12-21.",
                "One hold still set aside at Central: its last pickup day was 2026-12-20.",
                "One hold ready for pickup at Norte.",
            ]
        );
        assert!(ready_lines(&t, &holds[1..3], today).is_empty());
    }

    #[test]
    fn the_form_places_or_cancels() {
        let Some((_, desk, Asked::Place { on, pickup, .. })) = read_form(fields(&[
            ("csrf", "x"),
            ("desk", "2"),
            ("barcode", "0001"),
            ("level", "record"),
            ("pickup", "1"),
            ("op", "place"),
        ])) else {
            panic!("not a hold");
        };
        assert_eq!(
            (desk, on, pickup),
            (
                Some(BranchId(2)),
                On::One(HoldLevel::Record),
                Pickup::Branch(BranchId(1))
            )
        );
        assert!(matches!(
            read_form(fields(&[("op", "cancel:7"), ("reason", "")])),
            Some((_, None, Asked::Cancel(HoldId(7), None)))
        ));
        assert!(matches!(
            read_form(fields(&[("op", "cancel:7"), ("reason", "3")])),
            Some((
                _,
                None,
                Asked::Cancel(HoldId(7), Some(CancellationReasonId(3)))
            ))
        ));
        assert!(read_form(fields(&[("op", "cancel:7"), ("reason", "x")])).is_none());
        assert!(read_form(fields(&[("op", "place"), ("barcode", "1")])).is_none());
        assert!(read_form(fields(&[("op", "cancel:x")])).is_none());
        assert!(matches!(
            read_form(fields(&[
                ("until-7", ""),
                ("until-8", "2026-12-20"),
                ("op", "suspend:7")
            ])),
            Some((
                _,
                None,
                Asked::Suspension(HoldId(7), SuspensionChange::Suspend(Suspension::Indefinite))
            ))
        ));
        let until = "2026-12-20".parse().unwrap();
        assert!(matches!(
            read_form(fields(&[("until-7", ""), ("until-8", "2026-12-20"), ("op", "suspend:8")])),
            Some((_, None, Asked::Suspension(HoldId(8), SuspensionChange::Suspend(Suspension::Until(day))))) if day == until
        ));
        assert!(matches!(
            read_form(fields(&[("op", "resume:8")])),
            Some((
                _,
                None,
                Asked::Suspension(HoldId(8), SuspensionChange::Resume)
            ))
        ));
        assert!(read_form(fields(&[("until-8", "20/12/2026"), ("op", "suspend:8")])).is_none());
        assert!(read_form(fields(&[("until-x", ""), ("op", "resume:8")])).is_none());
        assert!(read_form(fields(&[("op", "pause:8")])).is_none());
        assert!(read_form(fields(&[("what", "1")])).is_none());
    }
}
