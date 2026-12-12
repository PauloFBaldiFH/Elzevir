// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label batches for the switch: the `Labels` rows of `creator_batches` grouped by
//! batch (docs/specs/catalog/labels.md, items 67 to 69).
//!
//! Here each batch gets its entries in `label_id` order, the description Koha's batch
//! screen shows and its first and last moments; the writer finds the Items the switch
//! brought, gives the batch Koha's number when no batch has it and counts what it could
//! not find. `branch_code` is not read (item 58).

use std::collections::BTreeMap;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};
use crate::label_batches::{LabelBatchId, MAX_DESCRIPTION};

/// A Koha label batch, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLabelBatch {
    /// `batch_id`, Koha's number.
    pub koha_id: u64,
    /// The description of the batch's last row in `label_id` order, cut to
    /// [`MAX_DESCRIPTION`] characters (Koha: `C4::Creators::Batch::retrieve` keeps the last).
    pub description: Option<String>,
    /// The earliest `timestamp` of the batch's rows, in seconds since the epoch.
    pub created_at: Option<i64>,
    /// The latest `timestamp` of the batch's rows.
    pub changed_at: Option<i64>,
    /// The `item_number` of each entry, in `label_id` order; one may come more than once.
    pub items: Vec<u64>,
    /// The entries with no `item_number`, left out (item 68).
    pub numberless: usize,
}

/// What the switch did with one Koha batch (items 67 and 68).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaBatchOutcome {
    /// Brought as a new batch with this number.
    Added(LabelBatchId),
    /// Brought by an earlier switch and changed in Koha since: updated in place.
    Updated(LabelBatchId),
    /// Brought by an earlier switch and still as Koha has it.
    Unchanged(LabelBatchId),
    /// No entry left: not brought.
    Empty,
}

/// One Koha batch as the switch wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaBatchWritten {
    /// `batch_id`, Koha's number.
    pub koha_id: u64,
    /// What became of it.
    pub outcome: KohaBatchOutcome,
    /// The entries the batch holds after the switch; none when it was not brought.
    pub entries: usize,
    /// Entries left out: no `item_number`, or an Item that did not arrive.
    pub left_out: usize,
    /// Entries past the 5,000 a batch holds, left out.
    pub cut: usize,
}

impl KohaBatchWritten {
    /// The batch's number when it is not Koha's (item 67).
    #[must_use]
    pub fn renumbered(&self) -> Option<LabelBatchId> {
        match self.outcome {
            KohaBatchOutcome::Added(number)
            | KohaBatchOutcome::Updated(number)
            | KohaBatchOutcome::Unchanged(number) => {
                (u64::try_from(number.0).ok() != Some(self.koha_id)).then_some(number)
            }
            KohaBatchOutcome::Empty => None,
        }
    }
}

/// What reading `creator_batches` found (items 67 to 69).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelBatchesRead {
    /// The label batches read.
    pub batches: usize,
    /// The rows of those batches.
    pub entries: usize,
    /// Rows with no `item_number`, left out.
    pub numberless: usize,
    /// Descriptions cut to [`MAX_DESCRIPTION`] characters.
    pub descriptions_cut: usize,
    /// Rows with no `label_id` or `batch_id`, left out.
    pub rows_left: usize,
    /// The rows of card batches (`creator` `Patroncards`), part e's, only counted.
    pub card_rows: usize,
}

/// A `timestamp` column, which the dump writes in UTC.
fn utc(value: Option<String>) -> Option<i64> {
    let at: DateTime = value?.parse().ok()?;
    Some(at.to_zoned(TimeZone::UTC).ok()?.timestamp().as_second())
}

/// The description fitted to the batch rules; cut ones are counted.
fn fitted(description: Option<String>, read: &mut LabelBatchesRead) -> Option<String> {
    let description = description?;
    if description.chars().count() > MAX_DESCRIPTION {
        read.descriptions_cut += 1;
        let cut: String = description.chars().take(MAX_DESCRIPTION).collect();
        return Some(cut.trim_end().to_owned());
    }
    Some(description)
}

/// Reads the `Labels` rows of `creator_batches` into the plan, by Koha number.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::LabelBatches)
        .map_or(&[][..], Vec::as_slice);
    let mut read = LabelBatchesRead::default();
    let mut ordered: Vec<(u64, u64, &Row)> = Vec::with_capacity(rows.len());
    for row in rows {
        // Koha's column defaults to `Labels`.
        if text(row, "creator").is_some_and(|creator| creator != "Labels") {
            read.card_rows += 1;
            continue;
        }
        let label = number(text(row, "label_id").as_deref());
        let batch = number(text(row, "batch_id").as_deref());
        match (label, batch) {
            (Some(label), Some(batch)) => ordered.push((batch, label, row)),
            _ => read.rows_left += 1,
        }
    }
    ordered.sort_by_key(|(batch, label, _)| (*batch, *label));
    let mut batches: Vec<KohaLabelBatch> = Vec::new();
    let mut last_description = None;
    for (koha_id, _, row) in ordered {
        if batches.last().is_none_or(|batch| batch.koha_id != koha_id) {
            if let Some(batch) = batches.last_mut() {
                batch.description = fitted(last_description.take(), &mut read);
            }
            batches.push(KohaLabelBatch {
                koha_id,
                description: None,
                created_at: None,
                changed_at: None,
                items: Vec::new(),
                numberless: 0,
            });
        }
        let Some(batch) = batches.last_mut() else {
            continue;
        };
        read.entries += 1;
        last_description = text(row, "description");
        if let Some(at) = utc(text(row, "timestamp")) {
            batch.created_at = Some(batch.created_at.map_or(at, |first| first.min(at)));
            batch.changed_at = Some(batch.changed_at.map_or(at, |last| last.max(at)));
        }
        match number(text(row, "item_number").as_deref()) {
            Some(item) => batch.items.push(item),
            None => batch.numberless += 1,
        }
    }
    if let Some(batch) = batches.last_mut() {
        batch.description = fitted(last_description, &mut read);
    }
    read.batches = batches.len();
    read.numberless = batches.iter().map(|batch| batch.numberless).sum();
    plan.label_batches = batches;
    plan.label_batches_read = read;
}

#[cfg(test)]
mod tests;
