// SPDX-License-Identifier: GPL-3.0-or-later
//! What Circulation holds of the records a page shows, in numbers only
//! (docs/specs/catalog/listing.md, items 45m to 45o). Nothing about a patron crosses this
//! port: neither who, nor since when, nor until when.

use std::collections::BTreeMap;

use elzevir_domain::catalog::InstanceId;

use crate::catalog::CatalogReadError;

/// How much Circulation holds of an Instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordUse {
    /// Its Items on loan.
    pub loans: usize,
    /// The holds on it, those waiting at the desk included.
    pub holds: usize,
}

/// Port: counts what Circulation holds of records. The store implements it.
pub trait RecordUseReader: Send + Sync {
    /// The use of each of `instances` that has any.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn use_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, RecordUse>, CatalogReadError>;
}
