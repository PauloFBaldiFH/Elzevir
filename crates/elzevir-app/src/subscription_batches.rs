// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing or renewing many subscriptions at once, with a preview, a number and an undoing
//! (docs/specs/serials/subscription-batches.md; evolution roadmap item W3-21; ADR 0026,
//! decision 10).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, CollectionId, SublocationId};
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::renewal::RenewalForm;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_batches::BatchId;
use crate::purchase_suggestions::SuggestionFields;
use crate::subscription_expiry::{SkippedRenewal, renewal_of_several};
use crate::staff::StaffId;
use crate::subscriptions::{
    Subscription, SubscriptionId, SubscriptionRefusal, SubscriptionsError,
};
use crate::vendors::VendorId;

/// Most subscriptions of one batch, which is one transaction of the writer (item 3).
pub const MAX_SUBSCRIPTIONS: usize = 500;

/// What a batch changes in each subscription: one thing (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionChange {
    /// Each starts again on its end date and keeps its own length.
    Renew,
    /// The vendor they are bought through.
    Vendor(VendorId),
    /// Where new Items go.
    Place(ItemPlace),
}

/// Where the Items of a subscription go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemPlace {
    /// The branch.
    pub branch: BranchId,
    /// The shelving place, one of the branch's.
    pub sublocation: Option<SublocationId>,
    /// The collection, one of the branch's.
    pub collection: Option<CollectionId>,
}

/// The dates a renewal writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionTerm {
    /// Its start date.
    pub start: Date,
    /// Its length.
    pub length: Option<Length>,
    /// The end date the library typed.
    pub typed_end: Option<Date>,
    /// The end date in force.
    pub end_date: Option<Date>,
    /// The day of its last renewal.
    pub renewed_on: Option<Date>,
}

/// What a subscription holds of what a batch changes: the value before or the value after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldBySubscription {
    /// Its dates.
    Term(SubscriptionTerm),
    /// Its vendor.
    Vendor(Option<VendorId>),
    /// Where its Items go.
    Place(ItemPlace),
}

impl SubscriptionChange {
    /// Whether it is the renewal, which has a permission of its own (item 4).
    #[must_use]
    pub const fn renews(self) -> bool {
        matches!(self, Self::Renew)
    }

    /// What `subscription` holds now of what this change writes.
    #[must_use]
    pub const fn held_by(self, subscription: &Subscription) -> HeldBySubscription {
        let draft = &subscription.draft;
        match self {
            Self::Renew => HeldBySubscription::Term(SubscriptionTerm {
                start: draft.terms.start,
                length: draft.terms.length,
                typed_end: draft.terms.typed_end,
                end_date: subscription.end_date,
                renewed_on: subscription.renewed_on,
            }),
            Self::Vendor(_) => HeldBySubscription::Vendor(draft.vendor),
            Self::Place(_) => HeldBySubscription::Place(ItemPlace {
                branch: draft.branch,
                sublocation: draft.sublocation,
                collection: draft.collection,
            }),
        }
    }
}

/// What a change does to one subscription (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchDecision {
    /// It takes this value; a renewal carries the form that gives it.
    Changes(HeldBySubscription, Option<RenewalForm>),
    /// It holds the value already.
    AlreadyRight,
    /// It is left as it is, and why.
    LeftAlone(SkippedRenewal),
}

/// What `change` does to `subscription`, whose frequency follows `rule`, on `today`: the
/// preview and the writer both ask here (items 6 and 7).
#[must_use]
pub fn decided(
    change: SubscriptionChange,
    subscription: &Subscription,
    rule: FrequencyRule,
    today: Date,
) -> BatchDecision {
    if subscription.closed {
        return BatchDecision::LeftAlone(SkippedRenewal::Closed);
    }
    let after = match change {
        SubscriptionChange::Renew => return renewed(subscription, rule, today),
        SubscriptionChange::Vendor(vendor) => HeldBySubscription::Vendor(Some(vendor)),
        SubscriptionChange::Place(asked) => {
            let draft = &subscription.draft;
            let stays = draft.branch == asked.branch;
            HeldBySubscription::Place(ItemPlace {
                branch: asked.branch,
                sublocation: asked.sublocation.or(draft.sublocation.filter(|_| stays)),
                collection: asked.collection.or(draft.collection.filter(|_| stays)),
            })
        }
    };
    if after == change.held_by(subscription) {
        BatchDecision::AlreadyRight
    } else {
        BatchDecision::Changes(after, None)
    }
}

