// SPDX-License-Identifier: GPL-3.0-or-later
//! Searching serial subscriptions: what goes into their index, and the indexer that
//! follows the effect outbox (docs/specs/serials/subscriptions.md, items 20 and 21).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_domain::catalog::{BranchId, InstanceId};
use jiff::civil::Date;

use crate::search::{Effect, EffectLog, EffectLogError, SearchError};
use crate::subscriptions::{SubscriptionId, SubscriptionsError};
use crate::vendors::VendorId;

/// Effect kind asking the index to rebuild one subscription's document after commit.
pub const REINDEX_SUBSCRIPTION: &str = "serials.reindex_subscription";

/// Everything the index knows about one subscription (item 20.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionDocument {
    /// The subscription; one document each.
    pub id: SubscriptionId,
    /// The Instance it receives.
    pub instance: InstanceId,
    /// The Instance's title.
    pub title: String,
    /// Where the Instance's title stands in a list, without its initial article
    /// ([title order](../../../docs/specs/catalog/title-order.md)).
    pub title_key: String,
    /// The Instance's ISSNs, as written.
    pub issns: Vec<String>,
    /// The call number of new Items.
    pub call_number: Option<String>,
    /// The branch of new Items.
    pub branch: BranchId,
    /// The vendor it names, if any (docs/specs/acquisitions/vendors.md, item 12).
    pub vendor: Option<VendorId>,
    /// Whether it is closed.
    pub closed: bool,
    /// Its end date, typed or computed.
    pub end_date: Option<Date>,
}

/// A subscription's state, decided when searching (item 20.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubscriptionState {
    /// Not closed and not expired.
    Open,
    /// Closed (task 10.6).
    Closed,
    /// Not closed, with an end date before today.
    Expired,
}

impl SubscriptionState {
    /// Every state, in the order the filter offers them.
    pub const ALL: [Self; 3] = [Self::Open, Self::Expired, Self::Closed];

    /// The state's name in a query string.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Expired => "expired",
        }
    }

    /// The state named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }

    /// The state of a subscription on `today`.
    ///
    /// Koha: `C4::Serials::HasSubscriptionStrictlyExpired`
    #[must_use]
    pub fn of(closed: bool, end_date: Option<Date>, today: Date) -> Self {
        if closed {
            Self::Closed
        } else if end_date.is_some_and(|end| end < today) {
            Self::Expired
        } else {
            Self::Open
        }
    }
}

/// A date as a number that sorts as the date does: `20260115` for 15 January 2026.
#[must_use]
pub fn day_number(date: Date) -> i64 {
    i64::from(date.year()) * 10_000 + i64::from(date.month()) * 100 + i64::from(date.day())
}

/// The longest text a subscription search reads.
pub const MAX_WORDS_CHARS: usize = 200;

/// What staff asked for (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionQuery<'a> {
    /// The words typed; every one must match. Blank lists every subscription.
    pub words: &'a str,
    /// Only the subscriptions of this branch.
    pub branch: Option<BranchId>,
    /// Only the subscriptions that name this vendor (docs/specs/acquisitions/vendors.md,
    /// item 12).
    pub vendor: Option<VendorId>,
    /// Only the subscriptions in this state.
    pub state: Option<SubscriptionState>,
    /// Only the open subscriptions that end before a date (renewal-and-expiry.md,
    /// item 18).
    pub ending: Option<Ending>,
    /// Today, in the library's time zone, for the states and `ending`.
    pub today: Date,
}

/// What the expiry worklist asks for (renewal-and-expiry.md, item 18): open subscriptions
/// whose end date is before `before` and, unless `expired_too`, after today.
///
/// Koha: `serials/checkexpiration.pl`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ending {
    /// The date "expiring before".
    pub before: Date,
    /// "Also show expired" (Koha: `showhistoricexpired`).
    pub expired_too: bool,
}

/// One page of subscriptions, by title then number, with how many match in all.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubscriptionResults {
    /// How many subscriptions match.
    pub total: usize,
    /// The page.
    pub subscriptions: Vec<SubscriptionId>,
}

