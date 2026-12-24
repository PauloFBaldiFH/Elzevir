// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing or renewing many subscriptions at once, with a preview, a number and an undoing
//! (docs/specs/serials/subscription-batches.md; evolution roadmap item W3-21; ADR 0026,
//! decision 10).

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
use crate::subscriptions::{Subscription, SubscriptionId, SubscriptionsError};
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
}

#[cfg(test)]
#[path = "subscription_batches_tests.rs"]
mod tests;
