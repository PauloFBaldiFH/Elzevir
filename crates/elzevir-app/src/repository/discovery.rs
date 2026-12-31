// SPDX-License-Identifier: GPL-3.0-or-later
//! Discovery reads metadata only. Search hits are candidates until checked against SQLite;
//! the search itself is the OPAC's ([`crate::opac::search`], deposit.md, stage 5, item 2).
use super::{DepositId, DepositState, DigitalCollectionId, InstanceId, Result};
use std::collections::{BTreeMap, BTreeSet};

/// A published deposit and its public collection memberships.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedDeposit {
    /// Stable public URL identity.
    pub id: DepositId,
    /// Collection identifiers and their display names.
    pub collections: Vec<(DigitalCollectionId, String)>,
    /// The media types of its current public files, distinct, for the format filter.
    pub media_types: Vec<String>,
    /// The media type of its current public primary file, for the "Digital" badge
    /// (docs/specs/repository/deposit.md, stage 5, item 7).
    pub primary_media_type: Option<String>,
}

/// Batch projection shared by the outbox indexer and public discovery.
pub trait DiscoveryReader: Send + Sync {
    /// Only published deposits on currently visible instances, from one snapshot.
    ///
    /// # Errors
    /// The metadata store could not read this batch.
    fn published_deposits(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, PublishedDeposit>>;
    /// The state of every deposit of `instances`, hidden Instances included, for the
    /// staff's filter (docs/specs/repository/deposit.md, stage 5, item 20).
    ///
    /// # Errors
    /// The metadata store could not read this batch.
    fn deposit_states(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, DepositState>>;
    /// Those of `instances` with a subscribed title that somebody can read today
    /// (docs/specs/acquisitions/electronic-resources.md, item 41); none where the store
    /// keeps none.
    ///
    /// # Errors
    /// The metadata store could not read this batch.
    fn read_online(&self, _instances: &[InstanceId]) -> Result<BTreeSet<InstanceId>> {
        Ok(BTreeSet::new())
    }
    /// The names of those of `collections` that exist, for the "Digital collection" facet
    /// (stage 5, item 6).
    ///
    /// # Errors
    /// The metadata store could not read them.
    fn collection_names(
        &self,
        collections: &[DigitalCollectionId],
    ) -> Result<BTreeMap<DigitalCollectionId, String>>;
    /// Every digital collection with its name, by name, which a Showcase block may show
    /// (docs/specs/interface/page-builder.md, item 33); none where the store keeps none.
    ///
    /// # Errors
    /// The metadata store could not read them.
    fn collections(&self) -> Result<Vec<(DigitalCollectionId, String)>> {
        Ok(Vec::new())
    }
}
