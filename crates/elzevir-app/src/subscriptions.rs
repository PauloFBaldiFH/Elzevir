// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands on serial subscriptions (docs/specs/serials/subscriptions.md).

use std::collections::BTreeMap;

use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, PolicyId, SublocationId};
use elzevir_domain::serial::frequency::Count;
use elzevir_domain::serial::history::{History, HistoryForm, HistoryRefusal, MAX_ISSUE_COUNT};
use elzevir_domain::serial::renewal::{RenewalForm, RenewalRefusal};
use elzevir_domain::serial::subscription::Terms;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::patron_batches::BatchId;
use crate::purchase_suggestions::{SuggestionFields, SuggestionRefusal};
use crate::read_mark::ReadMark;
use crate::serials::{FrequencyId, PatternId};
use crate::vendors::VendorId;

/// A subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SubscriptionId(pub i64);

/// The language whose day, month and season names print a subscription's numbers (item
/// 1.4; Koha: `locale`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubscriptionLanguage {
    /// English.
    English,
    /// Brazilian Portuguese.
    Portuguese,
}

impl SubscriptionLanguage {
    /// The language as stored, a BCP 47 tag.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Portuguese => "pt-BR",
        }
    }

    /// The language stored as `tag`.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "en" => Some(Self::English),
            "pt-BR" => Some(Self::Portuguese),
            _ => None,
        }
    }
}

/// What a subscription is saved with (item 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionDraft {
    /// The Instance it receives.
    pub instance: InstanceId,
    /// The branch of new Items.
    pub branch: BranchId,
    /// The shelving place of new Items, one of the branch's.
    pub sublocation: Option<SublocationId>,
    /// The collection of new Items, one of the branch's.
    pub collection: Option<CollectionId>,
    /// Whether receiving an issue adds Items.
    pub adds_items: bool,
    /// The circulation policy of new Items (Koha: `itemtype`).
    pub item_policy: Option<PolicyId>,
    /// The circulation policy a previous issue's Item takes when it becomes loanable
    /// (Koha: `previousitemtype`; docs/specs/serials/receiving.md, item 23).
    pub previous_policy: Option<PolicyId>,
    /// The vendor it is bought through, if any (Koha: `aqbooksellerid`;
    /// docs/specs/acquisitions/vendors.md, item 11).
    pub vendor: Option<VendorId>,
    /// The frequency.
    pub frequency: FrequencyId,
    /// The numbering pattern.
    pub pattern: PatternId,
    /// The language of the numbers' names; none is the library's.
    pub language: Option<SubscriptionLanguage>,
    /// Dates, length, irregular issues, counters and notes, checked by the domain.
    pub terms: Terms,
    /// How it keeps and shows its history (history-and-alerts.md, items 2 and 5).
    #[serde(default)]
    pub history: HistorySettings,
}

/// How a subscription keeps and shows its history, and whether it offers new-issue alerts
/// (docs/specs/serials/history-and-alerts.md, items 2, 3, 5 and 18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistorySettings {
    /// Whether staff keep the received and missing lists by hand, so that changing and
    /// deleting issues leaves them (Koha: `manualhistory`).
    pub manual: bool,
    /// How many of the latest issues the staff record shows; none uses the library's
    /// setting (Koha: `staffdisplaycount`).
    pub staff_count: Option<u8>,
    /// How many the OPAC record shows; none uses the library's setting (Koha:
    /// `opacdisplaycount`).
    pub opac_count: Option<u8>,
    /// Whether patrons may ask to be told of new issues (item 18; Koha: a `letter` on the
    /// subscription).
    #[serde(default)]
    pub offers_alerts: bool,
}

impl HistorySettings {
    /// Whether each count is within 1 to [`MAX_ISSUE_COUNT`] (item 5).
    #[must_use]
    pub fn counts_fit(self) -> bool {
        [self.staff_count, self.opac_count]
            .into_iter()
            .flatten()
            .all(|count| (1..=MAX_ISSUE_COUNT).contains(&count))
    }
}

/// The expected issue as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedIssueRow {
    /// Its planned date, none for an irregular frequency's later issues.
    pub planned: Option<Date>,
    /// Which issue of its unit it is.
    pub in_unit: Count,
    /// The counters' values that number it.
    pub values: [i64; 3],
}

