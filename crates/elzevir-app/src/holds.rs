// SPDX-License-Identifier: GPL-3.0-or-later
//! Placing and cancelling holds at the desk (docs/specs/circulation/holds.md).

use crate::accounts::SendId;
use crate::desk_exceptions::{DeskException, DeskExceptionRefusal};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId, Money};
use elzevir_domain::hold::{Found, HoldMatch, HoldRefusal};
use elzevir_domain::hold_days::HoldDaysRefusal;
use elzevir_domain::hold_fee::HoldFeeDue;
use elzevir_domain::hold_note::HoldNoteRefusal;
use elzevir_domain::hold_queue::QueueMoveRefusal;
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::hold_queue::MoveReasonRefusal;
use crate::hold_requests::AnyEditionRefusal;

pub use elzevir_domain::hold::{HoldId, RequestId};

/// What a hold asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldLevel {
    /// The Item with the barcode.
    Item,
    /// Any Item of the barcode's Instance.
    Record,
    /// Any Item of the volume the barcode's Item is (volume-holds.md, item 4).
    Volume,
}

/// Where a hold stands, for the lists that name it (docs/specs/operations/reports.md, "Holds
/// in a report", item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldStanding {
    /// In the queue of its title.
    Queued,
    /// In the queue and passed over until it is resumed.
    Suspended,
    /// Its Item is on the way to the pickup branch.
    InTransit,
    /// Its Item waits on the shelf of the pickup branch.
    Waiting,
    /// The patron took the Item.
    Filled,
    /// Cancelled by anyone, or by the end of the pickup days.
    Cancelled,
}

impl HoldStanding {
    /// Every standing, in the order a hold goes through them.
    pub const ALL: &[Self] = &[
        Self::Queued,
        Self::Suspended,
        Self::InTransit,
        Self::Waiting,
        Self::Filled,
        Self::Cancelled,
    ];

    /// The number a report has for it.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Queued => 1,
            Self::Suspended => 2,
            Self::InTransit => 3,
            Self::Waiting => 4,
            Self::Filled => 5,
            Self::Cancelled => 6,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Suspended => "suspended",
            Self::InTransit => "in-transit",
            Self::Waiting => "waiting",
            Self::Filled => "filled",
            Self::Cancelled => "cancelled",
        }
    }
}

/// The channel a hold was placed through (holds.md, item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldChannel {
    /// The staff, on the patron record.
    Staff,
    /// The patron, on the OPAC or through the API.
    Patron,
    /// The routing list of a subscription.
    RoutingList,
    /// It came from another system, which does not say.
    Imported,
    /// The purchase the patron suggested, when the library places the hold by itself.
    Suggestion,
}

impl HoldChannel {
    /// Every channel.
    pub const ALL: &[Self] = &[
        Self::Staff,
        Self::Patron,
        Self::RoutingList,
        Self::Imported,
        Self::Suggestion,
    ];

    /// The number stored with the hold.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Staff => 1,
            Self::Patron => 2,
            Self::RoutingList => 3,
            Self::Imported => 4,
            Self::Suggestion => 5,
        }
    }

    /// What a report in SQL has for it, whatever the language.
    #[must_use]
    pub const fn term(self) -> &'static str {
        match self {
            Self::Staff => "staff",
            Self::Patron => "patron",
            Self::RoutingList => "routing-list",
            Self::Imported => "imported",
            Self::Suggestion => "suggestion",
        }
    }
}

