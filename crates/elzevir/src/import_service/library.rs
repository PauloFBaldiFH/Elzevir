// SPDX-License-Identifier: GPL-3.0-or-later
//! Every operator's staged batches, for staff with the source inventory permission, and
//! their audited removal (import-recipe.md, step 4m, point 10).

use std::path::Path;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, BatchState as State, LibraryBatch,
};
use elzevir_app::staff::StaffId;

use super::{LiveStore, WebImports, check_revision, close};
use crate::import_batches::Batches;

/// Runs [`BatchCommand::Library`] or [`BatchCommand::LibraryCancel`]. Only Staff runs
/// them: the command line has no session whose permissions the writer can check.
pub(super) fn run(
    data_dir: &Path,
    live: LiveStore<'_>,
    command: BatchCommand,
) -> Result<BatchReply, BatchError> {
    let Some((imports, actor)) = live else {
        return Err(BatchError::Missing("inaccessible batch".into()));
    };
    let batches = Batches::open_all(data_dir).map_err(BatchError::Unavailable)?;
    match (command, batches) {
        (BatchCommand::Library, None) => Ok(BatchReply::Library(Vec::new())),
        (BatchCommand::Library, Some(mut batches)) => {
            batches.show_removal(imports.retention);
            list(imports, &batches)
        }
        (BatchCommand::LibraryCancel(id, revision), Some(batches)) => {
            cancel(imports, actor, &batches, &id, revision)
        }
        _ => Err(BatchError::Missing("inaccessible batch".into())),
    }
}

fn list(imports: &WebImports, batches: &Batches) -> Result<BatchReply, BatchError> {
    let logins = imports
        .store
        .staff_logins()
        .map_err(|error| BatchError::Unavailable(error.to_string()))?;
    let mut rows: Vec<_> = batches
        .library()
        .map_err(BatchError::Unavailable)?
        .into_iter()
        .map(|(batch, bytes, activity)| {
            // Operators are staff ids, which fit in an `i64`; an impossible one shows no login.
            let owner = batch.owner().unwrap_or(StaffId(0));
            LibraryBatch {
                login: logins.get(&owner.0).cloned(),
                batch: batches.summary(&batch),
                owner,
                bytes,
                activity,
            }
        })
        .collect();
    super::tell_unfinished(
        Some((imports, StaffId(0))),
        rows.iter_mut().map(|row: &mut LibraryBatch| &mut row.batch),
    )?;
    Ok(BatchReply::Library(rows))
}

fn cancel(
    imports: &WebImports,
    actor: StaffId,
    batches: &Batches,
    id: &str,
    revision: u64,
) -> Result<BatchReply, BatchError> {
    let (mut batch, bytes) = batches
        .any(id)
        .map_err(|_| BatchError::Missing("inaccessible batch".into()))?;
    check_revision(&batch, revision)?;
    if batch.state == State::Confirming {
        return Err(BatchError::Conflict(
            "interrupted confirmation: only its operator can acknowledge it".into(),
        ));
    }
    let cancellation = batch
        .cancellation(bytes)
        .ok_or_else(|| BatchError::Missing("inaccessible batch".into()))?;
    batches
        .stop_source_review(&batch)
        .map_err(BatchError::Unavailable)?;
    // The audit entry is written first, so no batch leaves without one; if removing the
    // files then fails, the batch stays listed and can be removed again.
    let audited = imports
        .store
        .submit_as(
            actor.0,
            WriteCommand::CancelImportBatch(Box::new(cancellation)),
        )
        .map_err(|_| BatchError::Unavailable("writer unavailable".into()))?
        .wait();
    if !matches!(audited, Ok(WriteOutput::ImportBatchCancelled)) {
        return Err(BatchError::Missing("inaccessible batch".into()));
    }
    close(&mut batch);
    batches
        .save(&batch)
        .and_then(|()| batches.clean(&batch))
        .map_err(BatchError::Unavailable)?;
    Ok(BatchReply::Cancelled)
}
