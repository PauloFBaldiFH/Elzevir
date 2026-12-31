// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a patron may place a hold, and where it may be picked up
//! (docs/specs/circulation/holds.md).

use std::collections::BTreeSet;

use elzevir_data::RuleKind;
use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::Date;

use crate::branch_group::BranchNetwork;
use crate::calendar::{Calendar, add_days};
use crate::catalog::{BranchId, InstanceId, ItemId, Money, PolicyId};
use crate::checkout::perl_whole;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::due_date::{DaysMode, open_days_forward};
use crate::patron::PatronCategoryId;
use crate::policy::HoldPlacer;
use crate::rule_branch::HoldRules;

/// One hold.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct HoldId(pub i64);

/// Surrogate key of a request that any of several titles meets
/// (docs/specs/circulation/any-edition.md).
///
/// Koha: `Koha::HoldGroup`
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct RequestId(pub i64);

/// A hold set aside for its patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// Waiting at the pickup branch (`W`).
    Waiting,
    /// In transit to the pickup branch (`T`).
    InTransit,
}

impl Found {
    /// The code stored, Koha's.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Waiting => "W",
            Self::InTransit => "T",
        }
    }

    /// The state of a stored code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        [Self::Waiting, Self::InTransit]
            .into_iter()
            .find(|found| found.code() == code)
    }
}

/// Where a hold stands in its queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueState {
    /// Waiting for an Item.
    Queued,
    /// Keeping its place, but no Item fills it (Koha: `suspend`). A hold set aside is never
    /// suspended.
    Suspended,
    /// Keeping its place, but its first day has not come (Koha: `reservedate` ahead).
    Later,
    /// Keeping its place, but no Item fills it: another hold of the same request is set aside
    /// (Koha: `Koha::HoldGroup::skip_non_target_holds_query`).
    PassedOver,
    /// Set aside for its patron.
    Found(Found),
}

impl QueueState {
    /// The state of a hold set aside as `found`, or else of one that stands as `in_queue`
    /// ([`crate::hold_days::state_in_queue`]) and whose request may have another hold set aside.
    #[must_use]
    pub const fn of(found: Option<Found>, in_queue: Self, other_set_aside: bool) -> Self {
        match (found, in_queue, other_set_aside) {
            (Some(found), _, _) => Self::Found(found),
            (None, Self::Queued, true) => Self::PassedOver,
            (None, in_queue, _) => in_queue,
        }
    }
}

/// A hold in an Instance's queue, as `hold_for_item` sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueuedHold {
    /// Which hold.
    pub id: HoldId,
    /// The branch of its patron.
    pub patron_branch: BranchId,
    /// Whose rules decide it.
    pub rules_of: HoldRules,
    /// Where it is picked up.
    pub pickup: BranchId,
    /// Its place in the queue; 0 when set aside.
    pub priority: u32,
    /// Queued, suspended or set aside.
    pub state: QueueState,
    /// The Item it asks for or was set aside with.
    pub item: Option<ItemId>,
}

/// The hold an Item answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldMatch {
    /// The Item is waiting for this hold.
    Waiting(HoldId),
    /// The Item is in transit for this hold.
    InTransit(HoldId),
    /// The Item can fill this hold, the first in the queue it may fill.
    Reserved(HoldId),
}

impl HoldMatch {
    /// The hold.
    #[must_use]
    pub const fn hold(self) -> HoldId {
        match self {
            Self::Waiting(hold) | Self::InTransit(hold) | Self::Reserved(hold) => hold,
        }
    }
}

/// A pair of branches between which the Items of a policy may not travel
/// (docs/specs/circulation/transfers.md, item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferLimit {
    /// The circulation policy.
    pub policy: PolicyId,
    /// The branch the Item would leave.
    pub from: BranchId,
    /// The branch it would go to.
    pub to: BranchId,
}

/// Whether an Item of `policy` may travel from `from` to `to`; it may always stay.
///
/// Koha: `Koha::Item::can_be_transferred` (`BranchTransferLimitsType` `itemtype`).
#[must_use]
pub fn may_travel(
    limits: &[TransferLimit],
    policy: PolicyId,
    from: BranchId,
    to: BranchId,
) -> bool {
    from == to || !limits.contains(&TransferLimit { policy, from, to })
}

/// Whether an Item fills no hold at all: it is not for loan, its status is one of the library's
/// `left_out`, or it is damaged in a library where `holds_on_damaged` is off. An Item with
/// another negative status, such as on order, may fill one.
///
/// Koha: `C4::Reserves::CheckReserves` (`AllowHoldsOnDamagedItems`,
/// `SkipHoldTrapOnNotForLoanValue`; `TrapHoldsOnOrder` on).
#[must_use]
pub fn kept_from_holds(
    not_for_loan: i64,
    left_out: &[i64],
    damaged: bool,
    holds_on_damaged: bool,
) -> bool {
    not_for_loan > 0 || left_out.contains(&not_for_loan) || (damaged && !holds_on_damaged)
}

/// The hold the Item answers, if any: a hold already set aside with it, or else the first
/// hold in the queue the rules let it fill, passing over suspended holds, holds for a later day,
/// holds whose request has another hold set aside, and holds picked up where it may not travel
/// from where it is. `queue` holds the Instance's holds, and `kept_out` is [`kept_from_holds`]
/// of the Item.
///
/// Koha: `C4::Reserves::CheckReserves` and `_Findgroupreserve` (`suspend = 0`; without the
/// holds queue, `LocalHoldsPriority` and item groups; `TrapHoldsOnOrder` on).
#[must_use]
pub fn hold_for_item(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    queue: &[QueuedHold],
    item: &HoldItem,
    kept_out: bool,
) -> Option<HoldMatch> {
    if kept_out {
        return None;
    }
    let mut candidates: Vec<&QueuedHold> = queue
        .iter()
        .filter(|hold| hold.item.is_none() || hold.item == Some(item.id))
        .collect();
    candidates.sort_by_key(|hold| (hold.priority, hold.id));
    for hold in &candidates {
        match hold.state {
            QueueState::Found(Found::Waiting) => return Some(HoldMatch::Waiting(hold.id)),
            QueueState::Found(Found::InTransit) => return Some(HoldMatch::InTransit(hold.id)),
            QueueState::Queued
            | QueueState::Suspended
            | QueueState::Later
            | QueueState::PassedOver => {}
        }
    }
    candidates
        .into_iter()
        .filter(|hold| hold.state == QueueState::Queued && hold.priority > 0)
        .find(|hold| serves(rules, network, hold, item))
        .map(|hold| HoldMatch::Reserved(hold.id))
}

/// Whether the Item fills the hold by its rules, and may travel to its pickup branch.
#[must_use]
pub fn serves(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    hold: &QueuedHold,
    item: &HoldItem,
) -> bool {
    may_fill(rules, network, hold, item)
        && may_travel(network.limits, item.policy, item.holding, hold.pickup)
}

/// Whether the Item is asked for at the shelf for the hold: it [`serves`] it, and a rule that
/// wants the pickup in the patron's group is obeyed. An Item that is returned fills such a
/// hold anyway, as in Koha (docs/specs/operations/branch-groups.md, item 9).
///
/// Koha: `C4::HoldsQueue::_can_item_fill_request` (`patrongroup`).
#[must_use]
pub fn serves_from_shelf(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    hold: &QueuedHold,
    item: &HoldItem,
) -> bool {
    let (_, fulfillment) = filling_rule(rules, hold, item);
    serves(rules, network, hold, item)
        && (fulfillment != "patrongroup" || network.share_holds(hold.patron_branch, hold.pickup))
}

/// `holdallowed` and `hold_fulfillment_policy` for the Item that would fill the hold.
fn filling_rule<'a>(
    rules: &'a [CirculationRule],
    hold: &QueuedHold,
    item: &HoldItem,
) -> (&'a str, &'a str) {
    let scope = RuleScopeKey {
        branch: Some(hold.rules_of.branch(item.home, hold.patron_branch)),
        category: None,
        policy: Some(item.policy),
    };
    (
        rule_value(rules, RuleKind::Holdallowed, &scope).unwrap_or("from_any_library"),
        rule_value(rules, RuleKind::HoldFulfillmentPolicy, &scope).unwrap_or("any"),
    )
}

/// Whether the rules let the Item fill the hold.
fn may_fill(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    hold: &QueuedHold,
    item: &HoldItem,
) -> bool {
    let (allowed, fulfillment) = filling_rule(rules, hold, item);
    let allowed_ok = match allowed {
        "not_allowed" => false,
        "from_local_hold_group" => network.share_holds(item.home, hold.patron_branch),
        "from_home_library" => item.home == hold.patron_branch,
        _ => true,
    };
    let pickup_ok = match fulfillment {
        "holdgroup" => network.share_holds(item.home, hold.pickup),
        "homebranch" => hold.pickup == item.home,
        "holdingbranch" => hold.pickup == item.holding,
        _ => true,
    };
    allowed_ok && pickup_ok
}

/// The last day to pick up a hold that waits `days` days since `since`: each of them an open
/// day of the pickup branch when `open_days` gives its calendar and the days mode of the loan
/// rule, any day otherwise. A calendar with no open day ahead counts any day, where Koha
/// stops with an error, and a period past the calendar's end waits until its last day.
///
/// Koha: `Koha::Hold::set_waiting`, `ExcludeHolidaysFromMaxPickUpDelay`,
/// `Koha::Calendar::days_forward`.
#[must_use]
pub fn last_pickup_day(since: Date, days: u32, open_days: Option<(DaysMode, &Calendar)>) -> Date {
    let Some(last) = add_days(since, days) else {
        return Date::MAX;
    };
    open_days
        .and_then(|(mode, calendar)| open_days_forward(since, days, mode, calendar).ok())
        .unwrap_or(last)
}

