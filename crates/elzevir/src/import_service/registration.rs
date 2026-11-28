// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron preparation against verified staging bytes and the current catalog.
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, check_revision};
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::patron::{self, Command, Plan},
};
use std::path::Path;

pub(super) fn run(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    plan: &Plan,
    approval: Option<&str>,
) -> Result<BatchReply, BatchError> {
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Missing("invalid operator".into()))?;
    let prepared = batches
        .review_member(batch, &plan.source_sha256, |_, input| {
            patron::prepare(input, plan)
        })
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let rows = prepared.report;
    let mut review = match live {
        Some((store, _)) => store
            .readers()
            .review_patrons(actor, origin, &plan.agency, &rows),
        None => elzevir_store::review_patrons(
            &data.join("elzevir.db"),
            actor,
            origin,
            &plan.agency,
            &rows,
        ),
    }
    .map_err(BatchError::Conflict)?;
    let observed = review.stamp.clone();
    review.stamp = patron::fingerprint(&(
        1,
        &prepared.batch,
        prepared.revision,
        &prepared.manifest_sha256,
        plan,
        &observed,
    ))
    .map_err(|_| BatchError::Invalid("invalid registration plan".into()))?;
    let batches = Batches::open(data, operator, false).map_err(BatchError::Unavailable)?;
    let mut current = batches.load(&prepared.batch).map_err(BatchError::Missing)?;
    check_revision(&current, prepared.revision)?;
    if current.state != super::State::Review
        || current.sources.as_ref().map(|s| &s.origin) != Some(origin)
    {
        return Err(BatchError::Conflict("source changed during review".into()));
    }
    if let Some(approval) = approval {
        if approval != review.stamp || current.preview_sha256.as_deref() != Some(approval) {
            return Err(BatchError::Conflict("registration review changed".into()));
        }
        let local;
        let store = if let Some((store, _)) = live {
            store
        } else {
            local = crate::open_store(data).map_err(BatchError::Unavailable)?;
            &local.store
        };
        let command = Command {
            origin: origin.clone(),
            agency: plan.agency.clone(),
            rows,
            stamp: observed,
        };
        let result = store
            .submit_as(actor, WriteCommand::ImportPatrons(Box::new(command)))
            .map_err(|_| BatchError::Unavailable("registration writer unavailable".into()))?
            .wait();
        if !matches!(result, Ok(WriteOutput::PatronsImported(_))) {
            return Err(BatchError::Conflict(
                "registration requires a new review".into(),
            ));
        }
    } else {
        current.preview_sha256 = Some(review.stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
    }
    Ok(BatchReply::Registration(review))
}
