// SPDX-License-Identifier: GPL-3.0-or-later
//! Opt-in circulation import from verified, operator-owned staging.
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, registration};
use elzevir_app::{
    commands::WriteCommand,
    import::{
        independent::fingerprint,
        movements::{self, Command, Plan},
    },
};
use std::path::Path;

pub(super) fn run(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    selection: (Plan, Option<&str>),
) -> Result<BatchReply, BatchError> {
    let (plan, approval) = selection;
    if batch.class.is_some() {
        return Err(BatchError::Missing("mixed source set required".into()));
    }
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Missing("invalid operator".into()))?;
    let digest = plan.source_sha256.clone();
    let source = batches
        .review_member(batch, &digest, |_, r| movements::prepare(r, plan))
        .map_err(BatchError::Invalid)?;
    let (zone, history_days) = if let Some((institution, _)) = live {
        (institution.zone.clone(), institution.history_days)
    } else {
        let settings = crate::config::load(data).map_err(|_| {
            BatchError::Unavailable("institution privacy settings unavailable".into())
        })?;
        (settings.time_zone, settings.retention.reading_history_days)
    };
    let mut cmd = Command {
        origin: source.sources.origin,
        document: source.report,
        zone,
        history_days,
        stamp: String::new(),
    };
    let mut review = elzevir_store::review_movements(&data.join("elzevir.db"), actor, &cmd)
        .map_err(BatchError::Conflict)?;
    cmd.stamp = review.stamp;
    review.stamp = fingerprint(&(
        "staged-movements-v1",
        &source.batch,
        source.revision,
        &source.manifest_sha256,
        &cmd.stamp,
    ))
    .map_err(|_| BatchError::Invalid("invalid movement plan".into()))?;
    let (batches, mut current) = registration::checked_batch(
        data,
        operator,
        &source.batch,
        source.revision,
        &cmd.origin,
        approval,
        &review.stamp,
    )?;
    if approval.is_some() {
        if !review.can_confirm() {
            return Err(BatchError::Conflict(
                "no resolved movements to import".into(),
            ));
        }
        registration::submit(
            data,
            live,
            actor,
            WriteCommand::ImportMovements(Box::new(cmd)),
        )?;
    } else {
        current.preview_sha256 = Some(review.stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
    }
    Ok(BatchReply::Movements(review))
}