/// A hold asked for at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRequest {
    /// Who asks.
    pub patron: PatronId,
    /// The barcode of an Item: the one held, or one of the Instance held.
    pub barcode: String,
    /// This Item or any of its Instance.
    pub level: HoldLevel,
    /// Where it is picked up. A patron's hold goes where the library decides while patrons do
    /// not choose (docs/specs/circulation/holds.md, item 5a).
    pub pickup: BranchId,
    /// The day it enters the queue, when one was given (holds.md, item 3b).
    #[serde(default)]
    pub from: Option<Date>,
    /// The last day the patron still wants it, when one was given (holds.md, item 9a).
    #[serde(default)]
    pub until: Option<Date>,
    /// What the patron or the desk wrote for whoever fills it (holds.md, item 7a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The patron asks on the OPAC or the API, where a debt over `maxoutstanding` refuses
    /// the hold; the staff desk places it anyway (docs/specs/circulation/holds.md,
    /// item 3).
    #[serde(default)]
    pub by_patron: bool,
    /// The desk exception that places it against the rules, where the library lets one
    /// (docs/specs/circulation/desk-exceptions.md, item 37).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<DeskException>,
    /// The form this request came from, so that one sent twice is done once (holds.md, item
    /// 3c); none when it came from no form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<SendId>,
}

impl HoldRequest {
    /// This hold as asked by the sending `form` of a page, which may ask for several: the name
    /// kept is of this one, by everything the form says of it.
    #[must_use]
    pub fn sent_by(mut self, form: Option<&SendId>) -> Self {
        self.send = form.map(|form| {
            form.of_part(&[
                &self.patron.0.to_string(),
                &self.barcode,
                match self.level {
                    HoldLevel::Item => "item",
                    HoldLevel::Record => "record",
                    HoldLevel::Volume => "volume",
                },
                &self.pickup.0.to_string(),
                &day(self.from),
                &day(self.until),
                self.note.as_deref().unwrap_or_default(),
            ])
        });
        self
    }
}

/// A day as the name of a sending reads it; nothing when none was given.
pub(crate) fn day(day: Option<Date>) -> String {
    day.map(|day| day.to_string()).unwrap_or_default()
}

/// Why a hold the rules refuse was not placed through a desk exception
/// (docs/specs/circulation/desk-exceptions.md, item 37).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HoldExceptionRefusal {
    /// The rules refuse it, and an exception with its reason would place it.
    #[error("{0}: a desk exception is needed")]
    Needed(HoldRefusal),
    /// The rules refuse it, and the account does not have the Desk exceptions permission.
    #[error("{0}: the account may not open a desk exception")]
    NotPermitted(HoldRefusal),
    /// The exception's reason was refused.
    #[error(transparent)]
    Reason(DeskExceptionRefusal),
}

/// A hold cancelled at the desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldCancellation {
    /// Whose hold: a hold of another patron is refused.
    pub patron: PatronId,
    /// Which hold.
    pub hold: HoldId,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The patron cancels on the OPAC: a hold already set aside is cancelled only at the
    /// desk (Koha: `Koha::Hold::is_cancelable_from_opac`).
    #[serde(default)]
    pub by_patron: bool,
    /// Why the desk cancels it, from the library's reasons (holds.md, item 21).
    #[serde(default)]
    pub reason: Option<crate::hold_reasons::CancellationReasonId>,
}

/// A patron asks the library to cancel their hold waiting for pickup (holds.md, items 41
/// to 43).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldCancellationRequest {
    /// A self-service terminal asks, where the library makes every cancellation of a hold
    /// set aside wait for the staff: no rule is read (docs/specs/circulation/sip2.md, item
    /// 46).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_terminal: bool,
    /// Whose hold: a hold of another patron is refused.
    pub patron: PatronId,
    /// Which hold.
    pub hold: HoldId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What the slip put in the Item set aside for a hold says (holds.md, item 47).
///
/// Koha: `C4::Reserves::ReserveSlip`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldSlip {
    /// Whose hold.
    pub patron: PatronId,
    /// The patron's surname.
    pub surname: String,
    /// The patron's first name.
    pub first_name: Option<String>,
    /// The patron's card number.
    pub cardnumber: String,
    /// Whether the Item waits at the pickup branch or is on its way there.
    pub found: Found,
    /// The pickup branch's name.
    pub pickup: String,
    /// The Instance's title.
    pub title: String,
    /// The Work's main contributor.
    pub author: Option<String>,
    /// The Item's barcode.
    pub barcode: Option<String>,
    /// The Item's call number.
    pub call_number: Option<String>,
    /// The day it started waiting.
    pub waiting_since: Option<Date>,
    /// The last day to pick it up.
    pub last_day: Option<Date>,
    /// The volume the hold asked for (docs/specs/circulation/volume-holds.md, item 15).
    pub volume: Option<String>,
}

