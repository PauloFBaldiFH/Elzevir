// SPDX-License-Identifier: GPL-3.0-or-later
//! The records of a staged MARC batch, read for ordering (docs/specs/acquisitions/orders.md,
//! item 15): each record mapped as the import maps it, without its Items, beside its
//! fields in UTF-8, which the library's `[acquisitions.marc_order]` reads.

use std::io::BufRead;

use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Record, RecordRef};

use super::preview::{PreviewError, scan};
use super::{ImportOptions, RecordFailure, decode_evidence, prepare};
use crate::catalog::{NewRecord, RecordItems};
use crate::matching::{Matching, OnMatch, OnNoMatch};

/// One record of the batch, read for ordering.
#[derive(Debug)]
pub struct OrderSource {
    /// Its zero-based position in the batch.
    pub index: u64,
    /// The record, or why the import could not read it.
    pub read: Result<OrderRecord, RecordFailure>,
}

/// A record the import read.
#[derive(Debug)]
pub struct OrderRecord {
    /// The record as the import maps it, without Items: a line makes its own (item 18).
    pub record: Box<NewRecord>,
    /// Its fields, in UTF-8, for the library's mapping.
    pub marc: Record,
}

/// What a record's line is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderTarget {
    /// The stored record the batch's rule found.
    Stored(InstanceId),
    /// A record created with the line.
    New,
    /// Nothing: the batch's rule found no record and stores none then.
    Skipped,
}

impl OrderTarget {
    /// The batch's matching decides, as importing it would; a stored record that the
    /// import would replace is kept as it is.
    ///
    /// Koha: `Koha::MarcOrder::add_biblio_from_import_record`, which takes the chosen
    /// match and otherwise adds the record.
    #[must_use]
    pub const fn of(matching: Option<&Matching>, found: Option<InstanceId>) -> Self {
        match (matching, found) {
            (None, _) => Self::New,
            (Some(matching), Some(found)) => match matching.on_match {
                OnMatch::Ignore | OnMatch::Replace => Self::Stored(found),
                OnMatch::CreateNew => Self::New,
            },
            (Some(matching), None) => match matching.on_no_match {
                OnNoMatch::CreateNew => Self::New,
                OnNoMatch::Ignore => Self::Skipped,
            },
        }
    }
}

/// Reads the records of `input` that `wanted` asks for, by zero-based position, and
/// counts every record read.
///
/// # Errors
/// [`PreviewError`] when the input cannot be read as MARC.
pub fn order_sources(
    input: impl BufRead,
    options: &ImportOptions,
    wanted: impl Fn(u64) -> bool,
) -> Result<(u64, Vec<OrderSource>), PreviewError> {
    let mut read = 0;
    let mut sources = Vec::new();
    scan(input, options.limits, |raw| {
        read += 1;
        let source = match raw {
            Err(failed) => OrderSource {
                index: failed.index,
                read: Err(failed.failure),
            },
            Ok(raw) if wanted(raw.index) => {
                let index = raw.index;
                let marc = utf8_fields(&raw.bytes, options);
                let (_, mapped) = prepare(raw, options);
                let read = mapped.and_then(|(mut record, _)| {
                    record.items = RecordItems::default();
                    Ok(OrderRecord {
                        record: Box::new(record),
                        marc: marc?,
                    })
                });
                OrderSource { index, read }
            }
            Ok(_) => return Ok(()),
        };
        if wanted(source.index) {
            sources.push(source);
        }
        Ok(())
    })?;
    Ok((read, sources))
}

/// The record's fields decoded to UTF-8, MARC21 or UNIMARC, as the import decodes them.
fn utf8_fields(bytes: &[u8], options: &ImportOptions) -> Result<Record, RecordFailure> {
    let parsed = RecordRef::parse(bytes, &options.limits).map_err(RecordFailure::Unreadable)?;
    let mut record = Record::from_ref(&parsed);
    decode_evidence(&mut record)?;
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::ItemAction;
    use elzevir_domain::catalog::MatchRule;

    const FILE: &[u8] = include_bytes!("../../tests/data/koha-staff-bibs-1-200.mrc");

    #[test]
    fn the_wanted_records_come_mapped_without_items_and_with_their_fields() {
        let options = ImportOptions::default();
        let (read, sources) = order_sources(FILE, &options, |index| index == 1).unwrap();
        assert!(read > 2);
        let [source] = sources.as_slice() else {
            panic!("one record wanted");
        };
        assert_eq!(source.index, 1);
        let record = source.read.as_ref().unwrap();
        assert_eq!(record.record.items, RecordItems::default());
        assert!(!record.record.work_title.is_empty());
        assert!(
            record
                .marc
                .fields
                .iter()
                .any(|field| field.tag().as_bytes() == b"245")
        );
    }

    #[test]
    fn the_batch_s_matching_says_which_record_a_line_is_for() {
        let found = Some(InstanceId(7));
        let mut matching = Matching::new(MatchRule::Isbn);
        assert_eq!(OrderTarget::of(None, found), OrderTarget::New);
        assert_eq!(
            OrderTarget::of(Some(&matching), found),
            OrderTarget::Stored(InstanceId(7))
        );
        assert_eq!(OrderTarget::of(Some(&matching), None), OrderTarget::New);
        matching.on_match = OnMatch::Replace;
        matching.items = ItemAction::Ignore;
        assert_eq!(
            OrderTarget::of(Some(&matching), found),
            OrderTarget::Stored(InstanceId(7))
        );
        matching.on_match = OnMatch::CreateNew;
        assert_eq!(OrderTarget::of(Some(&matching), found), OrderTarget::New);
        matching.on_no_match = OnNoMatch::Ignore;
        assert_eq!(OrderTarget::of(Some(&matching), None), OrderTarget::Skipped);
    }
}