/// A subscription as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    /// Which subscription.
    pub id: SubscriptionId,
    /// What it was saved with; `terms.values` and `terms.inner` are where the counters
    /// stand now.
    pub draft: SubscriptionDraft,
    /// Which issue of its unit the expected issue is (Koha: `countissuesperunit`).
    pub in_unit: Count,
    /// The end date, typed or computed (item 6).
    pub end_date: Option<Date>,
    /// Whether it is closed (renewal-and-expiry.md, item 12).
    pub closed: bool,
    /// The day of its last renewal (renewal-and-expiry.md, item 7; Koha: `reneweddate`).
    pub renewed_on: Option<Date>,
    /// The expected issue, if any.
    pub expected: Option<ExpectedIssueRow>,
    /// The version the edit form sends back.
    pub row_version: i64,
}

/// A subscription as the list shows it (item 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionLine {
    /// The subscription.
    pub subscription: Subscription,
    /// Its Instance's title.
    pub title: String,
    /// Its Instance's ISSNs, as written.
    pub issns: Vec<String>,
}

/// What the subscription form shows of the Instance it receives (item 23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceHeading {
    /// Its title.
    pub title: String,
    /// Its ISSNs, as written.
    pub issns: Vec<String>,
}

/// A change to the subscriptions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubscriptionCommand {
    /// A new subscription, with its first expected issue (items 13 and 17).
    Create {
        /// What it is saved with.
        draft: Box<SubscriptionDraft>,
    },
    /// A change to a subscription read at `row_version` (item 14).
    Edit {
        /// The subscription.
        id: SubscriptionId,
        /// The version the person read.
        row_version: i64,
        /// What it is saved with.
        draft: Box<SubscriptionDraft>,
        /// The expected issue's new date, when the person changed it.
        expected_on: Option<Date>,
    },
    /// The subscription and its expected issue are deleted (item 16).
    Delete {
        /// The subscription.
        id: SubscriptionId,
        /// The version the person read.
        row_version: i64,
    },
    /// The subscription's history, as staff edit it (history-and-alerts.md, item 4).
    EditHistory {
        /// The subscription.
        id: SubscriptionId,
        /// The history as typed; the writer applies its rules.
        form: Box<HistoryForm>,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// A renewal: a new start, length and end date (renewal-and-expiry.md, items 6 to 8).
    Renew {
        /// The subscription.
        id: SubscriptionId,
        /// The version the person read.
        row_version: i64,
        /// The renewal as typed; the writer applies its rules.
        form: RenewalForm,
        /// Today in the library's time zone, the day the renewal records.
        today: Date,
        /// The purchase suggestion it adds when the library chose so
        /// (renewal-and-expiry.md, item 10), read by [`renewal_suggestion`].
        ///
        /// [`renewal_suggestion`]: crate::suggestion_catalog::renewal_suggestion
        #[serde(default)]
        suggestion: Option<Box<SuggestionFields>>,
    },
    /// The subscription closes, and its expected issue stops (renewal-and-expiry.md,
    /// item 12).
    Close {
        /// The subscription.
        id: SubscriptionId,
        /// The version the person read.
        row_version: i64,
    },
    /// The subscription opens again, and the issue closing stopped is expected again
    /// (renewal-and-expiry.md, item 13).
    Reopen {
        /// The subscription.
        id: SubscriptionId,
        /// The version the person read.
        row_version: i64,
    },
    /// Many subscriptions change or are renewed at once
    /// (docs/specs/serials/subscription-batches.md).
    ChangeSeveral(crate::subscription_batches::NewSubscriptionBatch),
    /// A batch of subscriptions is undone (subscription-batches.md, items 13 to 15).
    UndoSeveral {
        /// The batch.
        batch: BatchId,
        /// Whether the batch renewed, which asks for the permission to renew; refused when
        /// it did not.
        renewal: bool,
        /// When.
        at: jiff::Timestamp,
    },
    /// A batch is left for a day to come (subscription-batches.md, item 16).
    PlanSeveral {
        /// The batch, as it would be made now.
        batch: crate::subscription_batches::NewSubscriptionBatch,
        /// The day.
        on: Date,
    },
    /// A batch that waits for its day is called off (item 17).
    CallOffSeveral {
        /// The batch.
        batch: BatchId,
        /// Whether it renews; refused when it does not.
        renewal: bool,
        /// When.
        at: jiff::Timestamp,
    },
    /// The day of a batch came: it is made in the name of who left it (item 18).
    MakePlanned {
        /// The batch.
        batch: BatchId,
        /// Whether it renews; refused when it does not.
        renewal: bool,
        /// Today in the library's time zone.
        today: Date,
        /// When.
        at: jiff::Timestamp,
    },
    /// The day of a batch came and it cannot be made (item 19).
    StopPlanned {
        /// The batch.
        batch: BatchId,
        /// Why.
        why: crate::subscription_batches::Stopped,
        /// When.
        at: jiff::Timestamp,
    },
    /// A Koha subscription from the switch, without an expected issue (item 25).
    MigrateKoha {
        /// What it becomes, with Koha's numbers and codes.
        subscription: Box<crate::koha_migration::KohaSubscription>,
        /// When the switch runs, the moment its alert requests record, since Koha keeps
        /// none (docs/specs/serials/history-and-alerts.md, item 30).
        #[serde(default)]
        at: jiff::Timestamp,
    },
}

