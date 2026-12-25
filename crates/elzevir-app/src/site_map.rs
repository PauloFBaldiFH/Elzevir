// SPDX-License-Identifier: GPL-3.0-or-later
//! The records a search engine is told of (docs/specs/opac/found-by-search-engines.md,
//! items 14 and 15): the ones everyone sees, in blocks by their number, so that the
//! address of a record's block never changes and no answer grows with the catalogue.

use elzevir_domain::catalog::InstanceId;

use crate::oai::{Datestamp, OaiCatalog, OaiUnavailable};

/// How many record numbers a block covers. The protocol takes 50,000 addresses a file.
pub const BLOCK: i64 = 10_000;

/// The blocks with a record in them, the first being 1.
///
/// # Errors
///
/// When storage fails.
pub fn blocks(catalog: &dyn OaiCatalog) -> Result<Vec<i64>, OaiUnavailable> {
    let mut found = Vec::new();
    let mut from = 1;
    // One question for each block, which goes straight to its first record.
    while let Some(next) = catalog.headers(from, None, None, None, 1)?.first() {
        let block = (next.instance.0 - 1) / BLOCK + 1;
        found.push(block);
        from = block * BLOCK + 1;
    }
    Ok(found)
}

/// The records of `block` that everyone sees, with when each last changed; `None` for a
/// block without records.
///
/// # Errors
///
/// When storage fails.
pub fn block(
    catalog: &dyn OaiCatalog,
    block: i64,
) -> Result<Option<Vec<(InstanceId, Datestamp)>>, OaiUnavailable> {
    let bounds = block
        .checked_mul(BLOCK)
        .filter(|last| *last >= BLOCK)
        .map(|last| (last - BLOCK + 1, last));
    let Some((first, last)) = bounds else {
        return Ok(None);
    };
    let limit = usize::try_from(BLOCK).unwrap_or(usize::MAX);
    let mut headers = catalog.headers(first, None, None, None, limit)?;
    headers.retain(|header| header.instance.0 <= last);
    if headers.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        headers
            .into_iter()
            .filter(|header| !header.deleted)
            .map(|header| (header.instance, header.datestamp))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::num::NonZeroUsize;

    use super::*;
    use crate::catalog::CatalogReadError;
    use crate::covers::CoverId;
    use crate::export::{ExportedDeposit, RecordSource, StoredRecord};
    use crate::oai::{OaiHeader, OaiSet};
    use crate::rdf::HeldItem;

    /// The records by number, each with whether the public does not see it.
    struct Numbers(Vec<(i64, bool)>);

    impl RecordSource for Numbers {
        fn records_after(
            &self,
            _after: Option<InstanceId>,
            _limit: NonZeroUsize,
        ) -> Result<Vec<StoredRecord>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn held_items(&self, _instance: InstanceId) -> Result<Vec<HeldItem>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn cover_ids(&self, _instance: InstanceId) -> Result<Vec<CoverId>, CatalogReadError> {
            Ok(Vec::new())
        }

        fn deposit(
            &self,
            _instance: InstanceId,
        ) -> Result<Option<ExportedDeposit>, CatalogReadError> {
            Ok(None)
        }
    }

    impl OaiCatalog for Numbers {
        fn earliest(&self) -> Result<Option<Datestamp>, OaiUnavailable> {
            Ok(None)
        }

        fn header(&self, _instance: InstanceId) -> Result<Option<OaiHeader>, OaiUnavailable> {
            Ok(None)
        }

        fn headers(
            &self,
            from_id: i64,
            _from: Option<&Datestamp>,
            _until: Option<&Datestamp>,
            _set: Option<&str>,
            limit: usize,
        ) -> Result<Vec<OaiHeader>, OaiUnavailable> {
            let datestamp = Datestamp::parse("2026-12-24T08:00:00Z").unwrap();
            Ok(self
                .0
                .iter()
                .filter(|(id, _)| *id >= from_id)
                .take(limit)
                .map(|(id, deleted)| OaiHeader {
                    instance: InstanceId(*id),
                    datestamp: datestamp.clone(),
                    deleted: *deleted,
                })
                .collect())
        }

        fn sends_items(&self) -> Result<bool, OaiUnavailable> {
            Ok(false)
        }

        fn oai_sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
            Ok(Vec::new())
        }

        fn sets_of(
            &self,
            _instances: &[InstanceId],
        ) -> Result<BTreeMap<InstanceId, Vec<String>>, OaiUnavailable> {
            Ok(BTreeMap::new())
        }
    }

    #[test]
    fn each_record_the_public_sees_is_in_the_block_of_its_number() {
        let catalog = Numbers(vec![
            (1, false),
            (9_999, true),
            (10_000, false),
            (10_001, false),
            (50_001, true),
        ]);
        // The third to the fifth block have no record, and are not looked into.
        assert_eq!(blocks(&catalog).unwrap(), [1, 2, 6]);
        let listed = |number: i64| {
            block(&catalog, number).unwrap().map(|records| {
                (records.into_iter())
                    .map(|(instance, _)| instance.0)
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(listed(1), Some(vec![1, 10_000]));
        assert_eq!(listed(2), Some(vec![10_001]));
        // Its only record is hidden: the block exists and names nothing.
        assert_eq!(listed(6), Some(Vec::new()));
        for none in [3, 0, -1, i64::MIN, i64::MAX, 7] {
            assert_eq!(listed(none), None, "{none}");
        }
        assert_eq!(blocks(&Numbers(Vec::new())).unwrap(), Vec::<i64>::new());
    }
}