/// The renewal of one subscription among several.
fn renewed(subscription: &Subscription, rule: FrequencyRule, today: Date) -> BatchDecision {
    let form = match renewal_of_several(subscription, rule) {
        Ok(form) => form,
        Err(skipped) => return BatchDecision::LeftAlone(skipped),
    };
    let schedule = subscription.draft.terms.schedule(rule);
    match form.clone().checked(&schedule, subscription.in_unit) {
        Ok(renewal) => BatchDecision::Changes(
            HeldBySubscription::Term(SubscriptionTerm {
                start: renewal.start,
                length: renewal.length,
                typed_end: renewal.end,
                end_date: renewal.end,
                renewed_on: Some(today),
            }),
            Some(form),
        ),
        // The length is the only part of the form a stored subscription can have wrong.
        Err(_) => BatchDecision::LeftAlone(SkippedRenewal::NoLength),
    }
}

/// One subscription of a batch, as the preview showed it (item 9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedSubscription {
    /// The subscription.
    pub id: SubscriptionId,
    /// The version shown.
    pub row_version: i64,
    /// The purchase suggestion its renewal adds, when the library asks for one
    /// (renewal-and-expiry.md, item 10).
    #[serde(default)]
    pub suggestion: Option<SuggestionFields>,
}

/// A batch to write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSubscriptionBatch {
    /// The change.
    pub change: SubscriptionChange,
    /// The subscriptions shown, at most [`MAX_SUBSCRIPTIONS`].
    pub picked: Vec<PickedSubscription>,
    /// Today in the library's time zone, the day a renewal records.
    pub today: Date,
    /// When.
    pub at: Timestamp,
}

/// A subscription of a batch that waits for its day (item 16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingSubscription {
    /// The subscription.
    pub id: SubscriptionId,
    /// What it held when the batch was left for the day.
    pub before: HeldBySubscription,
    /// The purchase suggestion its renewal adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<SuggestionFields>,
}

/// Why a batch left for a day did not change one of its subscriptions (item 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    /// What the batch changes in it is not what it was when the batch was left for the day.
    Changed,
    /// It is not in the library any more.
    Gone,
    /// It cannot take the change any more.
    Refused(SkippedRenewal),
}

impl LeftOut {
    /// The Fluent key of the reason.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Changed => "subscription-batch-left-changed",
            Self::Gone => "subscription-batch-left-gone",
            Self::Refused(why) => why.message_key(),
        }
    }
}

/// Why a batch left for a day changed nothing at all (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// Who left it has no account or permission any more.
    NotAllowed,
    /// The vendor is gone or inactive.
    Vendor,
    /// The branch, the shelving place or the collection is gone.
    Place,
}

impl Stopped {
    /// What a refusal of the whole batch means for it, when it is one that lasts.
    #[must_use]
    pub const fn of(refusal: &SubscriptionRefusal) -> Option<Self> {
        match refusal {
            SubscriptionRefusal::UnknownVendor | SubscriptionRefusal::InactiveVendor => {
                Some(Self::Vendor)
            }
            SubscriptionRefusal::UnknownBranch
            | SubscriptionRefusal::SublocationOfAnotherBranch
            | SubscriptionRefusal::CollectionOfAnotherBranch => Some(Self::Place),
            _ => None,
        }
    }

    /// The Fluent key of the reason.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NotAllowed => "subscription-batch-stopped-permission",
            Self::Vendor => "subscription-batch-stopped-vendor",
            Self::Place => "subscription-batch-stopped-place",
        }
    }
}

