// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's card batches for the switch: the `Patroncards` rows of `creator_batches` grouped
//! by batch (docs/specs/circulation/patron-cards.md, item 47).
//!
//! The rows are grouped as the label batches' are (labels.md, item 67); here each entry is
//! the `borrower_number` of a patron. The writer finds the patrons the switch brought,
//! gives the batch Koha's number when no card batch has it and counts what it could not
//! find. `branch_code` is not read.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::KohaPlan;
use super::dump::{Row, Table};
use super::label_batches::grouped;
use crate::card_batches::CardBatchId;

/// A Koha card batch, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCardBatch {
    /// `batch_id`, Koha's number.
    pub koha_id: u64,
    /// The description of the batch's last row in `label_id` order, cut to
    /// [`crate::label_batches::MAX_DESCRIPTION`] characters.
    pub description: Option<String>,
    /// The earliest `timestamp` of the batch's rows, in seconds since the epoch.
    pub created_at: Option<i64>,
    /// The latest `timestamp` of the batch's rows.
    pub changed_at: Option<i64>,
    /// The `borrower_number` of each entry, in `label_id` order; one may come more than
    /// once.
    pub patrons: Vec<u64>,
    /// The entries with no `borrower_number`, left out.
    pub numberless: usize,
}

/// What the switch did with one Koha card batch (item 47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KohaCardBatchOutcome {
    /// Brought as a new card batch with this number.
    Added(CardBatchId),
    /// Brought by an earlier switch and changed in Koha since: updated in place.
    Updated(CardBatchId),
    /// Brought by an earlier switch and still as Koha has it.
    Unchanged(CardBatchId),
    /// No entry left: not brought.
    Empty,
}

/// One Koha card batch as the switch wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCardBatchWritten {
    /// `batch_id`, Koha's number.
    pub koha_id: u64,
    /// What became of it.
    pub outcome: KohaCardBatchOutcome,
    /// The entries the batch holds after the switch; none when it was not brought.
    pub entries: usize,
    /// Entries left out: no `borrower_number`, or a patron that did not arrive.
    pub left_out: usize,
    /// Entries past the 1,000 a card batch holds, left out.
    pub cut: usize,
}

impl KohaCardBatchWritten {
    /// The batch's number when it is not Koha's (item 47).
    #[must_use]
    pub fn renumbered(&self) -> Option<CardBatchId> {
        match self.outcome {
            KohaCardBatchOutcome::Added(number)
            | KohaCardBatchOutcome::Updated(number)
            | KohaCardBatchOutcome::Unchanged(number) => {
                (u64::try_from(number.0).ok() != Some(self.koha_id)).then_some(number)
            }
            KohaCardBatchOutcome::Empty => None,
        }
    }
}

/// What reading the card rows of `creator_batches` found (item 47).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardBatchesRead {
    /// The card batches read.
    pub batches: usize,
    /// The rows of those batches.
    pub entries: usize,
    /// Rows with no `borrower_number`, left out.
    pub numberless: usize,
    /// Descriptions cut to [`crate::label_batches::MAX_DESCRIPTION`] characters.
    pub descriptions_cut: usize,
    /// Rows with no `label_id` or `batch_id`, left out.
    pub rows_left: usize,
}

/// Reads the `Patroncards` rows of `creator_batches` into the plan, by Koha number.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let (grouped, counts) = grouped(tables, "Patroncards", "borrower_number");
    let batches: Vec<KohaCardBatch> = grouped
        .into_iter()
        .map(|batch| KohaCardBatch {
            koha_id: batch.koha_id,
            description: batch.description,
            created_at: batch.created_at,
            changed_at: batch.changed_at,
            patrons: batch.numbers,
            numberless: batch.numberless,
        })
        .collect();
    plan.card_batches_read = CardBatchesRead {
        batches: batches.len(),
        entries: counts.entries,
        numberless: batches.iter().map(|batch| batch.numberless).sum(),
        descriptions_cut: counts.descriptions_cut,
        rows_left: counts.rows_left,
    };
    plan.card_batches = batches;
}

#[cfg(test)]
mod tests;
