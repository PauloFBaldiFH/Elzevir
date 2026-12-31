// SPDX-License-Identifier: GPL-3.0-or-later
//! What the records' index says of itself (docs/specs/operations/system-health.md, items 8
//! and 9).

use elzevir_app::search::{SearchError, SearchIndex, SearchQuery, SearchScope};
use elzevir_app::system_health::IndexedDocuments;
use elzevir_domain::catalog::InstanceId;

use crate::TantivyIndex;

impl IndexedDocuments for TantivyIndex {
    fn last_change(&self) -> Result<i64, SearchError> {
        self.cursor()
    }

    fn documents(&self) -> Result<u64, SearchError> {
        // An Instance may have more than one document: one for the staff, one for the public.
        let every = SearchQuery::words("");
        let found = self.search(&every, SearchScope::Staff, 0, 0)?;
        u64::try_from(found.total).map_err(|error| SearchError(error.to_string()))
    }

    fn unread(&self) -> Vec<InstanceId> {
        SearchIndex::unread(self)
    }
}
