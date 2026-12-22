// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans and holds an Instance block counts (docs/specs/catalog/listing.md, items 45m to
//! 45o).

use std::collections::BTreeMap;

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::record_use::{RecordUse, RecordUseReader};
use elzevir_domain::catalog::InstanceId;
use rusqlite::Connection;

use crate::{ElzevirStore, StoreError};

impl RecordUseReader for ElzevirStore {
    fn use_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, RecordUse>, CatalogReadError> {
        self.readers()
            .read(|c| Ok(read(c, instances)?))
            .map_err(|error: StoreError| CatalogReadError(error.to_string()))
    }
}

/// Reads each record by the indexes on its Items, their loans and its holds, so the cost
/// follows the page and not the size of the library.
fn read(
    connection: &Connection,
    instances: &[InstanceId],
) -> rusqlite::Result<BTreeMap<InstanceId, RecordUse>> {
    let mut count = connection.prepare_cached(
        "SELECT (SELECT count(*) FROM items JOIN loans ON loans.item_id = items.id
                 WHERE items.instance_id = ?1),
                (SELECT count(*) FROM holds WHERE instance_id = ?1)",
    )?;
    let mut found = BTreeMap::new();
    for &instance in instances {
        let used = count.query_row([instance.0], |row| {
            let (loans, holds): (i64, i64) = (row.get(0)?, row.get(1)?);
            Ok(RecordUse {
                loans: usize::try_from(loans).unwrap_or_default(),
                holds: usize::try_from(holds).unwrap_or_default(),
            })
        })?;
        if used != RecordUse::default() {
            found.insert(instance, used);
        }
    }
    Ok(found)
}