/// What a patron may do to give a hold up (holds.md, items 41 to 43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivingUp {
    /// Cancel it at once: it is not set aside.
    Cancel,
    /// Ask the library to cancel it: it waits, and the rule lets the patron ask.
    Ask,
    /// Nothing more: the patron already asked.
    Asked,
    /// Only the desk cancels it: it is in transit, or the rule lets no patron ask.
    AtTheDesk,
}

impl GivingUp {
    /// What the patron may do with a hold that stands at `found`, when they `asked` for its
    /// cancellation or not, and the rule `waiting_hold_cancellation` lets them ask or not.
    ///
    /// Koha: `Koha::Hold::is_cancelable_from_opac`, `cancellation_requestable_from_opac`
    #[must_use]
    pub const fn of(found: Option<Found>, asked: bool, may_ask: bool) -> Self {
        match (found, asked, may_ask) {
            (None, _, _) => Self::Cancel,
            (Some(Found::Waiting), true, _) => Self::Asked,
            (Some(Found::Waiting), false, true) => Self::Ask,
            (Some(_), _, _) => Self::AtTheDesk,
        }
    }
}

/// A waiting hold that the check-in of its Item cancelled, as its patron had asked
/// (holds.md, item 44).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelledOnRequest {
    /// The hold cancelled.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
}

/// How long a hold stays suspended (Koha: `suspend_until`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Suspension {
    /// Until someone resumes it.
    Indefinite,
    /// Until the start of that day, when the hourly run resumes it
    /// (Koha: `C4::Reserves::AutoUnsuspendReserves`).
    Until(Date),
}

/// What to do with a hold's suspension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuspensionChange {
    /// Suspend it, or change how long (Koha: `Koha::Hold::suspend_hold`).
    Suspend(Suspension),
    /// Let Items fill it again (Koha: `Koha::Hold::resume`).
    Resume,
}

/// A hold suspended or resumed at the desk or on the OPAC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldSuspensionRequest {
    /// Whose hold: a hold of another patron is refused.
    pub patron: PatronId,
    /// Which hold.
    pub hold: HoldId,
    /// Suspend or resume.
    pub change: SuspensionChange,
}

/// A patron moving their own hold to another pickup branch
/// (docs/specs/opac/patron-account.md, item 25b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldPickupChange {
    /// Whose hold: a hold of another patron is refused.
    pub patron: PatronId,
    /// Which hold.
    pub hold: HoldId,
    /// The branch where the patron wants to pick it up.
    pub pickup: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// A hold its patron may move, with the branches it may be picked up at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickupChoices {
    /// The Instance's title.
    pub title: String,
    /// Where it is picked up now.
    pub pickup: BranchId,
    /// That branch's name.
    pub now: String,
    /// The branches that serve, by name; the present one may no longer be among them.
    pub branches: Vec<(BranchId, String)>,
}

/// Why a patron may not move a hold now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PickupChangeRefusal {
    /// The Item already waits for the patron on the hold shelf of the pickup branch.
    #[error("the item already waits for the patron")]
    Waiting,
    /// The library does not let patrons move a hold in this state
    /// (`circulation.holds.patron_changes_pickup`).
    #[error("the library does not let patrons change the pickup of a hold in this state")]
    NotAllowed,
}

/// A hold placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldPlaced {
    /// The new hold.
    pub hold: HoldId,
    /// Its place in the queue.
    pub priority: u32,
    /// Where it is picked up.
    pub pickup: BranchId,
    /// What it costs, and when the patron pays (hold-fees.md, item 5).
    pub fee: Option<(HoldFeeDue, Money)>,
}

/// The hold a checked-in Item answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckinHold {
    /// The hold, and whether it is already set aside.
    pub found: HoldMatch,
    /// Where it is picked up.
    pub pickup: BranchId,
    /// Its note, when it has one (holds.md, item 7a).
    pub note: Option<String>,
}