/// One change to the index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionBatch {
    /// Documents to add or replace (by subscription).
    pub upserts: Vec<SubscriptionDocument>,
    /// Subscriptions whose documents go away.
    pub removals: Vec<SubscriptionId>,
    /// The last outbox id this batch covers; saved with the commit.
    pub cursor: i64,
}

/// Port: the subscriptions' index.
pub trait SubscriptionIndex: Send + Sync {
    /// The last outbox id already in the index (0 for a new index).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<i64, SearchError>;

    /// Applies `batch` and commits it with its cursor, atomically.
    ///
    /// # Errors
    ///
    /// When the index cannot be written.
    fn apply(&self, batch: SubscriptionBatch) -> Result<(), SearchError>;

    /// The subscriptions matching `query`, by title then number, skipping `offset` and
    /// returning at most `limit`, with the total.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn search(
        &self,
        query: &SubscriptionQuery<'_>,
        offset: usize,
        limit: usize,
    ) -> Result<SubscriptionResults, SearchError>;
}

/// Port: the documents of subscriptions, read from storage.
pub trait SubscriptionSource: Send + Sync {
    /// The documents of `subscriptions` that still exist, and of every subscription of
    /// `instances`, by subscription.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn documents(
        &self,
        subscriptions: &[SubscriptionId],
        instances: &[InstanceId],
    ) -> Result<Vec<SubscriptionDocument>, SubscriptionsError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubscriptionIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// The subscriptions could not be read.
    #[error(transparent)]
    Source(#[from] SubscriptionsError),
    /// The index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the subscriptions' index up to the end of the outbox, `batch` effects at a
/// time, until it is there or `should_stop` returns true; returns the effects read. A
/// subscription's effect asks for its document; an Instance's, for its subscriptions'
/// (item 20.1).
///
/// # Errors
///
/// [`SubscriptionIndexError`] when the outbox, storage or the index fails.
pub fn index_subscriptions_until<L, S, I>(
    log: &L,
    source: &S,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<u64, SubscriptionIndexError>
where
    L: EffectLog + ?Sized,
    S: SubscriptionSource + ?Sized,
    I: SubscriptionIndex + ?Sized,
{
    let mut read = 0_u64;
    while !should_stop() {
        let cursor = index.cursor()?;
        let effects = log.after(cursor, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        read = read.saturating_add(u64::try_from(effects.len()).unwrap_or(u64::MAX));
        let mut subscriptions = BTreeSet::new();
        let mut instances = BTreeSet::new();
        for logged in &effects {
            match logged.effect {
                Effect::ReindexSubscription(id) => {
                    subscriptions.insert(id);
                }
                Effect::ReindexInstance(instance) => {
                    instances.insert(instance);
                }
                Effect::ReindexSuggestion(_)
                | Effect::ReindexVendor(_)
                | Effect::ReindexOrderLine(_)
                | Effect::ReindexInvoice(_)
                | Effect::ReindexAuthority(_)
                | Effect::ReindexLoneWork(_)
                | Effect::ReindexPages
                | Effect::ReindexLooseTitles
                | Effect::Other => {}
            }
        }
        if subscriptions.is_empty() && instances.is_empty() {
            index.apply(SubscriptionBatch {
                upserts: Vec::new(),
                removals: Vec::new(),
                cursor: last,
            })?;
            continue;
        }
        let asked: Vec<SubscriptionId> = subscriptions.iter().copied().collect();
        let instances: Vec<InstanceId> = instances.into_iter().collect();
        let upserts = source.documents(&asked, &instances)?;
        for document in &upserts {
            subscriptions.remove(&document.id);
        }
        index.apply(SubscriptionBatch {
            upserts,
            removals: subscriptions.into_iter().collect(),
            cursor: last,
        })?;
    }
    Ok(read)
}

#[cfg(test)]
#[path = "subscription_search_tests.rs"]
mod tests;
