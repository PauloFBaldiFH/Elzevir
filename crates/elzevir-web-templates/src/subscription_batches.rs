// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages that change or renew many subscriptions at once
//! (docs/specs/serials/subscription-batches.md).

use askama::Template;

use crate::{ChoiceGroup, ContentChoice, I18n, Notice};

/// A subscription with what a batch changes in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchValue {
    /// Its page.
    pub url: String,
    /// Its title.
    pub title: String,
    /// The value before.
    pub before: String,
    /// The value after.
    pub after: String,
    /// What became of it since, when it no longer holds the value.
    pub since: Option<String>,
}

/// A subscription to tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionTick {
    /// Its number and the version read, `id:version`.
    pub value: String,
    /// Whether it is ticked.
    pub ticked: bool,
    /// Its title.
    pub title: String,
    /// Its branch.
    pub branch: String,
    /// Its vendor, or that it has none.
    pub vendor: String,
    /// Its end date, or that it has none.
    pub end_date: String,
}

/// The changes on offer, by what the account may do, with what was chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubscriptionBatchForm {
    /// Whether the account may renew.
    pub renews: bool,
    /// Whether the account may edit.
    pub edits: bool,
    /// The change marked: `renovar`, `fornecedor` or `lugar`; empty for none.
    pub what: &'static str,
    /// The vendors that sell.
    pub vendors: Vec<ContentChoice>,
    /// The branches.
    pub branches: Vec<ContentChoice>,
    /// The shelving places, under their branches.
    pub sublocations: Vec<ChoiceGroup>,
    /// The collections, under their branches.
    pub collections: Vec<ChoiceGroup>,
}

/// What a batch would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchPreview {
    /// How many change, are right already and are left alone.
    pub counts: Vec<String>,
    /// Those that change.
    pub changing: Vec<SubscriptionBatchValue>,
    /// Those left alone, each with why.
    pub left: Vec<String>,
    /// The button that writes, with the number; none when nothing changes.
    pub button: Option<String>,
    /// What the button sends again.
    pub again: Vec<(&'static str, String)>,
    /// The day typed to leave the batch for.
    pub day: String,
    /// The first day it can be left for.
    pub from: String,
}

/// Choosing the change, with its preview (items 1 to 9).
#[derive(Template)]
#[template(path = "staff_subscription_batch_new.html")]
pub struct StaffSubscriptionBatchNew<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session token.
    pub csrf: &'a str,
    /// Why nothing was shown or written.
    pub refused: Option<String>,
    /// What would change.
    pub preview: Option<SubscriptionBatchPreview>,
    /// The changes on offer.
    pub form: SubscriptionBatchForm,
    /// The subscriptions to tick.
    pub rows: Vec<SubscriptionTick>,
    /// The numbers of those on the page, for it to show them all again.
    pub listed: String,
}

/// A line of the list of batches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatchLine {
    /// Its number.
    pub id: i64,
    /// What it changed.
    pub change: String,
    /// When and by whom.
    pub about: String,
    /// How many changed, and whether it was undone.
    pub state: String,
}

/// The batches, newest first (item 10).
#[derive(Template)]
#[template(path = "staff_subscription_batches.html")]
pub struct StaffSubscriptionBatches<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// How many there are.
    pub total: String,
    /// The batches of the page.
    pub rows: Vec<SubscriptionBatchLine>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// One batch, with its undoing (items 10, 13 and 14).
#[derive(Template)]
#[template(path = "staff_subscription_batch.html")]
pub struct StaffSubscriptionBatch<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session token.
    pub csrf: &'a str,
    /// The batch.
    pub batch: SubscriptionBatchLine,
    /// What was just done or refused.
    pub notice: Option<Notice>,
    /// How many hold another value since.
    pub changed_since: Option<String>,
    /// How many the undoing gives back, for who may undo it; none offers no button.
    pub to_undo: Option<u64>,
    /// Its subscriptions.
    pub rows: Vec<SubscriptionBatchValue>,
    /// Whether the batch waits for its day and the staff member may call it off.
    pub call_off: bool,
    /// The subscriptions that wait for the day: address and title.
    pub waiting: Vec<(String, String)>,
    /// Those left out on the day, each with why.
    pub left: Vec<String>,
}