/// A hold that took the Item of an expired one by itself (holds.md, item 18b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassedOn {
    /// The hold.
    pub hold: HoldId,
    /// Its patron.
    pub patron: PatronId,
    /// The Item it took.
    pub item: ItemId,
}

/// An Item set aside at the desk for a hold the checkin found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldAside {
    /// Which hold.
    pub hold: HoldId,
    /// The Item's barcode.
    pub barcode: String,
    /// The desk's branch, where the Item is.
    pub desk: BranchId,
    /// The desk of that branch the computer is at, where the Item waits
    /// (docs/specs/circulation/branch-desks.md, item 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_desk: Option<crate::branch_desks::BranchDeskId>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// What setting an Item aside did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetAside {
    /// Waiting here, or in transit to the pickup branch.
    pub found: Found,
    /// Where it is picked up.
    pub pickup: BranchId,
    /// The last day to pick it up, when it is waiting.
    pub expires_on: Option<Date>,
    /// How the patron learns that it waits; `None` when it was waiting already or travels.
    pub told: Option<PatronTold>,
}

/// How a patron learns that a hold waits for them (docs/specs/circulation/holds.md, item 15a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatronTold {
    /// By a message, by e-mail or to the phone.
    Message,
    /// By a notice the staff print and hand over: no address takes a message.
    Paper,
    /// Not at all: the patron takes no such notice.
    Nothing,
}