/// Whether a hold whose last day to pick up was `last`, before `today`, is cancelled today
/// when closed days defer it: on an open day of its branch, or on a closed one when an open
/// day has already gone by since, as after a run that did not happen.
///
/// Koha: `C4::Reserves::CancelExpiredReserves`, `ExpireReservesOnHolidays` off,
/// `Koha::Calendar::has_business_days_between`.
#[must_use]
pub fn expires_despite_closed_days(last: Date, today: Date, calendar: &Calendar) -> bool {
    if !calendar.is_closed(today) {
        return true;
    }
    last.series(jiff::Span::new().days(1))
        .skip(1)
        .take_while(|day| *day < today)
        .any(|day| !calendar.is_closed(day))
}

/// How many days a waiting hold waits: the rule `holds_pickup_period`, or
/// `ReservesMaxPickUpDelay` (7).
///
/// Koha: `Koha::Hold::set_waiting`.
#[must_use]
pub fn pickup_days(rules: &[CirculationRule], at: &RuleScopeKey) -> u32 {
    days_of(rules, RuleKind::HoldsPickupPeriod, at).unwrap_or(7)
}

/// How many days a waiting hold that asked for a loan back waits: the rule
/// `recall_shelf_time`, or those of any hold (docs/specs/circulation/recall.md, item 18b).
///
/// Koha: `Koha::Recall::calc_expirationdate`.
#[must_use]
pub fn recalled_pickup_days(rules: &[CirculationRule], at: &RuleScopeKey) -> u32 {
    days_of(rules, RuleKind::RecallShelfTime, at).unwrap_or_else(|| pickup_days(rules, at))
}

fn days_of(rules: &[CirculationRule], kind: RuleKind, at: &RuleScopeKey) -> Option<u32> {
    rule_value(rules, kind, at)
        .filter(|value| !value.is_empty())
        .map(perl_whole)
}

/// Why a hold cannot be placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HoldRefusal {
    /// The pickup branch does not serve the Item, or any Item of the Instance.
    #[error("the pickup branch is not valid")]
    PickupNotValid,
    /// The patron's enrolment ended, and the library takes no hold from such a patron
    /// (`expired`).
    #[error("the enrolment has ended")]
    Expired,
    /// The patron is suspended (`restricted`).
    #[error("the patron is restricted")]
    Restricted,
    /// The patron owes more than the limit (`debt_limit`).
    #[error("the patron owes {owed:?}, more than {limit:?}")]
    DebtLimit {
        /// The balance.
        owed: Money,
        /// `maxoutstanding`.
        limit: Money,
    },
    /// The patron has as many holds as allowed (`hold_limit`).
    #[error("the patron has {limit} holds already")]
    HoldLimit {
        /// `maxreserves`.
        limit: u32,
    },
    /// The patron already has a hold on this Item (`itemAlreadyOnHold`).
    #[error("the patron already holds this item")]
    ItemAlreadyOnHold,
    /// The rules allow no holds (`noReservesAllowed`).
    #[error("no holds are allowed")]
    NoReservesAllowed,
    /// As many holds on this Instance as allowed (`tooManyHoldsForThisRecord`).
    #[error("too many holds on this record")]
    TooManyHoldsForThisRecord {
        /// `holds_per_record`.
        limit: u32,
    },
    /// As many holds placed today as allowed (`tooManyReservesToday`).
    #[error("too many holds today")]
    TooManyReservesToday {
        /// `holds_per_day`.
        limit: u32,
    },
    /// As many holds as allowed (`tooManyReserves`).
    #[error("too many holds")]
    TooManyReserves {
        /// `reservesallowed` or `max_holds`.
        limit: u32,
    },
    /// Holds on this Item are not allowed (`notReservable`).
    #[error("this item cannot be held")]
    NotReservable,
    /// Only patrons of the Item's home branch may hold it (`cannotReserveFromOtherBranches`).
    #[error("only patrons of the item's branch may hold it")]
    CannotReserveFromOtherBranches,
    /// Only patrons of the Item's hold group may hold it (`branchNotInHoldGroup`).
    #[error("the patron's branch is not in the item's hold group")]
    BranchNotInHoldGroup,
    /// The rule asks for a pickup branch in the group of the Item's branch or of the patron's,
    /// and the one asked for is not (`pickupNotInHoldGroup`).
    #[error("the pickup branch is not in the hold group")]
    PickupNotInHoldGroup,
    /// A transfer limit keeps the Item from the pickup branch (`cannotBeTransferred`).
    #[error("the item may not travel to the pickup branch")]
    CannotBeTransferred,
    /// The Item is lost, withdrawn or not for loan, so no hold is placed on it
    /// (Koha: `IsAvailableForItemLevelRequest` returns 0 before reading `onshelfholds`).
    #[error("the item is lost, withdrawn or not for loan")]
    OutOfCirculation,
    /// The Item is on the shelf and `onshelfholds` is "If any unavailable" (0, also the
    /// value without a rule): only an Item on loan, ordered or set aside may be held.
    #[error("the item is on the shelf")]
    OnShelf,
    /// An Item of the record is on the shelf for this patron and `onshelfholds` is "If all
    /// unavailable" (2).
    #[error("an item of the record is on the shelf")]
    OtherOnShelf,
    /// The patron asked for this Item, and `opacitemholds` is "N" for it: the OPAC offers
    /// only the next Item available (Koha: `opac-reserve.pl` leaves the Item unchosen).
    #[error("the patron may not choose this item")]
    ItemChoiceNotAllowed,
    /// The patron asked for any Item, and `opacitemholds` is "F" for an Item the patron
    /// could hold: the OPAC asks for a specific Item (Koha: `force_hold`).
    #[error("the patron must choose an item")]
    ItemChoiceRequired,
    /// The Item is damaged and the library takes no hold on damaged Items (`damaged`).
    #[error("the item is damaged")]
    Damaged,
    /// The patron has an Item of the Instance on loan, and the library takes no hold on it
    /// then (`alreadypossession`).
    #[error("the patron already has this title on loan")]
    AlreadyLent,
    /// The title is on the shelf of the pickup branch, and the library has this patron fetch
    /// it there (`items_available`).
    #[error("the pickup branch has the title on the shelf")]
    TitleAtPickup,
    /// The patron is younger than the Work's audience (`ageRestricted`).
    #[error("the title is for ages {from} and up")]
    TooYoung {
        /// The age the audience starts at.
        from: u8,
    },
}

impl HoldRefusal {
    /// Koha's name of the reason, as its REST API gives it.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::PickupNotValid => "pickup",
            Self::Expired => "expired",
            Self::Restricted => "restricted",
            Self::DebtLimit { .. } => "debt_limit",
            Self::HoldLimit { .. } => "hold_limit",
            Self::ItemAlreadyOnHold => "itemAlreadyOnHold",
            Self::NoReservesAllowed => "noReservesAllowed",
            Self::TooManyHoldsForThisRecord { .. } => "tooManyHoldsForThisRecord",
            Self::TooManyReservesToday { .. } => "tooManyReservesToday",
            Self::TooManyReserves { .. } => "tooManyReserves",
            Self::NotReservable => "notReservable",
            Self::CannotReserveFromOtherBranches => "cannotReserveFromOtherBranches",
            Self::BranchNotInHoldGroup => "branchNotInHoldGroup",
            Self::PickupNotInHoldGroup => "pickupNotInHoldGroup",
            Self::CannotBeTransferred => "cannotBeTransferred",
            // Koha gives no code for these: its forms leave such an Item unchosen.
            Self::OutOfCirculation => "notAvailable",
            Self::OnShelf => "onShelfHoldsNotAllowed",
            Self::OtherOnShelf => "itemsAvailable",
            Self::ItemChoiceNotAllowed => "itemHoldNotAllowed",
            Self::ItemChoiceRequired => "itemHoldRequired",
            Self::Damaged => "damaged",
            Self::AlreadyLent => "alreadypossession",
            Self::TitleAtPickup => "items_available",
            Self::TooYoung { .. } => "ageRestricted",
        }
    }
}

/// The library's settings for holds, with Koha's defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HoldSettings {
    /// `maxoutstanding`: a balance above it blocks holds; `None` does not limit. Zero is a
    /// limit: any balance above zero blocks (Koha's `0.00`, which Perl reads as true).
    pub max_outstanding: Option<Money>,
    /// `maxreserves`: the most holds a patron may have; `None` does not limit.
    pub max_reserves: Option<u32>,
    /// Whether a patron whose enrolment ended places none (`BlockExpiredPatronOpacActions`
    /// with `hold`); never asked of the staff.
    pub refuse_expired: bool,
}

/// The pickup branch a hold placed by the staff starts with (Koha:
/// `DefaultHoldPickupLocation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldPickup {
    /// The branch the staff member works at.
    Desk,
    /// The Item's home branch.
    ItemHome,
    /// The branch the Item is at.
    ItemHolding,
}

impl HoldPickup {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Desk => "loggedinlibrary",
            Self::ItemHome => "homebranch",
            Self::ItemHolding => "holdingbranch",
        }
    }

    /// The value with this name.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"loggedinlibrary" => Some(Self::Desk),
            b"homebranch" => Some(Self::ItemHome),
            b"holdingbranch" => Some(Self::ItemHolding),
            _ => None,
        }
    }
}

/// The Koha defaults, for unit tests; operations take theirs from
/// [`crate::policy::CirculationPolicy`].
#[cfg(test)]
impl Default for HoldSettings {
    fn default() -> Self {
        crate::policy::CirculationPolicy::koha_defaults().hold(HoldPlacer::Patron)
    }
}