impl SubscriptionCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "subscriptions.create",
            Self::Edit { .. } => "subscriptions.edit",
            Self::Delete { .. } => "subscriptions.delete",
            Self::EditHistory { .. } => "subscriptions.edit_history",
            Self::MigrateKoha { .. } => "subscriptions.migrate_koha",
            Self::Renew { .. } => "subscriptions.renew",
            Self::Close { .. } => "subscriptions.close",
            Self::Reopen { .. } => "subscriptions.reopen",
            Self::ChangeSeveral(batch) if batch.change.renews() => "subscriptions.renew_batch",
            Self::ChangeSeveral(_) => "subscriptions.change_batch",
            Self::UndoSeveral { .. } => "subscriptions.undo_batch",
            Self::PlanSeveral { .. } => "subscriptions.plan_batch",
            Self::CallOffSeveral { .. } => "subscriptions.call_off_batch",
            Self::MakePlanned { .. } => "subscriptions.make_planned_batch",
            Self::StopPlanned { .. } => "subscriptions.stop_planned_batch",
        }
    }
}

/// What a successful subscription command returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionOutput {
    /// The subscription saved, new or changed, with its new version.
    Saved {
        /// Which subscription.
        id: SubscriptionId,
        /// Its version now.
        row_version: i64,
    },
    /// The subscription was deleted.
    Deleted,
    /// The history was saved.
    HistorySaved,
    /// What a batch or its undoing did (subscription-batches.md).
    Batch(crate::subscription_batches::SubscriptionBatchDone),
    /// The Koha subscription is here (item 25).
    Switched {
        /// Which subscription.
        id: SubscriptionId,
        /// Whether an earlier switch brought it, so it was left as it is.
        again: bool,
        /// Koha's item types that name no switched circulation policy (item 25).
        unmapped: UnmappedTypes,
        /// Whether Koha named a vendor the switch did not bring, so the subscription has
        /// none (docs/specs/acquisitions/vendors.md, item 13).
        vendor_missing: bool,
        /// Koha's alert requests written (docs/specs/serials/history-and-alerts.md,
        /// item 30).
        alerts: usize,
        /// `alertid`s of the requests whose patron the switch did not bring.
        alerts_left: Vec<u64>,
        /// Koha's routing list places written (docs/specs/serials/routing-lists.md,
        /// item 20).
        routing: usize,
        /// `routingid`s of the places whose patron the switch did not bring.
        routing_left: Vec<u64>,
    },
}

/// Which of a Koha subscription's item types name no switched circulation policy, so the
/// subscription was written without that policy (item 25).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnmappedTypes {
    /// `itemtype`, the policy of new Items.
    pub new_items: bool,
    /// `previousitemtype`, the policy of previous issues.
    pub previous_issues: bool,
}

/// What a Koha subscription needs that did not arrive (item 25.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchMissing {
    /// The record, by `biblionumber`.
    Record,
    /// The branch, by `branchcode`, or none.
    Branch,
    /// The frequency, by Koha `id`.
    Frequency,
    /// The numbering pattern, by Koha `id`.
    Pattern,
}

