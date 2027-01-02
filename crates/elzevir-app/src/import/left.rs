// SPDX-License-Identifier: GPL-3.0-or-later
//! How many records of an import left something only in their source record
//! (docs/specs/catalog/marc-coverage.md, items 5 to 12): counts by field, and never a title,
//! a name or a value.

use std::collections::BTreeMap;

use elzevir_data::marc_coverage::Coverage;
use elzevir_marc::Record;

use crate::catalog::RecordItems;
use crate::marc_mapping::{Codes, KohaPrices, LeftPart, RecordLeft, left_in_source};

/// How many Items with a price that was not read are named; the count has them all.
pub const PRICES_NAMED: usize = 100;

/// What one record left in its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SourceLeft {
    /// The record is MARC21.
    Marc {
        /// Its fields and prices.
        left: RecordLeft,
        /// Its Items without a call number.
        unnumbered: u64,
    },
    /// The record is UNIMARC, whose fields the register does not have.
    Unmeasured,
}

impl SourceLeft {
    /// What a record leaves, with Koha's way of keeping prices when the library chose it;
    /// `None` counts the record as not measured.
    pub(super) fn of(read: Option<(&Record, Option<KohaPrices>)>, items: &RecordItems) -> Self {
        read.map_or(Self::Unmeasured, |(record, prices)| {
            let mut left = left_in_source(record);
            if prices.is_some() {
                left.prices = KohaPrices::dropped(record);
            }
            let without = items
                .marc()
                .iter()
                .filter(|item| item.call_number.is_none());
            Self::Marc {
                left,
                unnumbered: u64::try_from(without.count()).unwrap_or(u64::MAX),
            }
        })
    }
}

/// An Item with a price that was not read, by its place in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct UnreadPrice {
    /// Position of the record in the file (0-based).
    pub record: u64,
    /// Position of the Item in the record (0-based).
    pub item: usize,
}

/// What happens to a field, the subfields that stayed, and how many records have it.
type Count = (Option<Coverage>, Codes, u64);

/// What an import left only in the source records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftInSource {
    fields: BTreeMap<([u8; 3], LeftPart), Count>,
    prices: u64,
    named: Vec<UnreadPrice>,
    unnumbered: u64,
    measured: u64,
    unmeasured: u64,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftLine {
    /// The three digits.
    pub tag: String,
    /// What happens to the field; none for a local field and for one of an old version.
    pub coverage: Option<Coverage>,
    /// Which part stayed.
    pub part: LeftPart,
    /// The subfields, for [`LeftPart::Subfields`].
    pub codes: Vec<char>,
    /// How many records have it.
    pub records: u64,
}

impl LeftInSource {
    /// Counts the fields of one record, once for each field and part.
    pub(super) fn add_fields(&mut self, left: &SourceLeft) {
        let SourceLeft::Marc { left, .. } = left else {
            self.unmeasured = self.unmeasured.saturating_add(1);
            return;
        };
        self.measured = self.measured.saturating_add(1);
        for field in &left.fields {
            let (_, codes, records) = self.fields.entry((field.tag, field.part)).or_insert((
                field.coverage,
                Codes::default(),
                0,
            ));
            *codes = codes.with(field.codes);
            *records = records.saturating_add(1);
        }
    }

    /// Counts the Items of record `index` with a price that was not read, and those without
    /// a call number.
    pub(super) fn add_prices(&mut self, index: u64, left: &SourceLeft) {
        let SourceLeft::Marc { left, unnumbered } = left else {
            return;
        };
        self.unnumbered = self.unnumbered.saturating_add(*unnumbered);
        for item in &left.prices {
            self.prices = self.prices.saturating_add(1);
            if self.named.len() < PRICES_NAMED {
                self.named.push(UnreadPrice {
                    record: index,
                    item: *item,
                });
            }
        }
    }

    /// Names the records by another position, as when some were left out of the file.
    pub fn relocate(&mut self, position: impl Fn(u64) -> u64) {
        for price in &mut self.named {
            price.record = position(price.record);
        }
    }

    /// Whether everything was read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.prices == 0 && self.unmeasured == 0
    }

    /// The lines, by tag.
    #[must_use]
    pub fn lines(&self) -> Vec<LeftLine> {
        self.fields
            .iter()
            .map(|((tag, part), (coverage, codes, records))| LeftLine {
                tag: String::from_utf8_lossy(tag).into_owned(),
                coverage: *coverage,
                part: *part,
                codes: codes.iter().collect(),
                records: *records,
            })
            .collect()
    }

    /// How many Items have a price that was not read.
    #[must_use]
    pub const fn prices(&self) -> u64 {
        self.prices
    }

    /// How many Items stay without a call number: neither they nor their record have one,
    /// nor the classification the library chose.
    #[must_use]
    pub const fn unnumbered(&self) -> u64 {
        self.unnumbered
    }

    /// The first [`PRICES_NAMED`] of them, in file order.
    #[must_use]
    pub fn named_prices(&self) -> &[UnreadPrice] {
        &self.named
    }

    /// How many MARC21 records were measured; with none and no UNIMARC, as in a spreadsheet,
    /// there is nothing to say.
    #[must_use]
    pub const fn measured(&self) -> u64 {
        self.measured
    }

    /// How many records are UNIMARC, whose fields are not measured.
    #[must_use]
    pub const fn unmeasured(&self) -> u64 {
        self.unmeasured
    }
}