/// What a network that keeps its branches apart allows of the holds of a patron
/// (docs/specs/circulation/branch-rules.md, item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldsApart {
    /// Items of any branch: the branches are not kept apart, or holds go between them (Koha:
    /// `canreservefromotherbranches`).
    No,
    /// Items of the patron's branch, picked up anywhere: placed by who works at every branch.
    AnyPickup,
    /// Items of the patron's branch, picked up there: placed by the patron, or by who works
    /// at that branch.
    OwnPickup,
    /// Nothing: placed by who does not work at the patron's branch.
    Nowhere,
}

impl HoldsApart {
    /// Whether the patron of `patron` is refused an Item that belongs to `home`.
    #[must_use]
    pub fn refuses(self, patron: BranchId, home: BranchId) -> bool {
        self != Self::No && patron != home
    }

    /// The same when the patron asks, in the OPAC or the API.
    #[must_use]
    pub const fn for_the_patron(self) -> Self {
        match self {
            Self::No => Self::No,
            Self::AnyPickup | Self::OwnPickup | Self::Nowhere => Self::OwnPickup,
        }
    }
}

/// The patron asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldPatron {
    /// The patron's branch.
    pub branch: BranchId,
    /// Whose rules decide the patron's holds (Koha: `ReservesControlBranch`).
    pub rules_of: HoldRules,
    /// Whether only the Items of the patron's branch are held.
    pub apart: HoldsApart,
    /// The patron's category.
    pub category: PatronCategoryId,
    /// Whether the enrolment ended before today.
    pub expired: bool,
    /// Suspended today.
    pub suspended: bool,
    /// Debits and credits still outstanding, credits counting against debits.
    pub balance: Money,
}

impl HoldPatron {
    /// The branch whose rules decide a hold of the patron on `item`.
    #[must_use]
    pub const fn rules_branch(&self, item: &HoldItem) -> BranchId {
        self.rules_of.branch(item.home, self.branch)
    }
}

/// A hold the patron already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentHold {
    /// On which Instance.
    pub instance: InstanceId,
    /// The Item of an Item hold.
    pub item: Option<ItemId>,
    /// The policy of that Item.
    pub policy: Option<PolicyId>,
    /// The branch that Item belongs to.
    pub home: Option<BranchId>,
    /// The day it was placed.
    pub placed_on: Date,
    /// The request for any of several titles it is part of.
    pub request: Option<RequestId>,
}

/// How many holds `holds` are for the limits: those of one request are one
/// (docs/specs/circulation/any-edition.md, item 6).
///
/// Koha: `Koha::Holds::count_holds`, the count of `CanItemBeReserved`.
#[must_use]
pub fn count_holds<'a>(holds: impl IntoIterator<Item = &'a CurrentHold>) -> usize {
    let mut requests = BTreeSet::new();
    holds
        .into_iter()
        .filter(|hold| hold.request.is_none_or(|request| requests.insert(request)))
        .count()
}

/// An Item of the Instance asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldItem {
    /// Which Item.
    pub id: ItemId,
    /// Its home branch.
    pub home: BranchId,
    /// Where it is now.
    pub holding: BranchId,
    /// Its circulation policy.
    pub policy: PolicyId,
}

/// Where an Item stands when a hold is asked for, as `onshelfholds` reads it
/// (docs/specs/circulation/holds.md, item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldShelf {
    /// On the shelf: none of the states below.
    OnShelf,
    /// On loan, ordered (a negative "not for loan" value) or set aside for a hold, waiting
    /// or in transit.
    Out,
    /// Lost, withdrawn, or with a positive "not for loan" value. A damaged Item is not out
    /// of circulation: [`ShelvedItem::kept_damaged`] says when it takes no hold.
    OutOfCirculation,
}

/// An Item of the Instance asked for, with where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShelvedItem {
    /// The Item.
    pub item: HoldItem,
    /// Where it stands.
    pub shelf: HoldShelf,
    /// Damaged, in a library that takes no hold on damaged Items (Koha:
    /// `AllowHoldsOnDamagedItems` off).
    pub kept_damaged: bool,
}

/// The value of `onshelfholds` (Koha: `get_onshelfholds_policy`, 0 without a rule). Koha
/// compares the stored text as a number, so a value that is neither 1 nor 2 is 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnShelfHolds {
    /// 0, "If any unavailable": the Item asked for must be out.
    IfAnyUnavailable,
    /// 1, "Yes".
    Allowed,
    /// 2, "If all unavailable": no Item of the record may be on the shelf for this patron.
    IfAllUnavailable,
}

impl OnShelfHolds {
    /// The rule for `item` and `patron`: the Item's current branch, the patron's category
    /// and the Item's policy.
    ///
    /// Koha: `Koha::CirculationRules::get_onshelfholds_policy`.
    #[must_use]
    pub fn for_item(rules: &[CirculationRule], patron: &HoldPatron, item: &HoldItem) -> Self {
        let scope = RuleScopeKey {
            branch: Some(item.holding),
            category: Some(patron.category),
            policy: Some(item.policy),
        };
        match rule_value(rules, RuleKind::Onshelfholds, &scope).map(perl_whole) {
            Some(1) => Self::Allowed,
            Some(2) => Self::IfAllUnavailable,
            _ => Self::IfAnyUnavailable,
        }
    }
}

/// The value of `opacitemholds`: whether a patron placing a hold may, or must, choose the
/// Item. The staff desk does not read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpacItemHolds {
    /// "N": the patron holds the next Item available only.
    NotAllowed,
    /// "Y", and any value other than "N" or "F", no rule included: the patron may choose.
    Allowed,
    /// "F": the patron must choose an Item.
    Forced,
}

impl OpacItemHolds {
    /// The rule for `item` and `patron`: the Item's home branch, the patron's category and
    /// the Item's policy. Koha compares the value with `ne 'N'` and `eq 'F'`, so a missing
    /// rule allows the choice.
    ///
    /// Koha: `Koha::CirculationRules::get_opacitemholds_policy`, `opac-reserve.pl`.
    #[must_use]
    pub fn for_item(rules: &[CirculationRule], patron: &HoldPatron, item: &HoldItem) -> Self {
        let scope = RuleScopeKey {
            branch: Some(item.home),
            category: Some(patron.category),
            policy: Some(item.policy),
        };
        match rule_value(rules, RuleKind::Opacitemholds, &scope) {
            Some("N") => Self::NotAllowed,
            Some("F") => Self::Forced,
            _ => Self::Allowed,
        }
    }
}

/// What the patron's hold form offers for a record: the next Item available, and which
/// Items may be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldChoices {
    /// Whether "the next Item available" is offered.
    pub any_item: bool,
    /// The Items the patron may choose, in the record's order.
    pub items: Vec<ItemId>,
    /// The branches shown but closed: the title is on the shelf there.
    pub closed: Vec<BranchId>,
}

/// What is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldTarget {
    /// This Item.
    Item(ItemId),
    /// Any Item of the Instance.
    Record,
}

/// Everything the check reads.
#[derive(Debug, Clone, Copy)]
pub struct HoldRequestFacts<'a> {
    /// The rules.
    pub rules: &'a [CirculationRule],
    /// The patron.
    pub patron: &'a HoldPatron,
    /// The patron's holds.
    pub holds: &'a [CurrentHold],
    /// The Instance.
    pub instance: InstanceId,
    /// Its Items, in the order they were added, with where each stands.
    pub items: &'a [ShelvedItem],
    /// The branches that take holds for pickup (docs/specs/circulation/holds.md, item 5b).
    pub branches: &'a [BranchId],
    /// The transfer limits of the Items' policies and the groups of branches.
    pub network: BranchNetwork<'a>,
    /// Today, in the library's time zone.
    pub today: Date,
    /// Who places the hold: the patron, on the OPAC or the API, is held to `opacitemholds`.
    pub placer: HoldPlacer,
    /// The patron has an Item of the Instance on loan, in a library that takes no hold on it
    /// then (Koha: `AllowHoldsOnPatronsPossessions` off).
    pub already_lent: bool,
    /// The age the Work's audience starts at, when the patron is younger and the library
    /// minds it (docs/specs/circulation/checkout.md, item 23f).
    pub younger_than: Option<u8>,
    /// The pickup branches closed to this patron, from [`closed_pickups`].
    pub closed: &'a [BranchId],
}

/// An Item as the pickup rule of a title on the shelf reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemAtBranch {
    /// Where it is now.
    pub holding: BranchId,
    /// Its "not for loan" value.
    pub not_for_loan: i64,
    /// Whether it is on loan.
    pub lent: bool,
}

/// The branches with an Item of the title on the shelf, where a patron told to fetch it
/// there picks up no hold (docs/specs/circulation/holds.md, item 4.10). As in Koha, only a
/// loan and a "not for loan" value take the Item off the shelf here: one that is lost,
/// damaged, withdrawn or waiting for another patron still closes its branch.
///
/// Koha: `opac-reserve.pl` (`not_available_at`).
#[must_use]
pub fn closed_pickups(items: &[ItemAtBranch]) -> Vec<BranchId> {
    let mut closed: Vec<BranchId> = items
        .iter()
        .filter(|item| item.not_for_loan == 0 && !item.lent)
        .map(|item| item.holding)
        .collect();
    closed.sort_unstable();
    closed.dedup();
    closed
}

