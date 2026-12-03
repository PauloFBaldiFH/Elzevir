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
    selection: (&Plan, Option<&str>),
) -> Result<BatchReply, BatchError> {
    let (plan, approval) = selection;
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
                Plan::Authorities(p) => Candidates::Authorities(document(input, p)?),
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
    let (batches, mut current) = checked_batch(
        data,
        operator,
        &prepared.batch,
        prepared.revision,
        origin,
        approval,
        &review.stamp,
    )?;
    if approval.is_some() {
        submit(
            data,
            live,
            actor,
            candidates.command(origin.clone(), observed, mixed),
        )?;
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
        match self {
            Self::Patrons(agency, rows) => review_patrons(data, actor, origin, live, agency, rows),
            Self::Authorities(doc) => review_authorities(data, actor, origin, live, doc),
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

fn document(
    input: &mut dyn std::io::BufRead,
    p: &authority::Plan,
) -> Result<authority::Document, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    input
        .take(authority::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "authority source unavailable")?;
    authority::document(bytes, p.clone())
}
pub(super) fn checked_batch(
    data: &Path,
    operator: u64,
    id: &str,
    revision: u64,
    origin: &str,
    approval: Option<&str>,
    stamp: &str,
) -> Result<(Batches, Batch), BatchError> {
    let batches = Batches::open(data, operator, false).map_err(BatchError::Unavailable)?;
    let current = batches.load(id).map_err(BatchError::Missing)?;
    check_revision(&current, revision)?;
    if current.state != super::State::Review
        || current.sources.as_ref().map(|s| s.origin.as_str()) != Some(origin)
    {
        return Err(BatchError::Conflict("source changed during review".into()));
    }
    if approval.is_some_and(|a| a != stamp || current.preview_sha256.as_deref() != Some(a)) {
        return Err(BatchError::Conflict("entity review changed".into()));
    }
    Ok((batches, current))
}
pub(super) fn both(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    selection: (
        &elzevir_app::import::independent::RegistrationPlans,
        Option<&str>,
    ),
) -> Result<BatchReply, BatchError> {
    use elzevir_app::import::independent::CombinedReview;
    let (plans, approval) = selection;
    if batch.class.is_some() {
        return Err(BatchError::Missing("mixed source set required".into()));
    }
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Missing("invalid operator".into()))?;
    let prepared = batches
        .review_registration_members(
            batch,
            &plans.patrons.source_sha256,
            &plans.authorities.source_sha256,
            plans.catalog.as_deref(),
            |p, a, bytes| {
                Ok((
                    patron::prepare(p, &plans.patrons)?,
                    document(a, &plans.authorities)?,
                    bytes,
                ))
            },
        )
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let (rows, doc, bytes) = prepared.report;
    let catalog = bytes
        .map(|bytes| {
            elzevir_store::review_joint_catalog(
                &data.join("elzevir.db"),
                actor,
                origin,
                &bytes,
                &doc,
            )
        })
        .transpose()
        .map_err(BatchError::Conflict)?;
    let (catalog_review, catalog_command) = catalog.unzip();
    let patrons = review_patrons(data, actor, origin, live, &plans.patrons.agency, &rows)
        .map_err(BatchError::Conflict)?;
    let authorities =
        review_authorities(data, actor, origin, live, &doc).map_err(BatchError::Conflict)?;
    let mut stamp = patron::fingerprint(&(
        "registrations-v1",
        &prepared.batch,
        prepared.revision,
        &prepared.manifest_sha256,
        (&plans.patrons, &plans.authorities),
        &patrons.stamp,
        &authorities.stamp,
    ))
    .map_err(|_| BatchError::Invalid("invalid registration plans".into()))?;
    if let Some(c) = &catalog_command {
        stamp = patron::fingerprint(&("joint-catalog-v1", stamp, &plans.catalog, &c.stamp))
            .map_err(|_| BatchError::Invalid("invalid catalog plan".into()))?;
    }
    let (batches, mut current) = checked_batch(
        data,
        operator,
        &prepared.batch,
        prepared.revision,
        origin,
        approval,
        &stamp,
    )?;
    if approval.is_some() {
        let command = elzevir_app::import::independent::RegistrationCommand {
            patrons: patron::Command {
                origin: origin.clone(),
                agency: plans.patrons.agency.clone(),
                rows,
                stamp: patrons.stamp.clone(),
                mixed: true,
            },
            authorities: authority::Command {
                origin: origin.clone(),
                document: doc,
                stamp: authorities.stamp.clone(),
            },
            catalog: catalog_command,
        };
        submit(
            data,
            live,
            actor,
            WriteCommand::ImportRegistrations(Box::new(command)),
        )?;
    } else {
        current.preview_sha256 = Some(stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
    }
    Ok(BatchReply::Registrations(CombinedReview {
        catalog: catalog_review,
        patrons,
        authorities,
        stamp,
    }))
}

fn review_patrons(
    data: &Path,
    actor: i64,
    origin: &str,
    live: LiveStore<'_>,
    agency: &str,
    rows: &[patron::Row],
) -> Result<Review, String> {
    match live {
        Some((imports, _)) => imports
            .store
            .readers()
            .review_patrons(actor, origin, agency, rows),
        None => {
            elzevir_store::review_patrons(&data.join("elzevir.db"), actor, origin, agency, rows)
        }
    }
}
fn review_authorities(
    data: &Path,
    actor: i64,
    origin: &str,
    live: LiveStore<'_>,
    doc: &authority::Document,
) -> Result<Review, String> {
    match live {
        Some((imports, _)) => imports
            .store
            .readers()
            .review_authorities(actor, origin, doc),
        None => elzevir_store::review_authorities(&data.join("elzevir.db"), actor, origin, doc),
    }
}

pub(super) fn submit(
    data: &Path,
    live: LiveStore<'_>,
    actor: i64,
    command: WriteCommand,
) -> Result<(), BatchError> {
    let local;
    let store = if let Some((imports, _)) = live {
        imports.store.as_ref()
    } else {
        local = crate::open_store(data).map_err(BatchError::Unavailable)?;
        &local.store
    };
    let result = store
        .submit_as(actor, command)
        .map_err(|_| BatchError::Unavailable("entity writer unavailable".into()))?
        .wait();
    match result {
        Ok(
            WriteOutput::PatronsImported(_)
            | WriteOutput::AuthoritiesImported(_)
            | WriteOutput::RegistrationsImported
            | WriteOutput::MovementsImported,
        ) => Ok(()),
        _ => Err(BatchError::Conflict("entities require a new review".into())),
    }
}
