// SPDX-License-Identifier: GPL-3.0-or-later
//! The bin of the catalog (docs/specs/catalog/record-bin.md): what a deletion keeps, that
//! nothing is left out in silence, and what restoring gives back or lists as no longer
//! fitting. Fictional records and people only.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod authority_records_merge;
mod authority_unmerge;
mod batches;
mod block;
mod deletion;
mod described;
mod duplicates;
mod fits;
mod library;
mod linking;
mod merge;
mod merge_holds;
mod merge_preview;
mod merge_refusals;
mod merge_titles;
mod merge_whole;
mod migration;
mod purge;
mod quality;
mod refusals;
mod undo;
mod undo_items;
mod undo_names;
mod whole;
mod work_moves;