/// Why a hold was not placed or cancelled.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HoldRefused {
    /// The same form was sent before, and the hold it placed is there (holds.md, item 3c).
    #[error("this form was sent before")]
    AlreadySent,
    /// No patron has this id.
    #[error("no such patron")]
    UnknownPatron,
    /// No Item has this barcode.
    #[error("no such barcode")]
    UnknownBarcode,
    /// The pickup branch does not exist.
    #[error("no such branch")]
    UnknownBranch,
    /// The library picks up no hold at this branch (Koha: `libraryNotPickupLocation`;
    /// holds.md, item 5b).
    #[error("the branch takes no hold for pickup")]
    NoPickupThere,
    /// The days asked for are not taken (holds.md, items 3b and 9a).
    #[error(transparent)]
    Days(HoldDaysRefusal),
    /// The note is not taken (holds.md, item 7a).
    #[error(transparent)]
    Note(HoldNoteRefusal),
    /// The patron has no such hold.
    #[error("no such hold")]
    UnknownHold,
    /// The cancellation reason does not exist, or no longer does (item 21).
    #[error("no such cancellation reason")]
    UnknownReason,
    /// The Item cannot fill this hold: it is of another Instance, or the hold asks for
    /// another Item.
    #[error("the item cannot fill this hold")]
    WrongItem,
    /// The Item says no volume, or the library takes no hold by volume (volume-holds.md, items 2
    /// and 7).
    #[error("the item is of no volume that may be held")]
    NoVolumes,
    /// The book is of a partner library and came for one request, so it is held for nobody
    /// else (interlibrary-loan.md, item 38).
    #[error("the book is of a partner library")]
    OfPartner,
    /// The Item is on loan, so the hold is not set aside for it: another desk lent it
    /// between the check-in and the confirmation (item 15).
    #[error("the item was lent in the meantime")]
    ItemOnLoan,
    /// Another desk set the Item aside for someone else's hold in the meantime (item 15).
    #[error("the item was set aside for another hold in the meantime")]
    ItemForAnother,
    /// The Item was withdrawn in the meantime (item 15).
    #[error("the item was withdrawn in the meantime")]
    ItemWithdrawn,
    /// The Item was marked as lost in the meantime (item 15).
    #[error("the item was marked as lost in the meantime")]
    ItemLost,
    /// The Item took a status that fills no hold in the meantime (items 13 and 15).
    #[error("the item took a status that fills no hold in the meantime")]
    ItemOutOfUse,
    /// An Item of another edition was set aside for the same request in the meantime
    /// (any-edition.md, item 8).
    #[error("another edition was set aside for the same request")]
    OtherEdition,
    /// The hold is not one of several of a request, so no edition is taken out of it
    /// (any-edition.md, item 14).
    #[error("the hold is not part of a request")]
    NotInRequest,
    /// Any edition of the Work is not offered (any-edition.md, items 1, 2 and 4).
    #[error(transparent)]
    AnyEdition(#[from] AnyEditionRefusal),
    /// The library's rules refuse it.
    #[error(transparent)]
    Rules(#[from] HoldRefusal),
    /// The library's rules refuse it, and the exception that would place it is missing or
    /// refused.
    #[error(transparent)]
    Exception(HoldExceptionRefusal),
    /// The hold is waiting or in transit, so only the desk cancels it.
    #[error("the hold is already set aside")]
    SetAside,
    /// The hold is in the queue, so the patron cancels it at once and asks for nothing
    /// (Koha: `hold_not_waiting`; holds.md, item 42).
    #[error("the hold does not wait for pickup")]
    NotSetAside,
    /// The hold is waiting or in transit, so it cannot be suspended
    /// (Koha: `Koha::Exceptions::Hold::CannotSuspendFound`).
    #[error("a hold already set aside cannot be suspended")]
    SuspendSetAside,
    /// The patron may not move the hold now (patron-account.md, item 25b).
    #[error(transparent)]
    PickupChange(#[from] PickupChangeRefusal),
    /// The list's action names more holds than one action takes (holds.md, item 32).
    #[error("more than {most} holds at once")]
    TooManyAtOnce {
        /// The most one action takes.
        most: usize,
    },
    /// The Item read has no hold waiting for pickup (holds.md, item 39).
    #[error("the item has no hold waiting for pickup")]
    NoWaitingHold,
    /// The Item's hold is not past its last day, or has none recorded (holds.md, item 39).
    #[error("the hold is still within its pickup period")]
    NotPastLastDay(Option<Date>),
    /// The hold does not move in the queue (holds.md, item 57).
    #[error(transparent)]
    Move(#[from] QueueMoveRefusal),
    /// The move has no reason, or one that does not fit (holds.md, item 56).
    #[error(transparent)]
    MoveReason(#[from] MoveReasonRefusal),
}

impl HoldRefused {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::AlreadySent => "form-already-sent",
            Self::UnknownPatron => "checkout-error-unknown-patron",
            Self::UnknownBarcode => "checkout-error-unknown-barcode",
            Self::Days(refusal) => match refusal {
                HoldDaysRefusal::LastDayPast(_) => "checkout-error-hold-last-day",
                HoldDaysRefusal::FirstDayPast(_) => "hold-error-first-day-past",
                HoldDaysRefusal::LaterDayNotAllowed => "hold-error-later-day-not-allowed",
                HoldDaysRefusal::LastBeforeFirst { .. } => "hold-error-last-before-first",
                HoldDaysRefusal::FirstDayMissing => "hold-error-first-day-missing",
                HoldDaysRefusal::LastDayMissing => "hold-error-last-day-missing",
            },
            Self::Note(refusal) => match refusal {
                HoldNoteRefusal::NotAllowed => "hold-error-note-not-allowed",
                HoldNoteRefusal::TooLong(_) => "hold-error-note-too-long",
            },
            Self::UnknownBranch => "hold-error-unknown-branch",
            Self::NoPickupThere => "hold-error-no-pickup-there",
            Self::UnknownHold => "hold-error-unknown-hold",
            Self::UnknownReason => "hold-reason-error-unknown",
            Self::WrongItem => "hold-error-wrong-item",
            Self::OfPartner => "hold-error-of-partner",
            Self::NoVolumes => "hold-no-volumes",
            Self::ItemOnLoan => "hold-error-item-on-loan",
            Self::ItemForAnother => "hold-error-item-for-another",
            Self::ItemWithdrawn => "hold-error-item-withdrawn",
            Self::ItemLost => "hold-error-item-lost",
            Self::ItemOutOfUse => "hold-error-item-out-of-use",
            Self::OtherEdition => "hold-error-other-edition",
            Self::NotInRequest => "hold-error-not-in-request",
            Self::SetAside => "hold-error-set-aside",
            Self::NotSetAside => "hold-error-not-set-aside",
            Self::SuspendSetAside => "hold-error-suspend-set-aside",
            Self::PickupChange(PickupChangeRefusal::Waiting) => "opac-hold-pickup-waiting",
            Self::PickupChange(PickupChangeRefusal::NotAllowed) => "opac-hold-pickup-off",
            Self::TooManyAtOnce { .. } => "waiting-error-too-many",
            Self::NoWaitingHold => "waiting-collect-error-not-waiting",
            Self::NotPastLastDay(Some(_)) => "waiting-collect-error-not-past",
            Self::NotPastLastDay(None) => "waiting-collect-error-no-last-day",
            Self::Move(QueueMoveRefusal::NotInQueue) => "queue-error-not-in-queue",
            Self::Move(QueueMoveRefusal::Elsewhere { .. }) => "queue-error-elsewhere",
            Self::Move(QueueMoveRefusal::SamePosition { .. }) => "queue-error-same-position",
            Self::Move(QueueMoveRefusal::NoSuchPosition { .. }) => "queue-error-no-position",
            Self::MoveReason(MoveReasonRefusal::Missing) => "queue-error-no-reason",
            Self::MoveReason(MoveReasonRefusal::TooLong) => "queue-error-long-reason",
            Self::Exception(HoldExceptionRefusal::Reason(refusal)) => refusal.message_key(),
            Self::AnyEdition(refusal) => match refusal {
                AnyEditionRefusal::Off => "any-edition-error-off",
                AnyEditionRefusal::Serial => "any-edition-error-serial",
                AnyEditionRefusal::InParts => "any-edition-error-parts",
                // No edition serves for one same reason: say it.
                AnyEditionRefusal::TooFew {
                    serving: 0,
                    refusal: Some(refusal),
                } => rules_key(refusal),
                AnyEditionRefusal::TooFew { .. } => "any-edition-error-one",
            },
            Self::Rules(refusal)
            | Self::Exception(
                HoldExceptionRefusal::Needed(refusal) | HoldExceptionRefusal::NotPermitted(refusal),
            ) => rules_key(refusal),
        }
    }
}

/// Fluent key of the message of a refusal of the library's rules.
const fn rules_key(refusal: &HoldRefusal) -> &'static str {
    match refusal {
        HoldRefusal::AlreadyLent => "hold-error-already-lent",
        HoldRefusal::PickupNotValid | HoldRefusal::TitleAtPickup => "hold-error-pickup",
        HoldRefusal::Expired => "hold-error-expired",
        HoldRefusal::Restricted => "hold-error-restricted",
        HoldRefusal::DebtLimit { .. } => "hold-error-debt",
        HoldRefusal::HoldLimit { .. } => "hold-error-hold-limit",
        HoldRefusal::ItemAlreadyOnHold => "hold-error-item-already",
        HoldRefusal::NoReservesAllowed => "hold-error-not-allowed",
        HoldRefusal::TooManyHoldsForThisRecord { .. } => "hold-error-record-limit",
        HoldRefusal::TooManyReservesToday { .. } => "hold-error-day-limit",
        HoldRefusal::TooManyReserves { .. } => "hold-error-too-many",
        HoldRefusal::NotReservable => "hold-error-not-reservable",
        HoldRefusal::CannotReserveFromOtherBranches => "hold-error-other-branch",
        HoldRefusal::BranchNotInHoldGroup => "hold-error-not-in-group",
        HoldRefusal::PickupNotInHoldGroup => "hold-error-pickup-not-in-group",
        HoldRefusal::CannotBeTransferred => "hold-error-transfer-limit",
        HoldRefusal::OutOfCirculation => "hold-error-out-of-circulation",
        HoldRefusal::OnShelf => "hold-error-on-shelf",
        HoldRefusal::OtherOnShelf => "hold-error-other-on-shelf",
        // The desk is not held to `opacitemholds`; the API's patron is.
        HoldRefusal::ItemChoiceNotAllowed => "hold-error-item-choice-not-allowed",
        HoldRefusal::ItemChoiceRequired => "hold-error-item-choice-required",
        HoldRefusal::Damaged => "hold-error-damaged",
        HoldRefusal::TooYoung { .. } => "hold-error-too-young",
    }
}

/// A patron's hold as the staff see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatronHold {
    /// Which hold.
    pub id: HoldId,
    /// The Instance.
    pub instance: InstanceId,
    /// The Instance's title.
    pub title: String,
    /// The Item's barcode, for an Item hold.
    pub barcode: Option<String>,
    /// The pickup branch's name.
    pub pickup: String,
    /// The day it was placed.
    pub placed_on: Date,
    /// The day it enters the queue, when that was asked for (holds.md, item 3b).
    pub starts_on: Option<Date>,
    /// Its place in the queue; 0 when set aside.
    pub priority: u32,
    /// Set aside for the patron, or not yet.
    pub found: Option<Found>,
    /// The last day to pick it up, when it is waiting; before that, the day it leaves the
    /// queue by itself, if any.
    pub expires_on: Option<Date>,
    /// Whether it is suspended, and until when.
    pub suspended: Option<Suspension>,
    /// Its note, when it has one (holds.md, item 7a).
    pub note: Option<String>,
    /// What the patron may do to give it up.
    pub giving_up: GivingUp,
    /// The patron asked the staff to cancel it, wherever it stands now.
    pub asked_to_cancel: bool,
    /// Whether the patron may move it to another pickup branch.
    pub pickup_may_change: bool,
    /// The date of the edition, as recorded.
    pub date: Option<String>,
    /// The request for any edition it is part of
    /// (docs/specs/circulation/any-edition.md).
    pub request: Option<RequestId>,
    /// The branch the copy comes from (item 10).
    pub comes_from: Option<ComesFrom>,
    /// The volume it asks for (volume-holds.md, item 15).
    pub volume: Option<String>,
}