impl SwitchMissing {
    /// What the report says.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Record => "its record did not arrive",
            Self::Branch => "its library did not arrive",
            Self::Frequency => "its frequency did not arrive",
            Self::Pattern => "its numbering pattern did not arrive",
        }
    }
}

/// The mark of what the form of a subscription's history shows.
#[must_use]
pub fn history_mark(history: &History) -> ReadMark {
    ReadMark::of(&(
        (history.start, history.end),
        (&history.lists.received, &history.lists.missing),
        (&history.staff_note, &history.public_note),
    ))
}

/// Why a subscription command was refused (items 4, 14 and 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SubscriptionRefusal {
    /// No such subscription.
    #[error("no such subscription")]
    Unknown,
    /// Someone changed the subscription since it was read.
    #[error("the subscription changed meanwhile")]
    Stale,
    /// No such Instance.
    #[error("no such Instance")]
    UnknownInstance,
    /// No such branch.
    #[error("no such branch")]
    UnknownBranch,
    /// It is of a branch where the account does not work, and the library keeps each branch
    /// apart (staff-profiles.md, item 42e).
    #[error("the subscription belongs to a branch where this account does not work")]
    OtherBranch,
    /// The shelving place is not one of the branch's.
    #[error("the shelving place is not one of the branch's")]
    SublocationOfAnotherBranch,
    /// The collection is not one of the branch's.
    #[error("the collection is not one of the branch's")]
    CollectionOfAnotherBranch,
    /// The circulation policy of new Items does not exist.
    #[error("no such circulation policy")]
    UnknownPolicy,
    /// The circulation policy of previous issues does not exist.
    #[error("no such circulation policy for previous issues")]
    UnknownPreviousPolicy,
    /// No such vendor.
    #[error("no such vendor")]
    UnknownVendor,
    /// The vendor is inactive and the subscription did not name it already.
    #[error("the vendor is inactive")]
    InactiveVendor,
    /// No such frequency.
    #[error("no such frequency")]
    UnknownFrequency,
    /// No such pattern.
    #[error("no such numbering pattern")]
    UnknownPattern,
    /// The frequency is retired and the subscription is new or takes it now.
    #[error("the frequency is retired")]
    RetiredFrequency,
    /// The pattern is retired and the subscription is new or takes it now.
    #[error("the numbering pattern is retired")]
    RetiredPattern,
    /// The frequency is irregular and the length is in weeks or months.
    #[error("an irregular frequency is counted in issues")]
    IrregularNeedsIssues,
    /// The subscription has issues other than its expected one.
    #[error("the subscription has {issues} issues besides the expected one")]
    HasIssues {
        /// How many.
        issues: usize,
    },
    /// A Koha subscription refers to something the switch did not bring (item 25.3).
    #[error("{}", .0.describe())]
    NotSwitched(SwitchMissing),
    /// A count of issues to show is outside 1 to 100 (history-and-alerts.md, item 5).
    #[error("a count of issues to show is outside 1 to 100")]
    BadIssueCount,
    /// Someone changed the history since its form was opened, or receiving an issue did.
    #[error("the history changed since it was read")]
    HistoryStale,
    /// The history breaks one of its rules (history-and-alerts.md, item 4).
    #[error("the history is refused: {0:?}")]
    History(HistoryRefusal),
    /// A closed subscription is not renewed (renewal-and-expiry.md, item 8).
    #[error("the subscription is closed")]
    Closed,
    /// The renewal breaks one of its rules (renewal-and-expiry.md, item 6).
    #[error("the renewal is refused: {0}")]
    Renewal(RenewalRefusal),
    /// The renewal's purchase suggestion breaks one of its rules (renewal-and-expiry.md,
    /// item 10).
    #[error("the renewal's suggestion is refused: {0}")]
    Suggestion(SuggestionRefusal),
    /// A batch of no subscription, or of more than it takes (subscription-batches.md, item 3).
    #[error("a batch has from 1 to 500 subscriptions")]
    BatchSize,
    /// No subscription of the batch would change (subscription-batches.md, item 8).
    #[error("no subscription of the batch changes")]
    BatchChangesNothing,
    /// No such batch of subscriptions, or not of the kind asked.
    #[error("no such batch of subscriptions")]
    UnknownBatch,
    /// A batch left for today, for a day past, or for more than a year ahead (item 16 there).
    #[error("a batch waits for a day to come, within a year")]
    BatchDay,
    /// The batch does not wait for a day: it was made or called off (item 17 there).
    #[error("the batch does not wait any more")]
    BatchNotWaiting,
    /// The batch was undone before (subscription-batches.md, item 13).
    #[error("the batch was already undone")]
    BatchUndone,
}

