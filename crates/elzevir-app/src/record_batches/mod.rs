// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once, by a numbered batch
//! (docs/specs/catalog/record-batches.md; evolution roadmap item W3-05; ADR 0026, decisions 9
//! to 11).

mod change;
mod kept;
mod preview;
mod property;
#[cfg(test)]
mod tests;
mod typed;

use std::collections::BTreeSet;

use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::EntityRef;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::catalog::{CatalogOutput, CatalogRefusal};
use crate::editing::{CatalogEditor, Edit, EditFailed};
use crate::staff::StaffId;

pub use change::{Action, ChangeRefusal, Decision, MAX_TEXT, Obstacle, RecordChange};
pub use kept::only;
pub use preview::{
    LeftRecord, PREVIEW_ROWS, Preview, PreviewFailed, PreviewRow, ReadBlock, RecordBatchReader,
    RecordBatchView, TooMany, blocks_of, preview,
};
pub use property::{
    BatchProperty, BlockChanges, NotOffered, PropertyValue, ValueKind, offered, values,
};
pub use typed::{form_change, of_instance, of_work};

/// Most records of one batch (item 4).
pub const MAX_RECORDS: usize = 5_000;

/// Most records of one slice, which is one transaction of the writer (item 3).
pub const SLICE: usize = 50;

/// A record as it was read (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenRecord {
    /// The number of the Work or the Instance.
    pub id: i64,
    /// Its version when it was read.
    pub row_version: i64,
}

/// A write of a batch of records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordBatchCommand {
    /// Opens a batch in the register, which gives its number: every slice names it, so the
    /// audit log does too.
    Open {
        /// How many records the whole batch is for.
        asked: u32,
        /// The change.
        change: RecordChange,
        /// When.
        at: Timestamp,
    },
    /// One slice of the change (item 3).
    Change {
        /// The batch.
        batch: BatchId,
        /// The records of this slice, at most [`SLICE`], each once.
        records: Vec<SeenRecord>,
        /// Whether it is the last slice.
        last: bool,
        /// When.
        at: Timestamp,
    },
}

impl RecordBatchCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "catalog.open_batch",
            Self::Change { .. } => "catalog.change_batch",
        }
    }

    /// The batch a slice names; none for the opening.
    #[must_use]
    pub const fn batch(&self) -> Option<BatchId> {
        match self {
            Self::Open { .. } => None,
            Self::Change { batch, .. } => Some(*batch),
        }
    }
}

/// What one slice did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSlice {
    /// The batch.
    pub batch: BatchId,
    /// The records it changed.
    pub changed: Vec<EntityRef>,
    /// The records it left as they were, and why.
    pub left: Vec<(EntityRef, Obstacle)>,
    /// How many already were as the change would leave them.
    pub right: usize,
    /// Whether the batch has ended.
    pub finished: bool,
}

/// Why a command of a batch was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecordBatchRefusal {
    /// No record, or more than one batch or one slice takes (items 3 and 4).
    #[error("{asked} records, and between 1 and {max} are taken")]
    Size {
        /// How many were given.
        asked: usize,
        /// The most taken.
        max: usize,
    },
    /// The change cannot be made in any record (item 17).
    #[error(transparent)]
    Change(#[from] ChangeRefusal),
    /// A slice names a record twice.
    #[error("record {0} is twice in the slice")]
    Repeated(i64),
    /// No batch of records has this number.
    #[error("there is no batch of records {}", .0.0)]
    Unknown(BatchId),
    /// The batch has ended.
    #[error("batch {} has ended", .0.0)]
    Ended(BatchId),
}

/// What a whole batch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordBatchDone {
    /// Its number.
    pub batch: BatchId,
    /// How many records it changed.
    pub changed: usize,
    /// How many already were as the change would leave them.
    pub right: usize,
    /// The records left as they were, and why.
    pub left: Vec<(EntityRef, Obstacle)>,
}

/// Changes `records`, slice by slice, each sent after the one before ended, so that the desk
/// waits for a slice and not for the batch (item 3). A record given twice counts once, as it
/// was first read.
///
/// # Errors
/// [`EditFailed`] when the batch is refused or a slice is not written; the slices before it
/// stay, under the same batch (item 5).
pub fn change_all(
    editor: &dyn CatalogEditor,
    actor: StaffId,
    records: &[SeenRecord],
    change: RecordChange,
    at: Timestamp,
) -> Result<RecordBatchDone, EditFailed> {
    let mut seen = BTreeSet::new();
    let records: Vec<SeenRecord> = records
        .iter()
        .filter(|record| seen.insert(record.id))
        .copied()
        .collect();
    let opening = RecordBatchCommand::Open {
        asked: u32::try_from(records.len()).unwrap_or(u32::MAX),
        change,
        at,
    };
    let mut done = RecordBatchDone {
        batch: one_slice(editor, actor, opening)?.batch,
        changed: 0,
        right: 0,
        left: Vec::new(),
    };
    let slices = records.len().div_ceil(SLICE);
    for (slice, number) in records.chunks(SLICE).zip(1..) {
        let command = RecordBatchCommand::Change {
            batch: done.batch,
            records: slice.to_vec(),
            last: number == slices,
            at,
        };
        let slice = one_slice(editor, actor, command)?;
        done.changed += slice.changed.len();
        done.right += slice.right;
        done.left.extend(slice.left);
    }
    Ok(done)
}

fn one_slice(
    editor: &dyn CatalogEditor,
    actor: StaffId,
    command: RecordBatchCommand,
) -> Result<RecordSlice, EditFailed> {
    match editor.apply(actor, Edit::Batch(Box::new(command)))? {
        CatalogOutput::Batch(slice) => Ok(slice),
        _ => Err(EditFailed::Unavailable(
            "the writer answered a batch with another result".to_owned(),
        )),
    }
}

impl From<RecordBatchRefusal> for CatalogRefusal {
    fn from(refusal: RecordBatchRefusal) -> Self {
        Self::Batch(refusal)
    }
}