/// Whether a hold of `target` for pickup at `pickup` can be placed.
///
/// # Errors
///
/// The first [`HoldRefusal`], in the order Koha's REST API checks: the pickup branch, the
/// patron, then the rules.
///
/// Koha: `Koha::REST::V1::Holds::add`.
pub fn check_hold(
    facts: &HoldRequestFacts<'_>,
    target: HoldTarget,
    pickup: BranchId,
    settings: &HoldSettings,
) -> Result<(), HoldRefusal> {
    let asked: Vec<&ShelvedItem> = match target {
        HoldTarget::Item(id) => facts
            .items
            .iter()
            .filter(|shelved| shelved.item.id == id)
            .collect(),
        HoldTarget::Record => facts.items.iter().collect(),
    };
    let serves = asked.iter().any(|shelved| {
        pickup_locations(
            facts.rules,
            facts.patron,
            &shelved.item,
            &facts.network,
            facts.branches,
        )
        .contains(&pickup)
    });
    if !serves {
        let home = facts.patron.branch;
        let outside_the_group = |shelved: &&ShelvedItem| {
            let (_, fulfillment) = branch_item_rule(facts.rules, facts.patron, &shelved.item);
            matches!(fulfillment, "holdgroup" | "patrongroup")
        };
        let refuses = |shelved: &&ShelvedItem| facts.patron.apart.refuses(home, shelved.item.home);
        return Err(if !asked.is_empty() && asked.iter().all(refuses) {
            HoldRefusal::CannotReserveFromOtherBranches
        } else if !asked.is_empty() && asked.iter().all(outside_the_group) {
            HoldRefusal::PickupNotInHoldGroup
        } else {
            HoldRefusal::PickupNotValid
        });
    }
    check_patron(facts.patron, count_holds(facts.holds), settings)?;
    if facts.closed.contains(&pickup) {
        return Err(HoldRefusal::TitleAtPickup);
    }
    // Koha: `CanBookBeReserved` asks it of the record before any of its Items.
    if facts.already_lent && target == HoldTarget::Record {
        return Err(HoldRefusal::AlreadyLent);
    }
    if facts.placer == HoldPlacer::Patron
        && target == HoldTarget::Record
        && offered(facts).any(|(_, choice)| choice == OpacItemHolds::Forced)
    {
        return Err(HoldRefusal::ItemChoiceRequired);
    }
    // `serves` above proves at least one Item is asked for, so `last` is always replaced.
    let mut last = HoldRefusal::PickupNotValid;
    for shelved in asked {
        let checked = check_item(facts, shelved, Some(pickup))
            .and_then(|()| check_shelf(facts, shelved))
            .and_then(|()| check_choice(facts, shelved, target));
        match checked {
            Ok(()) => return Ok(()),
            Err(refusal) => last = refusal,
        }
    }
    Err(last)
}

/// Whether the staff may place, through a desk exception, a hold that [`check_hold`]
/// refused: any but a second hold of the patron on the same Item. A patron never does.
///
/// Koha: `reserve/request.pl` and `reserve/placerequest.pl` (`AllowHoldPolicyOverride`).
#[must_use]
pub fn passes_by_exception(facts: &HoldRequestFacts<'_>, target: HoldTarget) -> bool {
    let held_already = match target {
        HoldTarget::Item(id) => facts.holds.iter().any(|hold| hold.item == Some(id)),
        HoldTarget::Record => false,
    };
    facts.placer == HoldPlacer::Staff && !held_already
}

/// The patron may not choose an Item whose `opacitemholds` is "N".
fn check_choice(
    facts: &HoldRequestFacts<'_>,
    shelved: &ShelvedItem,
    target: HoldTarget,
) -> Result<(), HoldRefusal> {
    let chosen = matches!(target, HoldTarget::Item(_));
    if chosen
        && facts.placer == HoldPlacer::Patron
        && OpacItemHolds::for_item(facts.rules, facts.patron, &shelved.item)
            == OpacItemHolds::NotAllowed
    {
        return Err(HoldRefusal::ItemChoiceNotAllowed);
    }
    Ok(())
}

/// The Items Koha's OPAC form offers this patron, any pickup branch, each with its
/// `opacitemholds`.
///
/// Koha: `opac-reserve.pl` (`CanItemBeReserved` and `IsAvailableForItemLevelRequest`).
fn offered<'a>(
    facts: &'a HoldRequestFacts<'a>,
) -> impl Iterator<Item = (ItemId, OpacItemHolds)> + 'a {
    facts
        .items
        .iter()
        .filter(|shelved| {
            check_item(facts, shelved, None)
                .and_then(|()| check_shelf(facts, shelved))
                .is_ok()
        })
        .map(|shelved| {
            (
                shelved.item.id,
                OpacItemHolds::for_item(facts.rules, facts.patron, &shelved.item),
            )
        })
}

/// What the patron's hold form offers: "the next Item available" when some Item may be
/// held and none forces a choice, and each Item whose `opacitemholds` is not "N".
///
/// Nothing is offered when every branch is closed to the patron.
///
/// Koha: `opac-reserve.pl` (`holdable`, `itemholdable` and `force_hold`).
#[must_use]
pub fn hold_choices(facts: &HoldRequestFacts<'_>) -> HoldChoices {
    let nowhere = facts
        .branches
        .iter()
        .all(|branch| facts.closed.contains(branch));
    let offered: Vec<(ItemId, OpacItemHolds)> = if nowhere {
        Vec::new()
    } else {
        offered(facts).collect()
    };
    HoldChoices {
        any_item: !offered.is_empty()
            && offered
                .iter()
                .all(|(_, choice)| *choice != OpacItemHolds::Forced),
        items: offered
            .iter()
            .filter(|(_, choice)| *choice != OpacItemHolds::NotAllowed)
            .map(|(item, _)| *item)
            .collect(),
        closed: facts.closed.to_vec(),
    }
}

/// Whether the Item may be held where it stands: the forms of Koha's desk and OPAC offer
/// an Item, or a record, only when one of its Items passes this and `CanItemBeReserved`.
///
/// Koha: `C4::Reserves::IsAvailableForItemLevelRequest` (without a pickup branch, as
/// `opac-reserve.pl` and `reserve/request.pl` call it), `ItemsAnyAvailableAndNotRestricted`.
fn check_shelf(facts: &HoldRequestFacts<'_>, shelved: &ShelvedItem) -> Result<(), HoldRefusal> {
    if shelved.shelf == HoldShelf::OutOfCirculation {
        return Err(HoldRefusal::OutOfCirculation);
    }
    match OnShelfHolds::for_item(facts.rules, facts.patron, &shelved.item) {
        OnShelfHolds::IfAnyUnavailable if shelved.shelf == HoldShelf::OnShelf => {
            Err(HoldRefusal::OnShelf)
        }
        OnShelfHolds::IfAllUnavailable if any_on_shelf(facts) => Err(HoldRefusal::OtherOnShelf),
        OnShelfHolds::Allowed | OnShelfHolds::IfAnyUnavailable | OnShelfHolds::IfAllUnavailable => {
            Ok(())
        }
    }
}

/// Whether an Item of the record is on the shelf that the patron could hold under the
/// rules, any pickup branch; an Item the rules refuse this patron does not count.
///
/// Koha: `C4::Reserves::ItemsAnyAvailableAndNotRestricted`.
fn any_on_shelf(facts: &HoldRequestFacts<'_>) -> bool {
    facts
        .items
        .iter()
        .filter(|shelved| shelved.shelf == HoldShelf::OnShelf)
        .any(|shelved| check_item(facts, shelved, None).is_ok())
}

/// Whether the patron may place holds at all.
///
/// # Errors
///
/// The first [`HoldRefusal`] that holds for every hold of the patron, in Koha's order.
///
/// Koha: `Koha::Patron::can_place_holds`.
pub fn check_patron(
    patron: &HoldPatron,
    holds: usize,
    settings: &HoldSettings,
) -> Result<(), HoldRefusal> {
    if patron.expired && settings.refuse_expired {
        return Err(HoldRefusal::Expired);
    }
    if patron.suspended {
        return Err(HoldRefusal::Restricted);
    }
    if let Some(limit) = settings.max_outstanding
        && patron.balance > limit
    {
        return Err(HoldRefusal::DebtLimit {
            owed: patron.balance,
            limit,
        });
    }
    if let Some(limit) = settings.max_reserves
        && limit != 0
        && holds >= usize::try_from(limit).unwrap_or(usize::MAX)
    {
        return Err(HoldRefusal::HoldLimit { limit });
    }
    Ok(())
}

/// The value of a rule, `None` when there is no rule.
fn rule_value<'a>(
    rules: &'a [CirculationRule],
    kind: RuleKind,
    at: &RuleScopeKey,
) -> Option<&'a str> {
    effective_rule(rules, kind, at).map(|rule| rule.value.as_str())
}

/// Whether the rule `waiting_hold_cancellation` lets a patron ask to cancel a hold waiting
/// for pickup, read at the branch whose rules decide the hold, the patron's category and the
/// policy of the Item set aside: any value but empty and "0" (docs/specs/circulation/holds.md, item 42).
///
/// Koha: `Koha::Hold::cancellation_requestable_from_opac`
#[must_use]
pub fn may_ask_to_cancel(rules: &[CirculationRule], at: &RuleScopeKey) -> bool {
    rule_value(rules, RuleKind::WaitingHoldCancellation, at)
        .is_some_and(|value| !value.is_empty() && value != "0")
}

/// Whether `count` reaches a limit written in a rule; an empty value does not limit.
fn reaches(value: Option<&str>, count: usize) -> Option<u32> {
    let limit = value.filter(|text| !text.is_empty()).map(perl_whole)?;
    (count >= usize::try_from(limit).unwrap_or(usize::MAX)).then_some(limit)
}

/// `holdallowed` and `hold_fulfillment_policy` for the Item.
///
/// Koha: `C4::Circulation::GetBranchItemRule`, with its defaults `from_any_library` and
/// `any`.
fn branch_item_rule<'a>(
    rules: &'a [CirculationRule],
    patron: &HoldPatron,
    item: &HoldItem,
) -> (&'a str, &'a str) {
    let scope = RuleScopeKey {
        branch: Some(patron.rules_branch(item)),
        category: None,
        policy: Some(item.policy),
    };
    (
        rule_value(rules, RuleKind::Holdallowed, &scope).unwrap_or("from_any_library"),
        rule_value(rules, RuleKind::HoldFulfillmentPolicy, &scope).unwrap_or("any"),
    )
}