impl SubscriptionRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Unknown => "subscription-unknown",
            Self::Stale => "subscription-stale",
            Self::HistoryStale => "form-stale",
            Self::UnknownInstance => "subscription-unknown-instance",
            Self::UnknownBranch => "subscription-unknown-branch",
            Self::OtherBranch => "subscription-other-branch",
            Self::SublocationOfAnotherBranch => "subscription-sublocation-of-another-branch",
            Self::CollectionOfAnotherBranch => "subscription-collection-of-another-branch",
            Self::UnknownPolicy | Self::UnknownPreviousPolicy => "subscription-unknown-policy",
            Self::UnknownVendor => "subscription-unknown-vendor",
            Self::InactiveVendor => "subscription-inactive-vendor",
            Self::UnknownFrequency => "subscription-unknown-frequency",
            Self::UnknownPattern => "subscription-unknown-pattern",
            Self::RetiredFrequency => "subscription-retired-frequency",
            Self::RetiredPattern => "subscription-retired-pattern",
            Self::IrregularNeedsIssues => "subscription-irregular-needs-issues",
            Self::HasIssues { .. } => "subscription-has-issues",
            Self::NotSwitched(_) => "subscription-not-switched",
            Self::BadIssueCount => "subscription-bad-issue-count",
            Self::History(refusal) => refusal.message_key(),
            Self::Closed => "subscription-closed",
            Self::Renewal(refusal) => refusal.message_key(),
            Self::Suggestion(refusal) => refusal.message_key(),
            Self::BatchSize => "subscription-batch-size",
            Self::BatchChangesNothing => "subscription-batch-nothing",
            Self::UnknownBatch => "subscription-batch-unknown",
            Self::BatchDay => "subscription-batch-bad-day",
            Self::BatchNotWaiting => "subscription-batch-not-waiting",
            Self::BatchUndone => "subscription-batch-undone-before",
        }
    }
}

/// A subscription read or change failed or was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubscriptionsError {
    /// The change was refused.
    #[error(transparent)]
    Refused(#[from] SubscriptionRefusal),
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("subscriptions unavailable: {0}")]
    Unavailable(String),
}

/// The subscriptions, read and changed.
pub trait Subscriptions: Send + Sync {
    /// One subscription.
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscription(&self, id: SubscriptionId) -> Result<Option<Subscription>, SubscriptionsError>;

    /// The subscriptions of an Instance, oldest first.
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscriptions_of(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<Subscription>, SubscriptionsError>;

    /// How many subscriptions each of `instances` has; those with none are left out
    /// (history-and-alerts.md, item 9).
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscription_counts(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, usize>, SubscriptionsError>;

    /// The subscriptions `ids` with their Instance's title and ISSNs, in the order given;
    /// those that no longer exist are left out (item 22).
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn lines(&self, ids: &[SubscriptionId]) -> Result<Vec<SubscriptionLine>, SubscriptionsError>;

    /// The history of subscription `id`, or `None` when the subscription does not exist
    /// (history-and-alerts.md, item 1).
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn subscription_history(
        &self,
        id: SubscriptionId,
    ) -> Result<Option<History>, SubscriptionsError>;

    /// The title and ISSNs of `instance`, or `None` when it does not exist (item 23).
    ///
    /// # Errors
    /// [`SubscriptionsError::Unavailable`] when storage fails.
    fn heading(&self, instance: InstanceId) -> Result<Option<InstanceHeading>, SubscriptionsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`SubscriptionsError`] when it is refused or storage fails.
    fn change(
        &self,
        actor: crate::staff::StaffId,
        command: SubscriptionCommand,
    ) -> Result<SubscriptionOutput, SubscriptionsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_round_trip_their_tags() {
        for language in [
            SubscriptionLanguage::English,
            SubscriptionLanguage::Portuguese,
        ] {
            assert_eq!(
                SubscriptionLanguage::from_tag(language.tag()),
                Some(language)
            );
        }
        assert_eq!(SubscriptionLanguage::from_tag("fre"), None);
    }
}