/// Where the copy of a hold comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComesFrom {
    /// This branch was asked to pull it.
    Asked(String),
    /// It left this branch on this day.
    Left(String, Date),
}

/// How a hold ended (holds.md, item 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEnding {
    /// The patron borrowed what was held.
    Filled,
    /// Cancelled at the desk, by the patron, or past its pickup day.
    Cancelled,
}

/// One of a patron's ended holds (holds.md, item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedHold {
    /// The Instance's title.
    pub title: String,
    /// The Item's barcode, when the hold had one.
    pub barcode: Option<String>,
    /// The pickup branch's name.
    pub pickup: String,
    /// The day it was placed.
    pub placed_on: Date,
    /// When it ended.
    pub ended_at: Zoned,
    /// How it ended.
    pub ending: HoldEnding,
    /// The cancellation reason's name as it was then.
    pub reason: Option<String>,
    /// The volume the hold asked for (docs/specs/circulation/volume-holds.md, item 15).
    pub volume: Option<String>,
}

/// Most ended holds a patron's history shows, the latest first.
pub const HOLD_HISTORY_LIMIT: usize = 500;

/// A patron's ended holds, the latest first, and how many there are in all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldHistory {
    /// At most [`HOLD_HISTORY_LIMIT`] ended holds, the latest first.
    pub holds: Vec<EndedHold>,
    /// How many ended holds the patron has.
    pub total: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_waiting_hold_is_asked_about_and_only_where_the_rule_allows() {
        let of = GivingUp::of;
        for asked in [false, true] {
            // A request kept by a hold back in the queue changes nothing there.
            assert_eq!(of(None, asked, false), GivingUp::Cancel);
            assert_eq!(of(Some(Found::InTransit), asked, true), GivingUp::AtTheDesk);
        }
        assert_eq!(of(Some(Found::Waiting), false, true), GivingUp::Ask);
        assert_eq!(of(Some(Found::Waiting), false, false), GivingUp::AtTheDesk);
        // The rule may have changed since the patron asked.
        assert_eq!(of(Some(Found::Waiting), true, false), GivingUp::Asked);
    }
}