/// The day a batch was left for, and what came of it (items 16 to 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The day, in the library's time zone.
    pub on: Date,
    /// The change.
    pub change: SubscriptionChange,
    /// The subscriptions still to change; none once its day came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<WaitingSubscription>,
    /// Those left out on the day, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<(SubscriptionId, LeftOut)>,
    /// Why nothing was changed on the day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Stopped>,
}

/// The change of a batch as the register keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeptChange {
    /// One left for a day.
    Planned(Plan),
    /// One made at once.
    AtOnce(SubscriptionChange),
}

impl KeptChange {
    /// What it changes.
    #[must_use]
    pub const fn change(&self) -> SubscriptionChange {
        match self {
            Self::Planned(plan) => plan.change,
            Self::AtOnce(change) => *change,
        }
    }
}

/// How far ahead a batch can be left for (item 16).
pub const MAX_DAYS_AHEAD: i32 = 366;

/// Whether a batch can be left on `today` for the day `on`: a day to come, within a year.
#[must_use]
pub fn can_wait_for(on: Date, today: Date) -> bool {
    on > today && (on - today).get_days() <= MAX_DAYS_AHEAD
}

/// A batch whose day came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueBatch {
    /// The batch.
    pub batch: BatchId,
    /// Whether it renews, which asks for the permission to renew.
    pub renewal: bool,
    /// Who left it for the day, while the account exists.
    pub author: Option<StaffId>,
}

/// What a batch or its undoing did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchDone {
    /// The number of the batch.
    pub batch: BatchId,
    /// The subscriptions written.
    pub changed: Vec<SubscriptionId>,
    /// How many were left as they are.
    pub left: usize,
}

/// A batch as the register shows it (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchRow {
    /// Its number.
    pub id: BatchId,
    /// What it changed.
    pub change: SubscriptionChange,
    /// Who made it, by login, while the account exists.
    pub author: Option<String>,
    /// When.
    pub at: Timestamp,
    /// How many subscriptions changed.
    pub changed: u64,
    /// The day it was left for, when it was not made at once.
    pub plan: Option<Plan>,
    /// Whether its subscriptions still wait for the day.
    pub waits: bool,
    /// When it was undone, and by whom.
    pub undone: Option<(Timestamp, Option<String>)>,
}

/// What became of a subscription of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchRowState {
    /// It holds the batch's value, so undoing gives back the one before.
    Changed,
    /// The undoing gave back the value before.
    GivenBack,
    /// Its value is another one since, or the undoing left it: it holds this one now.
    ChangedSince(HeldBySubscription),
}

/// A subscription of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedSubscription {
    /// The subscription.
    pub id: SubscriptionId,
    /// Its title.
    pub title: String,
    /// The value before.
    pub before: HeldBySubscription,
    /// The value the batch gave.
    pub after: HeldBySubscription,
    /// What became of it.
    pub state: BatchRowState,
}

/// A batch with its subscriptions, by title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchPage {
    /// The batch.
    pub batch: SubscriptionBatchRow,
    /// Its subscriptions; one deleted since is not among them.
    pub rows: Vec<ChangedSubscription>,
    /// The titles of the subscriptions its plan names, those that still exist.
    pub titles: BTreeMap<SubscriptionId, String>,
}

/// The batches of subscriptions, read.
pub trait SubscriptionBatches: Send + Sync {
    /// Page `page` of the batches, newest first, and how many there are.
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscription_batches(
        &self,
        page: usize,
    ) -> Result<(Vec<SubscriptionBatchRow>, usize), SubscriptionsError>;

    /// One batch, or `None` when no batch of subscriptions has the number.
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscription_batch(
        &self,
        id: BatchId,
    ) -> Result<Option<SubscriptionBatchPage>, SubscriptionsError>;

    /// The batches left for `today` or a day before it that still wait, the oldest day first.
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn due_batches(&self, today: Date) -> Result<Vec<DueBatch>, SubscriptionsError>;
}

#[cfg(test)]
#[path = "subscription_batches_tests.rs"]
mod tests;