/// Where a patron picks up the hold they place while the library does not let them choose the
/// branch (docs/specs/circulation/holds.md, item 5a): their own, unless they hold an Item
/// that the rules of their branch deliver only at a branch of its own. `item` is the one
/// held, `None` for the next available.
///
/// Koha: `opac/opac-reserve.pl` with `OPACAllowUserToChooseBranch` off
#[must_use]
pub fn fixed_pickup(
    rules: &[CirculationRule],
    patron: &HoldPatron,
    item: Option<&HoldItem>,
) -> BranchId {
    let Some(item) = item else {
        return patron.branch;
    };
    match branch_item_rule(rules, patron, item).1 {
        "holdgroup" | "homebranch" => item.home,
        "holdingbranch" => item.holding,
        _ => patron.branch,
    }
}

/// The refusal `holdallowed` makes, if any.
fn hold_allowed_refusal(
    allowed: &str,
    network: &BranchNetwork<'_>,
    patron: &HoldPatron,
    item: &HoldItem,
) -> Option<HoldRefusal> {
    match allowed {
        "not_allowed" => Some(HoldRefusal::NotReservable),
        "from_home_library" if patron.branch != item.home => {
            Some(HoldRefusal::CannotReserveFromOtherBranches)
        }
        "from_local_hold_group" if !network.share_holds(item.home, patron.branch) => {
            Some(HoldRefusal::BranchNotInHoldGroup)
        }
        _ => None,
    }
}

/// Where a hold on the Item may be picked up.
///
/// `branches` are those that take holds for pickup, so no rule offers another one.
///
/// Koha: `Koha::Item::pickup_locations` (no transfer limits; a branch in no group offers
/// nothing where the rule asks for a group). Kept apart, Koha answers with the Item's own
/// branch before it reads any rule or whether that branch takes holds for pickup.
#[must_use]
pub fn pickup_locations(
    rules: &[CirculationRule],
    patron: &HoldPatron,
    item: &HoldItem,
    network: &BranchNetwork<'_>,
    branches: &[BranchId],
) -> Vec<BranchId> {
    if patron.apart.refuses(patron.branch, item.home) {
        return Vec::new();
    }
    match patron.apart {
        HoldsApart::Nowhere => return Vec::new(),
        HoldsApart::OwnPickup => return vec![item.home],
        HoldsApart::No | HoldsApart::AnyPickup => {}
    }
    let (allowed, fulfillment) = branch_item_rule(rules, patron, item);
    if matches!(
        hold_allowed_refusal(allowed, network, patron, item),
        Some(HoldRefusal::CannotReserveFromOtherBranches | HoldRefusal::BranchNotInHoldGroup)
    ) {
        return Vec::new();
    }
    let only = |branch: BranchId| branches.iter().copied().filter(|b| *b == branch).collect();
    match fulfillment {
        "homebranch" => only(item.home),
        "holdingbranch" => only(item.holding),
        "holdgroup" => network.hold_group_of(item.home, branches),
        "patrongroup" => network.hold_group_of(patron.branch, branches),
        _ => branches.to_vec(),
    }
}

/// Whether the Item may answer a hold of the patron on the title: it circulates, and the
/// rules let the patron hold it.
pub(crate) fn may_answer(facts: &HoldRequestFacts<'_>, shelved: &ShelvedItem) -> bool {
    shelved.shelf != HoldShelf::OutOfCirculation && check_item(facts, shelved, None).is_ok()
}

/// How many holds on the title the library lets the patron have at once: the highest
/// `holds_per_record` of its Items, at least one; `None` for any number.
#[must_use]
pub fn holds_on_one_title(facts: &HoldRequestFacts<'_>) -> Option<u32> {
    let mut most = 1;
    for shelved in facts.items {
        let scope = RuleScopeKey {
            branch: Some(facts.patron.rules_branch(&shelved.item)),
            category: Some(facts.patron.category),
            policy: Some(shelved.item.policy),
        };
        let limit = rule_value(facts.rules, RuleKind::HoldsPerRecord, &scope).unwrap_or("1");
        if limit.is_empty() {
            return None;
        }
        most = most.max(perl_whole(limit));
    }
    Some(most)
}

/// Whether the rules let the patron hold the Item; without a pickup branch, the transfer
/// limits are not checked.
///
/// Koha: `C4::Reserves::CanItemBeReserved` (no recalls; whether the pickup branch takes
/// holds, `libraryNotPickupLocation`, is asked before any rule).
fn check_item(
    facts: &HoldRequestFacts<'_>,
    ShelvedItem {
        item, kept_damaged, ..
    }: &ShelvedItem,
    pickup: Option<BranchId>,
) -> Result<(), HoldRefusal> {
    if facts.patron.apart.refuses(facts.patron.branch, item.home) {
        return Err(HoldRefusal::CannotReserveFromOtherBranches);
    }
    if *kept_damaged {
        return Err(HoldRefusal::Damaged);
    }
    if let Some(from) = facts.younger_than {
        return Err(HoldRefusal::TooYoung { from });
    }
    let holds = facts.holds;
    if holds.iter().any(|hold| hold.item == Some(item.id)) {
        return Err(HoldRefusal::ItemAlreadyOnHold);
    }
    if facts.already_lent {
        return Err(HoldRefusal::AlreadyLent);
    }
    let scope = RuleScopeKey {
        branch: Some(facts.patron.rules_branch(item)),
        category: Some(facts.patron.category),
        policy: Some(item.policy),
    };
    let per_record = rule_value(facts.rules, RuleKind::HoldsPerRecord, &scope).unwrap_or("1");
    if !per_record.is_empty() {
        if perl_whole(per_record) == 0 {
            return Err(HoldRefusal::NoReservesAllowed);
        }
        let on_record = count_holds(holds.iter().filter(|hold| hold.instance == facts.instance));
        if let Some(limit) = reaches(Some(per_record), on_record) {
            return Err(HoldRefusal::TooManyHoldsForThisRecord { limit });
        }
    }
    let today = count_holds(holds.iter().filter(|hold| hold.placed_on == facts.today));
    if let Some(limit) = reaches(
        rule_value(facts.rules, RuleKind::HoldsPerDay, &scope),
        today,
    ) {
        return Err(HoldRefusal::TooManyReservesToday { limit });
    }
    // No rule is zero holds allowed; an empty value allows any number.
    let allowed = effective_rule(facts.rules, RuleKind::Reservesallowed, &scope);
    let allowed_value = allowed.map_or("0", |rule| rule.value.as_str());
    if !allowed_value.is_empty() {
        if perl_whole(allowed_value) == 0 {
            return Err(HoldRefusal::NoReservesAllowed);
        }
        let policy = allowed.and_then(|rule| rule.scope.policy);
        let counted = count_holds(
            holds
                .iter()
                .filter(|hold| policy.is_none() || hold.policy == policy)
                .filter(|hold| facts.patron.rules_of.counts(item.home, hold.home)),
        );
        if let Some(limit) = reaches(Some(allowed_value), counted) {
            return Err(HoldRefusal::TooManyReserves { limit });
        }
    }
    let total_scope = RuleScopeKey {
        policy: None,
        ..scope
    };
    if let Some(limit) = reaches(
        rule_value(facts.rules, RuleKind::MaxHolds, &total_scope),
        count_holds(holds),
    ) {
        return Err(HoldRefusal::TooManyReserves { limit });
    }
    let (hold_allowed, _) = branch_item_rule(facts.rules, facts.patron, item);
    if let Some(refusal) = hold_allowed_refusal(hold_allowed, &facts.network, facts.patron, item) {
        return Err(refusal);
    }
    if let Some(pickup) = pickup
        && !may_travel(facts.network.limits, item.policy, item.holding, pickup)
    {
        return Err(HoldRefusal::CannotBeTransferred);
    }
    Ok(())
}

/// Whether the rules let the patron hold the Item whatever holds they already have: only
/// a rule that allows no hold at all, or `holdallowed`, refuses. The shorter loan of a
/// much-held record counts these Items (docs/specs/circulation/high-holds.md, item 3).
///
/// Koha: `C4::Reserves::CanItemBeReserved` with `ignore_hold_counts` (same settings as
/// [`check_hold`]).
#[must_use]
pub fn holdable_ignoring_counts(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    patron: &HoldPatron,
    item: &HoldItem,
) -> bool {
    if patron.apart.refuses(patron.branch, item.home) {
        return false;
    }
    let scope = RuleScopeKey {
        branch: Some(patron.rules_branch(item)),
        category: Some(patron.category),
        policy: Some(item.policy),
    };
    let none_allowed = |value: &str| !value.is_empty() && perl_whole(value) == 0;
    if none_allowed(rule_value(rules, RuleKind::HoldsPerRecord, &scope).unwrap_or("1")) {
        return false;
    }
    // No rule is zero holds allowed; an empty value allows any number.
    if none_allowed(rule_value(rules, RuleKind::Reservesallowed, &scope).unwrap_or("0")) {
        return false;
    }
    let (hold_allowed, _) = branch_item_rule(rules, patron, item);
    hold_allowed_refusal(hold_allowed, network, patron, item).is_none()
}

/// Someone waiting for the record of a loan, as another copy would serve them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingPatron {
    /// The patron.
    pub patron: HoldPatron,
    /// Whether they have an Item of the record on loan, in a library that then takes no
    /// hold on it.
    pub already_lent: bool,
}

