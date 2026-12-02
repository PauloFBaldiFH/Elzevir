// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron preparation against verified staging bytes and the current catalog.
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, check_revision};
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::{
        authority,
        independent::{Plan, Review},
        patron,
    },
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
    let mixed = matches!(plan, Plan::Patrons(p) if p.is_mixed_source());
    if mixed && batch.class.is_some() {
        return Err(BatchError::Missing("mixed source set required".into()));
    }
    let prepared = batches
        .review_member(batch, plan.digest(), |_, input| {
            Ok(match plan {
                Plan::Patrons(p) => {
                    Candidates::Patrons(p.agency.clone(), patron::prepare(input, p)?)
                }
                Plan::Authorities(p) => {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    input
                        .take(authority::MAX_BYTES as u64 + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|_| "authority source unavailable")?;
                    Candidates::Authorities(authority::document(bytes, p.clone())?)
                }
            })
        })
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let candidates = prepared.report;
    let mut review = candidates
        .review(data, actor, origin, live)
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
    .map_err(|_| BatchError::Invalid("invalid entity plan".into()))?;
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
            return Err(BatchError::Conflict("entity review changed".into()));
        }
        let local;
        let store = if let Some((store, _)) = live {
            store
        } else {
            local = crate::open_store(data).map_err(BatchError::Unavailable)?;
            &local.store
        };
        let command = candidates.command(origin.clone(), observed, mixed);
        let result = store
            .submit_as(actor, command)
            .map_err(|_| BatchError::Unavailable("entity writer unavailable".into()))?
            .wait();
        if !matches!(
            result,
            Ok(WriteOutput::PatronsImported(_) | WriteOutput::AuthoritiesImported(_))
        ) {
            return Err(BatchError::Conflict("entities require a new review".into()));
        }
    } else {
        current.preview_sha256 = Some(review.stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
    }
    Ok(BatchReply::Registration(review))
}

enum Candidates {
    Patrons(String, Vec<patron::Row>),
    Authorities(authority::Document),
}
impl Candidates {
    fn review(
        &self,
        data: &Path,
        actor: i64,
        origin: &str,
        live: LiveStore<'_>,
    ) -> Result<Review, String> {
        match (self, live) {
            (Self::Patrons(agency, rows), Some((store, _))) => {
                store.readers().review_patrons(actor, origin, agency, rows)
            }
            (Self::Patrons(agency, rows), None) => {
                elzevir_store::review_patrons(&data.join("elzevir.db"), actor, origin, agency, rows)
            }
            (Self::Authorities(doc), Some((store, _))) => {
                store.readers().review_authorities(actor, origin, doc)
            }
            (Self::Authorities(doc), None) => {
                elzevir_store::review_authorities(&data.join("elzevir.db"), actor, origin, doc)
            }
        }
    }
    fn command(self, origin: String, stamp: String, mixed: bool) -> WriteCommand {
        match self {
            Self::Patrons(agency, rows) => WriteCommand::ImportPatrons(Box::new(patron::Command {
                mixed,
                origin,
                agency,
                rows,
                stamp,
            })),
            Self::Authorities(document) => {
                WriteCommand::ImportAuthorities(Box::new(authority::Command {
                    origin,
                    document,
                    stamp,
                }))
            }
        }
    }
}
