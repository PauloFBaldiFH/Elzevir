// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a batch by its number (docs/specs/catalog/record-batches.md, items 34 to 40; ADR
//! 0026, decision 9): each record is a part, which goes back when the property still is as
//! the batch left it.

use elzevir_domain::catalog::BatchId;
use jiff::Timestamp;

use super::preview::LeftRecord;
use super::{RecordBatchCommand, RecordChange, RecordSlice, one_slice, only};
use crate::editing::{CatalogEditor, EditFailed};
use crate::entity_image::EntityImage;
use crate::staff::StaffId;
use crate::undo::{Parts, to_undo};

/// What undoing a batch would do now (item 38).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatchUndoing {
    /// How many records go back.
    pub back: usize,
    /// The ones that stay as they are, and why.
    pub left: Vec<LeftRecord>,
}

/// What undoing a whole batch did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordBatchUndone {
    /// The batch.
    pub batch: BatchId,
    /// How many records went back.
    pub back: usize,
    /// How many stayed as they were.
    pub left: usize,
}

/// What of a record goes back, given what the batch kept of it and what it is `now`; `None`
/// when the property is no longer as the batch left it (item 35). The page and the writer
/// ask the same question.
#[must_use]
pub fn goes_back(
    change: &RecordChange,
    before: &EntityImage,
    after: &EntityImage,
    now: EntityImage,
) -> Option<Parts> {
    to_undo(before, after, &only(change, now))
}

/// Undoes `batch`, slice by slice, each sent after the one before ended (item 34).
///
/// # Errors
/// [`EditFailed`] when there is nothing to undo or a slice is not written; the slices before
/// it stay undone, and asking again goes on from there (item 37).
pub fn undo_all(
    editor: &dyn CatalogEditor,
    actor: StaffId,
    batch: BatchId,
    at: Timestamp,
) -> Result<RecordBatchUndone, EditFailed> {
    let mut done = RecordBatchUndone {
        batch,
        back: 0,
        left: 0,
    };
    loop {
        let slice = one_slice(editor, actor, RecordBatchCommand::Undo { batch, at })?;
        done.back += slice.changed.len();
        done.left += slice.left.len();
        if slice.finished {
            return Ok(done);
        }
    }
}

/// Takes away all that `batch` keeps for its undoing (items 47 and 48), with `write` sending
/// each slice.
///
/// # Errors
/// What `write` fails with; the slices before it stay emptied.
pub fn empty_batch<E>(
    batch: BatchId,
    at: Timestamp,
    mut write: impl FnMut(RecordBatchCommand) -> Result<RecordSlice, E>,
) -> Result<(), E> {
    while !write(RecordBatchCommand::Empty { batch, at })?.finished {}
    Ok(())
}