/// Whether the other Items of the record can fill every hold of its queue, so the loan of
/// this one may be renewed: each hold, in the order of the queue, takes the first Item
/// left on the shelf that its patron may hold where it stands
/// (docs/specs/circulation/renewal.md, item 2a).
///
/// `others` leaves out the Item to renew. Only `onshelfholds` "Yes" lets a patron hold an
/// Item on the shelf while another is there, so the other two values serve nobody.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` with `AllowRenewalIfOtherItemsAvailable`
/// (`IsAvailableForItemLevelRequest` and `CanItemBeReserved` with `ignore_hold_counts`).
#[must_use]
pub fn others_fill_queue(
    rules: &[CirculationRule],
    network: &BranchNetwork<'_>,
    others: &[ShelvedItem],
    queue: &[WaitingPatron],
) -> bool {
    let mut left: Vec<&ShelvedItem> = others
        .iter()
        .filter(|other| other.shelf == HoldShelf::OnShelf && !other.kept_damaged)
        .collect();
    queue.iter().all(|waiting| {
        let serves = |other: &&ShelvedItem| {
            !waiting.already_lent
                && OnShelfHolds::for_item(rules, &waiting.patron, &other.item)
                    == OnShelfHolds::Allowed
                && holdable_ignoring_counts(rules, network, &waiting.patron, &other.item)
        };
        left.iter().position(serves).is_some_and(|taken| {
            left.remove(taken);
            true
        })
    })
}

/// Which holds a patron cancels at a self-service terminal wait for the staff to cancel
/// them.
///
/// Koha: `HoldCancellationRequestSIP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalCancellation {
    /// None: every one is cancelled at once (`0`).
    No,
    /// Those with an Item set aside, which someone takes off the shelf (`1`).
    SetAside,
    /// Those still in the queue too, for a library that wants to talk to the patron first;
    /// Koha has no such value.
    Every,
}

