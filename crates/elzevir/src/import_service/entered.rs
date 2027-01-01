// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a prepared batch is already in the catalog: the answer to a second confirmation,
//! and the way out of one that stopped midway (docs/specs/catalog/import.md, items 12 to 14 and 16).

use std::path::Path;

use elzevir_app::import::batches::{
    BatchError, BatchRefusal, BatchReply, BatchState, InterruptedBatch,
};
use elzevir_app::import::past::SameFile;
use elzevir_app::staff::StaffId;
use elzevir_store::StagedImport;

use super::{LiveStore, check_revision, require_catalog_writer, view};
use crate::import_batches::{Batch, Batches};

/// The import that took the records of the staged batch `id`, if one did.
fn staged(
    data_dir: &Path,
    live: LiveStore<'_>,
    id: &str,
) -> Result<Option<StagedImport>, BatchError> {
    match live {
        Some((imports, _)) => imports.store.staged_import(id),
        None => elzevir_store::cli_staged_import(&data_dir.join("elzevir.db"), id),
    }
    .map_err(|error| BatchError::Unavailable(error.to_string()))
}

/// The import that took the same file before and was not undone (item 16).
pub(super) fn same_file(
    data_dir: &Path,
    live: LiveStore<'_>,
    sha256: &str,
) -> Result<Option<SameFile>, BatchError> {
    match live {
        Some((imports, _)) => imports.store.import_of_file(sha256),
        None => elzevir_store::cli_import_of_file(&data_dir.join("elzevir.db"), sha256),
    }
    .map_err(|error| BatchError::Unavailable(error.to_string()))
}

/// Why batch `id` was not opened: when it is not there, because it is in the catalog, under a
/// number.
pub(super) fn gone(
    data_dir: &Path,
    live: LiveStore<'_>,
    id: &str,
    missing: BatchError,
) -> BatchError {
    if !matches!(missing, BatchError::Missing(_)) {
        return missing;
    }
    match staged(data_dir, live, id) {
        Ok(Some(import)) => BatchRefusal::AlreadyIn {
            import: import.batch,
        }
        .into(),
        // Without an answer, what was found out first still holds.
        Ok(None) | Err(_) => missing,
    }
}

/// How far the confirmation of `batch` went, when it stopped midway. `None` for one begun by
/// a version that did not note it.
pub(super) fn interrupted(
    data_dir: &Path,
    live: LiveStore<'_>,
    batch: &Batch,
) -> Result<Option<InterruptedBatch>, BatchError> {
    let (BatchState::Confirming, Some(of)) = (batch.state, batch.sent) else {
        return Ok(None);
    };
    let import = staged(data_dir, live, &batch.id)?.filter(|import| !import.undone);
    Ok(Some(InterruptedBatch {
        entered: import.as_ref().map_or(0, |import| import.entered),
        of,
        import: import
            .filter(|import| import.entered > 0)
            .map(|import| import.batch),
    }))
}

/// Takes a batch whose confirmation stopped midway back to the review. What entered has to be
/// undone first, by its number: writing the whole file again beside it would repeat it.
pub(super) fn reopen(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: &Batches,
    mut batch: Batch,
    revision: u64,
) -> Result<BatchReply, BatchError> {
    check_revision(&batch, revision)?;
    let Some(far) = interrupted(data_dir, live, &batch)? else {
        return Err(BatchError::Conflict(
            "the batch was not interrupted, or began before its progress was noted".into(),
        ));
    };
    if let Some(import) = far.import {
        return Err(BatchRefusal::PartlyIn {
            import,
            entered: far.entered,
        }
        .into());
    }
    if let Some(import) = staged(data_dir, live, &batch.id)?.filter(|import| !import.undone) {
        end_empty(data_dir, operator, live, &import)?;
    }
    batch.sent = None;
    batch.state = BatchState::Review;
    batch.preview_sha256 = None;
    batches.save(&batch).map_err(BatchError::Unavailable)?;
    Ok(view(batches, batch, None))
}

/// Ends an import that entered nothing, so that its number does not stay open.
fn end_empty(
    data_dir: &Path,
    operator: u64,
    live: LiveStore<'_>,
    import: &StagedImport,
) -> Result<(), BatchError> {
    let local;
    let (store, actor) = if let Some((imports, actor)) = live {
        (imports.store.as_ref(), actor)
    } else {
        require_catalog_writer(data_dir, operator)?;
        let actor = i64::try_from(operator)
            .map(StaffId)
            .map_err(|_| BatchError::Missing("invalid operator".into()))?;
        local = crate::open_store(data_dir).map_err(BatchError::Unavailable)?;
        (&local.store, actor)
    };
    store
        .numbered(Some(actor), import.batch)
        .close(0, jiff::Timestamp::now())
        .map(|_| ())
        .map_err(BatchError::Unavailable)
}
