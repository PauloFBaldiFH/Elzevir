// SPDX-License-Identifier: GPL-3.0-or-later
//! Resume the same staged catalog at its native transaction boundary.
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, registration};
use elzevir_app::{
    commands::WriteCommand,
    import::{
        independent::{CombinedReview, RegistrationCommand, fingerprint},
        joint_catalog::{Checkpoint, RelationalMapping},
    },
};
use std::path::Path;

pub(super) fn run(
    data: &Path,
    actor: i64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    (mapping, sha, approval): (&RelationalMapping, &str, Option<&str>),
) -> Result<BatchReply, BatchError> {
    let id = batch.summary().id;
    let source = batch
        .sources
        .as_ref()
        .ok_or_else(|| BatchError::Invalid("source set required".into()))?;
    let selection = fingerprint(&(
        "catalog-pages-v1",
        actor,
        &id,
        batch.revision,
        source,
        sha,
        mapping
            .bindings_digest()
            .map_err(|_| BatchError::Invalid("invalid catalog mapping".into()))?,
    ))
    .map_err(|_| BatchError::Invalid("invalid catalog selection".into()))?;
    let db = data.join("elzevir.db");
    let committed =
        elzevir_store::catalog_cursor(&db, actor, &id, &selection).map_err(BatchError::Conflict)?;
    let prepared = batches
        .review_registration_members(batch, |members| {
            mapping.read_page(|| members.open(sha), committed)
        })
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let (page, rows) = prepared.report;
    let checkpoint = Checkpoint {
        batch: id.clone(),
        selection,
        page,
    };
    let (mut review, command) =
        elzevir_store::review_catalog_page(&db, actor, origin, rows, checkpoint)
            .map_err(BatchError::Conflict)?;
    let stamp = command.stamp.clone();
    let operator =
        u64::try_from(actor).map_err(|_| BatchError::Invalid("invalid operator".into()))?;
    let (batches, mut current) = registration::checked_batch(
        data,
        operator,
        &id,
        prepared.revision,
        origin,
        approval,
        &stamp,
    )?;
    if approval.is_some() {
        if page.committed == page.total {
            return Err(BatchError::Conflict("catalog already complete".into()));
        }
        let write = RegistrationCommand {
            origin: origin.clone(),
            patrons: None,
            authorities: None,
            catalog: Some(command),
        };
        registration::submit(
            data,
            live,
            actor,
            WriteCommand::ImportRegistrations(Box::new(write)),
        )?;
        if let Some(progress) = &mut review.page {
            progress.committed = page.end;
        }
    } else {
        current.preview_sha256 = Some(stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
    }
    Ok(BatchReply::Registrations(CombinedReview {
        catalog: Some(review),
        patrons: None,
        authorities: None,
        stamp,
    }))
}