impl TerminalCancellation {
    /// The name of the value in the registry and the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::SetAside => "set_aside",
            Self::Every => "every",
        }
    }

    /// The value of that name, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"no" => Some(Self::No),
            b"set_aside" => Some(Self::SetAside),
            b"every" => Some(Self::Every),
            _ => None,
        }
    }

    /// The value of Koha's number, `None` for a text its form does not offer.
    #[must_use]
    pub fn from_koha(text: &str) -> Option<Self> {
        match text.trim() {
            "" | "0" => Some(Self::No),
            "1" => Some(Self::SetAside),
            _ => None,
        }
    }

    /// Koha's default, as the registry declares it.
    #[must_use]
    pub const fn koha_default() -> Self {
        if let ChoiceType::Options { koha_default, .. } =
            ChoiceKey::TerminalAsksToCancel.info().value
            && let Some(value) = Self::from_name(koha_default)
        {
            return value;
        }
        Self::No
    }

    /// Whether a hold that stands at `found` waits for the staff.
    #[must_use]
    pub const fn asks(self, found: Option<Found>) -> bool {
        match self {
            Self::No => false,
            Self::SetAside => found.is_some(),
            Self::Every => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_pickup_period_uses_the_last_supported_date() {
        let since = jiff::civil::date(2026, 11, 12);
        let calendar = Calendar::always_open();
        for mode in [
            DaysMode::Days,
            DaysMode::Datedue,
            DaysMode::Dayweek,
            DaysMode::Calendar,
            DaysMode::Other,
        ] {
            let open = Some((mode, &calendar));
            assert_eq!(
                last_pickup_day(since, 3_650, open),
                jiff::civil::date(2036, 11, 9)
            );
        }
        for days in [i32::MAX.unsigned_abs(), u32::MAX] {
            assert_eq!(last_pickup_day(since, days, None), Date::MAX);
            let open = Some((DaysMode::Calendar, &calendar));
            assert_eq!(last_pickup_day(since, days, open), Date::MAX);
        }
    }

    const CENTRAL: BranchId = BranchId(1);
    const ANNEX: BranchId = BranchId(2);
    const BOOK: PolicyId = PolicyId(1);
    const DVD: PolicyId = PolicyId(2);
    const RECORD: InstanceId = InstanceId(10);

    fn rule(kind: RuleKind, policy: Option<PolicyId>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch: None,
                category: None,
                policy,
            },
            value: value.to_owned(),
        }
    }

    fn patron() -> HoldPatron {
        HoldPatron {
            expired: false,
            branch: CENTRAL,
            rules_of: HoldRules::Patron,
            apart: HoldsApart::No,
            category: PatronCategoryId(1),
            suspended: false,
            balance: Money(0),
        }
    }

    fn item(id: i64, home: BranchId, policy: PolicyId) -> HoldItem {
        HoldItem {
            id: ItemId(id),
            home,
            holding: home,
            policy,
        }
    }

    fn today() -> Date {
        Date::constant(2026, 11, 20)
    }

    fn hold(instance: i64, item: Option<(i64, PolicyId)>, placed_on: Date) -> CurrentHold {
        CurrentHold {
            instance: InstanceId(instance),
            item: item.map(|(id, _)| ItemId(id)),
            policy: item.map(|(_, policy)| policy),
            home: item.map(|_| CENTRAL),
            placed_on,
            request: None,
        }
    }

    /// The Items as on loan, where `onshelfholds` without a rule lets them be held.
    fn lent(items: &[HoldItem]) -> Vec<ShelvedItem> {
        shelved(items, HoldShelf::Out)
    }

    fn shelved(items: &[HoldItem], shelf: HoldShelf) -> Vec<ShelvedItem> {
        items
            .iter()
            .map(|item| ShelvedItem {
                item: *item,
                shelf,
                kept_damaged: false,
            })
            .collect()
    }

    fn check(
        rules: &[CirculationRule],
        patron: &HoldPatron,
        holds: &[CurrentHold],
        items: &[HoldItem],
        target: HoldTarget,
    ) -> Result<(), HoldRefusal> {
        let items = lent(items);
        let facts = HoldRequestFacts {
            rules,
            patron,
            holds,
            instance: RECORD,
            items: &items,
            branches: &[CENTRAL, ANNEX],
            network: BranchNetwork::default(),
            today: today(),
            placer: HoldPlacer::Staff,
            already_lent: false,
            younger_than: None,
            closed: &[],
        };
        check_hold(&facts, target, CENTRAL, &HoldSettings::default())
    }

    fn queued(id: i64, priority: u32, found: Option<Found>, item: Option<i64>) -> QueuedHold {
        QueuedHold {
            id: HoldId(id),
            patron_branch: CENTRAL,
            rules_of: HoldRules::Patron,
            pickup: CENTRAL,
            priority,
            state: found.map_or(QueueState::Queued, QueueState::Found),
            item: item.map(ItemId),
        }
    }

    #[test]
    fn a_suspended_hold_keeps_its_place_but_no_item_fills_it() {
        let book = item(1, CENTRAL, BOOK);
        let suspended = |hold: QueuedHold| QueuedHold {
            state: QueueState::Suspended,
            ..hold
        };
        let queue = [
            suspended(queued(1, 1, None, None)),
            queued(2, 2, None, None),
        ];
        assert_eq!(
            hold_for_item(&[], &BranchNetwork::default(), &queue, &book, false),
            Some(HoldMatch::Reserved(HoldId(2)))
        );
        // Only suspended holds: the Item answers none, as Koha's `CheckReserves`.
        assert_eq!(
            hold_for_item(&[], &BranchNetwork::default(), &queue[..1], &book, false),
            None
        );
        let item_level = [suspended(queued(3, 1, None, Some(1)))];
        assert_eq!(
            hold_for_item(&[], &BranchNetwork::default(), &item_level, &book, false),
            None
        );
    }

    #[test]
    fn an_item_answers_its_own_set_aside_hold_first_then_the_queue() {
        let book = item(1, CENTRAL, BOOK);
        let queue = [
            queued(1, 1, None, Some(2)),
            queued(2, 2, None, None),
            queued(3, 3, None, Some(1)),
        ];
        assert_eq!(
            hold_for_item(&[], &BranchNetwork::default(), &queue, &book, false),
            Some(HoldMatch::Reserved(HoldId(2)))
        );
        let waiting = [queued(4, 0, Some(Found::Waiting), Some(1)), queue[1]];
        assert_eq!(
            hold_for_item(&[], &BranchNetwork::default(), &waiting, &book, false),
            Some(HoldMatch::Waiting(HoldId(4)))
        );
        assert_eq!(
            hold_for_item(
                &[],
                &BranchNetwork::default(),
                &queue,
                &book,
                kept_from_holds(1, &[], false, true)
            ),
            None,
            "not for loan"
        );
        assert_eq!(
            hold_for_item(
                &[],
                &BranchNetwork::default(),
                &queue,
                &book,
                kept_from_holds(-1, &[-2], true, true)
            )
            .map(HoldMatch::hold),
            Some(HoldId(2))
        );
    }

    #[test]
    fn the_rules_skip_holds_the_item_may_not_fill() {
        let annex_book = item(1, ANNEX, BOOK);
        let queue = [
            queued(1, 1, None, None),
            QueuedHold {
                patron_branch: ANNEX,
                rules_of: HoldRules::Patron,
                pickup: ANNEX,
                ..queued(2, 2, None, None)
            },
        ];
        let home_only = [rule(RuleKind::Holdallowed, None, "from_home_library")];
        assert_eq!(
            hold_for_item(
                &home_only,
                &BranchNetwork::default(),
                &queue,
                &annex_book,
                false
            ),
            Some(HoldMatch::Reserved(HoldId(2)))
        );
        let at_home = [rule(RuleKind::HoldFulfillmentPolicy, None, "homebranch")];
        assert_eq!(
            hold_for_item(
                &at_home,
                &BranchNetwork::default(),
                &queue,
                &annex_book,
                false
            ),
            Some(HoldMatch::Reserved(HoldId(2)))
        );
        let none = [rule(RuleKind::Holdallowed, None, "not_allowed")];
        assert_eq!(
            hold_for_item(&none, &BranchNetwork::default(), &queue, &annex_book, false),
            None
        );
    }

    #[test]
    fn a_transfer_limit_skips_holds_picked_up_where_the_item_may_not_go() {
        let annex_book = item(1, ANNEX, BOOK);
        let queue = [
            queued(1, 1, None, None),
            QueuedHold {
                pickup: ANNEX,
                ..queued(2, 2, None, None)
            },
        ];
        let limits = [TransferLimit {
            policy: BOOK,
            from: ANNEX,
            to: CENTRAL,
        }];
        assert_eq!(
            hold_for_item(
                &[],
                &BranchNetwork::limited(&limits),
                &queue,
                &annex_book,
                false
            ),
            Some(HoldMatch::Reserved(HoldId(2))),
            "the hold picked up where the item is"
        );
        let other_policy = [TransferLimit {
            policy: DVD,
            ..limits[0]
        }];
        assert_eq!(
            hold_for_item(
                &[],
                &BranchNetwork::limited(&other_policy),
                &queue,
                &annex_book,
                false
            ),
            Some(HoldMatch::Reserved(HoldId(1)))
        );
        assert_eq!(
            hold_for_item(
                &[],
                &BranchNetwork::limited(&limits),
                &queue[..1],
                &annex_book,
                false
            ),
            None
        );
    }

    #[test]
    fn a_transfer_limit_refuses_the_hold_last() {
        let rules = [rule(RuleKind::Reservesallowed, None, "")];
        let annex_book = item(1, ANNEX, BOOK);
        let limits = [TransferLimit {
            policy: BOOK,
            from: ANNEX,
            to: CENTRAL,
        }];
        let patron = patron();
        let facts = |items, limits| HoldRequestFacts {
            rules: &rules,
            patron: &patron,
            holds: &[],
            instance: RECORD,
            items,
            branches: &[CENTRAL, ANNEX],
            network: BranchNetwork::limited(limits),
            today: today(),
            placer: HoldPlacer::Staff,
            already_lent: false,
            younger_than: None,
            closed: &[],
        };
        let settings = HoldSettings::default();
        let only = lent(&[annex_book]);
        let only = only.as_slice();
        assert_eq!(
            check_hold(
                &facts(only, &limits),
                HoldTarget::Record,
                CENTRAL,
                &settings
            ),
            Err(HoldRefusal::CannotBeTransferred)
        );
        assert_eq!(
            HoldRefusal::CannotBeTransferred.code(),
            "cannotBeTransferred"
        );
        assert_eq!(
            check_hold(&facts(only, &limits), HoldTarget::Record, ANNEX, &settings),
            Ok(()),
            "picked up where it is"
        );
        // Another Item of the record may travel there.
        let both = lent(&[annex_book, item(2, ANNEX, DVD)]);
        let both = both.as_slice();
        assert_eq!(
            check_hold(
                &facts(both, &limits),
                HoldTarget::Record,
                CENTRAL,
                &settings
            ),
            Ok(())
        );
        assert_eq!(
            check_hold(
                &facts(both, &limits),
                HoldTarget::Item(ItemId(1)),
                CENTRAL,
                &settings
            ),
            Err(HoldRefusal::CannotBeTransferred)
        );
        // The rules refuse before the limit does.
        let not_allowed = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::Holdallowed, None, "not_allowed"),
        ];
        let refused = HoldRequestFacts {
            rules: &not_allowed,
            ..facts(only, &limits)
        };
        assert_eq!(
            check_hold(&refused, HoldTarget::Record, CENTRAL, &settings),
            Err(HoldRefusal::NotReservable)
        );
    }

    /// The counts aside, only "no holds at all" and `holdallowed` refuse: a patron with
    /// holds up to every limit can still hold the Item, as Koha's `ignore_hold_counts`.
    #[test]
    fn holdable_ignoring_counts_skips_every_count() {
        let book = item(1, CENTRAL, BOOK);
        let with = |rules: &[CirculationRule]| {
            holdable_ignoring_counts(rules, &BranchNetwork::default(), &patron(), &book)
        };
        let allowed = rule(RuleKind::Reservesallowed, None, "1");
        assert!(!with(&[]), "no reservesallowed rule allows none");
        assert!(with(std::slice::from_ref(&allowed)));
        assert!(with(&[
            allowed.clone(),
            rule(RuleKind::MaxHolds, None, "0")
        ]));
        assert!(with(&[
            allowed.clone(),
            rule(RuleKind::HoldsPerDay, None, "0")
        ]));
        assert!(!with(&[
            allowed.clone(),
            rule(RuleKind::HoldsPerRecord, None, "0")
        ]));
        assert!(!with(&[rule(RuleKind::Reservesallowed, None, "0")]));
        assert!(with(&[rule(RuleKind::Reservesallowed, None, "")]));
        assert!(!with(&[
            allowed,
            rule(RuleKind::Holdallowed, None, "not_allowed")
        ]));
    }

    #[test]
    fn a_hold_waits_seven_days_unless_a_rule_says_otherwise() {
        let scope = RuleScopeKey::default();
        assert_eq!(pickup_days(&[], &scope), 7);
        assert_eq!(
            pickup_days(&[rule(RuleKind::HoldsPickupPeriod, None, "3")], &scope),
            3
        );
    }

    #[test]
    fn without_a_reservesallowed_rule_no_hold_is_allowed() {
        let items = [item(1, CENTRAL, BOOK)];
        assert_eq!(
            check(&[], &patron(), &[], &items, HoldTarget::Record),
            Err(HoldRefusal::NoReservesAllowed)
        );
        let rules = [rule(RuleKind::Reservesallowed, None, "")];
        assert_eq!(
            check(&rules, &patron(), &[], &items, HoldTarget::Record),
            Ok(())
        );
    }

    #[test]
    fn the_rules_are_checked_in_koha_order() {
        let items = [item(1, CENTRAL, BOOK), item(2, ANNEX, DVD)];
        let base = rule(RuleKind::Reservesallowed, None, "2");
        let on_item = [hold(10, Some((1, BOOK)), today())];
        assert_eq!(
            check(
                std::slice::from_ref(&base),
                &patron(),
                &on_item,
                &items,
                HoldTarget::Item(ItemId(1))
            ),
            Err(HoldRefusal::ItemAlreadyOnHold)
        );
        let on_record = [hold(10, None, today())];
        assert_eq!(
            check(
                std::slice::from_ref(&base),
                &patron(),
                &on_record,
                &items,
                HoldTarget::Record
            ),
            Err(HoldRefusal::TooManyHoldsForThisRecord { limit: 1 })
        );
        let elsewhere = [hold(11, None, today()), hold(12, None, today())];
        let per_day = [base.clone(), rule(RuleKind::HoldsPerDay, None, "2")];
        assert_eq!(
            check(&per_day, &patron(), &elsewhere, &items, HoldTarget::Record),
            Err(HoldRefusal::TooManyReservesToday { limit: 2 })
        );
        assert_eq!(
            check(
                std::slice::from_ref(&base),
                &patron(),
                &elsewhere,
                &items,
                HoldTarget::Record
            ),
            Err(HoldRefusal::TooManyReserves { limit: 2 })
        );
        let max = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::MaxHolds, None, "1"),
        ];
        assert_eq!(
            check(&max, &patron(), &elsewhere[..1], &items, HoldTarget::Record),
            Err(HoldRefusal::TooManyReserves { limit: 1 })
        );
    }

    #[test]
    fn a_policy_rule_counts_only_holds_on_items_of_that_policy() {
        let items = [item(1, CENTRAL, DVD)];
        let rules = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::Reservesallowed, Some(DVD), "1"),
        ];
        let record_holds = [hold(11, None, today()), hold(12, Some((5, BOOK)), today())];
        assert_eq!(
            check(&rules, &patron(), &record_holds, &items, HoldTarget::Record),
            Ok(())
        );
        let dvd = [hold(12, Some((5, DVD)), today())];
        assert_eq!(
            check(&rules, &patron(), &dvd, &items, HoldTarget::Record),
            Err(HoldRefusal::TooManyReserves { limit: 1 })
        );
    }

    #[test]
    fn a_record_hold_needs_one_item_the_rules_allow() {
        let items = [item(1, CENTRAL, BOOK), item(2, CENTRAL, DVD)];
        let rules = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::Holdallowed, Some(BOOK), "not_allowed"),
        ];
        assert_eq!(
            check(&rules, &patron(), &[], &items, HoldTarget::Record),
            Ok(())
        );
        assert_eq!(
            check(&rules, &patron(), &[], &items[..1], HoldTarget::Record),
            Err(HoldRefusal::NotReservable)
        );
        assert_eq!(
            check(&rules, &patron(), &[], &[], HoldTarget::Record),
            Err(HoldRefusal::PickupNotValid)
        );
    }

    #[test]
    fn the_home_branch_and_fulfillment_rules_limit_who_and_where() {
        let annex_item = item(1, ANNEX, BOOK);
        let home_only = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::Holdallowed, None, "from_home_library"),
        ];
        assert!(
            pickup_locations(
                &home_only,
                &patron(),
                &annex_item,
                &BranchNetwork::default(),
                &[CENTRAL, ANNEX]
            )
            .is_empty()
        );
        assert_eq!(
            check(
                &home_only,
                &patron(),
                &[],
                &[annex_item],
                HoldTarget::Record
            ),
            Err(HoldRefusal::PickupNotValid)
        );
        let at_home = [
            rule(RuleKind::Reservesallowed, None, ""),
            rule(RuleKind::HoldFulfillmentPolicy, None, "homebranch"),
        ];
        assert_eq!(
            pickup_locations(
                &at_home,
                &patron(),
                &annex_item,
                &BranchNetwork::default(),
                &[CENTRAL, ANNEX]
            ),
            vec![ANNEX]
        );
        // A branch that takes no holds for pickup is not offered, whatever the rule names.
        for of_item in ["homebranch", "holdingbranch"] {
            let rules = [rule(RuleKind::HoldFulfillmentPolicy, None, of_item)];
            assert!(
                pickup_locations(
                    &rules,
                    &patron(),
                    &annex_item,
                    &BranchNetwork::default(),
                    &[CENTRAL]
                )
                .is_empty()
            );
        }
        let group = [rule(RuleKind::HoldFulfillmentPolicy, None, "holdgroup")];
        assert!(
            pickup_locations(
                &group,
                &patron(),
                &annex_item,
                &BranchNetwork::default(),
                &[CENTRAL]
            )
            .is_empty()
        );
    }

    #[test]
    fn the_patron_is_checked_before_the_rules() {
        let items = [item(1, CENTRAL, BOOK)];
        let suspended = HoldPatron {
            suspended: true,
            ..patron()
        };
        assert_eq!(
            check(&[], &suspended, &[], &items, HoldTarget::Record),
            Err(HoldRefusal::Restricted)
        );
        let rules = [rule(RuleKind::Reservesallowed, None, "")];
        let at_limit = HoldPatron {
            balance: Money(500),
            ..patron()
        };
        assert_eq!(
            check(&rules, &at_limit, &[], &items, HoldTarget::Record),
            Ok(())
        );
        let over = HoldPatron {
            balance: Money(501),
            ..patron()
        };
        assert_eq!(
            check(&rules, &over, &[], &items, HoldTarget::Record),
            Err(HoldRefusal::DebtLimit {
                owed: Money(501),
                limit: Money(500)
            })
        );
        let many: Vec<CurrentHold> = (0..50).map(|n| hold(100 + n, None, today())).collect();
        assert_eq!(
            check(&rules, &patron(), &many, &items, HoldTarget::Record),
            Err(HoldRefusal::HoldLimit { limit: 50 })
        );
    }

    fn on_shelf_check(
        value: Option<&str>,
        items: &[ShelvedItem],
        target: HoldTarget,
    ) -> Result<(), HoldRefusal> {
        let mut rules = vec![rule(RuleKind::Reservesallowed, None, "5")];
        if let Some(value) = value {
            rules.push(rule(RuleKind::Onshelfholds, None, value));
        }
        let patron = patron();
        let facts = HoldRequestFacts {
            rules: &rules,
            patron: &patron,
            holds: &[],
            instance: RECORD,
            items,
            branches: &[CENTRAL, ANNEX],
            network: BranchNetwork::default(),
            today: today(),
            placer: HoldPlacer::Staff,
            already_lent: false,
            younger_than: None,
            closed: &[],
        };
        check_hold(&facts, target, CENTRAL, &HoldSettings::default())
    }

    #[test]
    fn onshelfholds_decides_whether_an_item_on_the_shelf_may_be_held() {
        let book = item(1, CENTRAL, BOOK);
        let on_shelf = shelved(&[book], HoldShelf::OnShelf);
        let record = HoldTarget::Record;
        // 0, and no rule at all: only an Item that is out may be held.
        assert_eq!(
            on_shelf_check(None, &on_shelf, record),
            Err(HoldRefusal::OnShelf)
        );
        assert_eq!(
            on_shelf_check(Some("0"), &on_shelf, record),
            Err(HoldRefusal::OnShelf)
        );
        // A value Koha does not read as 1 or 2 is 0.
        assert_eq!(
            on_shelf_check(Some(""), &on_shelf, record),
            Err(HoldRefusal::OnShelf)
        );
        assert_eq!(on_shelf_check(Some("1"), &on_shelf, record), Ok(()));
        assert_eq!(
            on_shelf_check(Some("2"), &on_shelf, record),
            Err(HoldRefusal::OtherOnShelf)
        );
        let out = shelved(&[book], HoldShelf::Out);
        for value in ["0", "1", "2"] {
            assert_eq!(on_shelf_check(Some(value), &out, record), Ok(()), "{value}");
        }
    }

    #[test]
    fn if_any_unavailable_holds_the_item_out_and_the_record_through_it() {
        let items = [
            ShelvedItem {
                item: item(1, CENTRAL, BOOK),
                shelf: HoldShelf::OnShelf,
                kept_damaged: false,
            },
            ShelvedItem {
                item: item(2, CENTRAL, BOOK),
                shelf: HoldShelf::Out,
                kept_damaged: false,
            },
        ];
        assert_eq!(
            on_shelf_check(Some("0"), &items, HoldTarget::Record),
            Ok(())
        );
        assert_eq!(
            on_shelf_check(Some("0"), &items, HoldTarget::Item(ItemId(1))),
            Err(HoldRefusal::OnShelf)
        );
        assert_eq!(
            on_shelf_check(Some("0"), &items, HoldTarget::Item(ItemId(2))),
            Ok(())
        );
        // With one Item on the shelf, "If all unavailable" refuses even the one out.
        assert_eq!(
            on_shelf_check(Some("2"), &items, HoldTarget::Item(ItemId(2))),
            Err(HoldRefusal::OtherOnShelf)
        );
    }

    #[test]
    fn an_item_the_patron_may_not_hold_does_not_count_as_on_the_shelf() {
        // The Item on the shelf belongs to a branch whose Items only its own patrons hold.
        let annex_only = rule(RuleKind::Holdallowed, Some(DVD), "from_home_library");
        let items = [
            ShelvedItem {
                item: item(1, ANNEX, DVD),
                shelf: HoldShelf::OnShelf,
                kept_damaged: false,
            },
            ShelvedItem {
                item: item(2, CENTRAL, BOOK),
                shelf: HoldShelf::Out,
                kept_damaged: false,
            },
        ];
        let rules = [
            rule(RuleKind::Reservesallowed, None, "5"),
            rule(RuleKind::Onshelfholds, None, "2"),
            annex_only,
        ];
        let patron = patron();
        let facts = HoldRequestFacts {
            rules: &rules,
            patron: &patron,
            holds: &[],
            instance: RECORD,
            items: &items,
            branches: &[CENTRAL, ANNEX],
            network: BranchNetwork::default(),
            today: today(),
            placer: HoldPlacer::Staff,
            already_lent: false,
            younger_than: None,
            closed: &[],
        };
        assert_eq!(
            check_hold(
                &facts,
                HoldTarget::Item(ItemId(2)),
                CENTRAL,
                &HoldSettings::default()
            ),
            Ok(())
        );
    }

    #[test]
    fn an_item_out_of_circulation_is_never_held() {
        let items = shelved(&[item(1, CENTRAL, BOOK)], HoldShelf::OutOfCirculation);
        for value in ["0", "1", "2"] {
            assert_eq!(
                on_shelf_check(Some(value), &items, HoldTarget::Record),
                Err(HoldRefusal::OutOfCirculation),
                "{value}"
            );
        }
    }

    #[test]
    fn the_rule_is_read_at_the_branch_where_the_item_is() {
        let mut moved = item(1, CENTRAL, BOOK);
        moved.holding = ANNEX;
        let rules = [CirculationRule {
            kind: RuleKind::Onshelfholds,
            scope: RuleScopeKey {
                branch: Some(ANNEX),
                category: None,
                policy: None,
            },
            value: "1".to_owned(),
        }];
        assert_eq!(
            OnShelfHolds::for_item(&rules, &patron(), &moved),
            OnShelfHolds::Allowed
        );
        assert_eq!(
            OnShelfHolds::for_item(&rules, &patron(), &item(1, CENTRAL, BOOK)),
            OnShelfHolds::IfAnyUnavailable
        );
    }

    /// The patron's form for two lent Items, a book and a DVD, each policy with its
    /// `opacitemholds`.
    fn opac_choices(book: Option<&str>, dvd: Option<&str>) -> HoldChoices {
        let mut rules = vec![rule(RuleKind::Reservesallowed, None, "5")];
        rules.extend(book.map(|value| rule(RuleKind::Opacitemholds, Some(BOOK), value)));
        rules.extend(dvd.map(|value| rule(RuleKind::Opacitemholds, Some(DVD), value)));
        let items = lent(&[item(1, CENTRAL, BOOK), item(2, CENTRAL, DVD)]);
        let patron = patron();
        hold_choices(&HoldRequestFacts {
            rules: &rules,
            patron: &patron,
            holds: &[],
            instance: RECORD,
            items: &items,
            branches: &[CENTRAL, ANNEX],
            network: BranchNetwork::default(),
            today: today(),
            placer: HoldPlacer::Patron,
            already_lent: false,
            younger_than: None,
            closed: &[],
        })
    }

    #[test]
    fn opacitemholds_shapes_the_patrons_form() {
        let form = |any_item, items: &[i64]| HoldChoices {
            any_item,
            items: items.iter().copied().map(ItemId).collect(),
            closed: Vec::new(),
        };
        assert_eq!(opac_choices(None, None), form(true, &[1, 2]));
        assert_eq!(opac_choices(Some("N"), Some("N")), form(true, &[]));
        assert_eq!(opac_choices(Some("N"), Some("Y")), form(true, &[2]));
        assert_eq!(opac_choices(Some("Y"), Some("F")), form(false, &[1, 2]));
        // A value Koha does not compare with is "Y".
        assert_eq!(opac_choices(Some("x"), None), form(true, &[1, 2]));
    }

    #[test]
    fn opacitemholds_is_read_at_the_items_home_branch() {
        let mut moved = item(1, CENTRAL, BOOK);
        moved.holding = ANNEX;
        let rules = [CirculationRule {
            kind: RuleKind::Opacitemholds,
            scope: RuleScopeKey {
                branch: Some(CENTRAL),
                category: None,
                policy: None,
            },
            value: "N".to_owned(),
        }];
        assert_eq!(
            OpacItemHolds::for_item(&rules, &patron(), &moved),
            OpacItemHolds::NotAllowed
        );
    }
}
