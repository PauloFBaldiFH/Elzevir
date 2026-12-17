// SPDX-License-Identifier: GPL-3.0-or-later
//! Patron preparation against verified staging bytes and the current catalog.
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, check_revision};
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::{
        authority::{self, document_from_reader},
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
    let mixed = plan.is_mixed_source();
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
                    Candidates::Authorities(document_from_reader(input, p.clone())?)
                }
            })
        })
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let (mut review, command) = match prepared.report {
        Candidates::Patrons(agency, rows) => {
            review_patrons(data, actor, origin, live, agency, rows, mixed)
                .map(|(r, c)| (r, WriteCommand::ImportPatrons(Box::new(c))))
        }
        Candidates::Authorities(doc) => review_authorities(data, actor, origin, live, doc)
            .map(|(r, c)| (r, WriteCommand::ImportAuthorities(Box::new(c)))),
    }
    .map_err(BatchError::Conflict)?;
    review.stamp = patron::fingerprint(&(
        1,
        &prepared.batch,
        prepared.revision,
        &prepared.manifest_sha256,
        plan,
        &review.stamp,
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
        submit(data, live, actor, command)?;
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
    let (plans, approval) = selection;
    if batch.class.is_some() {
        return Err(BatchError::Missing("mixed source set required".into()));
    }
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Missing("invalid operator".into()))?;
    if let Some(elzevir_app::import::independent::CatalogMember::Relational {
        mapping,
        source_sha256,
    }) = &plans.catalog
        && mapping.paged()
    {
        if plans.patrons.is_some() || plans.authorities.is_some() {
            return Err(BatchError::Invalid(
                "catalog paging requires a catalog-only selection".into(),
            ));
        }
        return super::catalog_pages::run(
            data,
            actor,
            live,
            batches,
            batch,
            (mapping, source_sha256, approval),
        );
    }
    atomic(
        data,
        (operator, actor),
        live,
        batches,
        batch,
        (plans, approval),
    )
}

fn atomic(
    data: &Path,
    (operator, actor): (u64, i64),
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    (plans, approval): (
        &elzevir_app::import::independent::RegistrationPlans,
        Option<&str>,
    ),
) -> Result<BatchReply, BatchError> {
    use elzevir_app::import::independent::CombinedReview;
    if plans.patrons.is_none() && plans.authorities.is_none() && plans.catalog.is_none() {
        return Err(BatchError::Invalid(
            "select at least one import class".into(),
        ));
    }
    let prepared = batches
        .review_registration_members(batch, |members| {
            let patrons = plans
                .patrons
                .as_ref()
                .map(|p| {
                    patron::prepare(members.open(&p.source_sha256)?, p)
                        .map(|rows| (p.agency.clone(), rows))
                })
                .transpose()?;
            let authorities = plans
                .authorities
                .as_ref()
                .map(|a| document_from_reader(members.open(&a.source_sha256)?, a.clone()))
                .transpose()?;
            let catalog = plans
                .catalog
                .as_ref()
                .map(|catalog| members.catalog(catalog.digest()))
                .transpose()?;
            Ok((patrons, authorities, catalog))
        })
        .map_err(BatchError::Invalid)?;
    let origin = &prepared.sources.origin;
    let (patron_rows, document, bytes) = prepared.report;
    let (catalog_review, catalog_command) = bytes
        .zip(plans.catalog.as_ref())
        .map(|(bytes, catalog)| {
            elzevir_store::review_joint_catalog_selection(
                &data.join("elzevir.db"),
                actor,
                origin,
                &bytes,
                catalog.binding(),
                document.as_ref(),
            )
        })
        .transpose()
        .map_err(BatchError::Conflict)?
        .unzip();
    let (patrons, patron_command) = patron_rows
        .map(|(agency, rows)| review_patrons(data, actor, origin, live, agency, rows, true))
        .transpose()
        .map_err(BatchError::Conflict)?
        .unzip();
    let (authorities, authority_command) = document
        .map(|doc| review_authorities(data, actor, origin, live, doc))
        .transpose()
        .map_err(BatchError::Conflict)?
        .unzip();
    let stamp = plans
        .stamp(
            &prepared.batch,
            prepared.revision,
            &prepared.manifest_sha256,
            patrons.as_ref(),
            authorities.as_ref(),
            catalog_command.as_ref(),
        )
        .map_err(|_| BatchError::Invalid("invalid registration plans".into()))?;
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
            origin: origin.clone(),
            patrons: patron_command,
            authorities: authority_command,
            catalog: catalog_command,
        };
        let write = WriteCommand::ImportRegistrations(Box::new(command));
        submit(data, live, actor, write)?;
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
    agency: String,
    rows: Vec<patron::Row>,
    mixed: bool,
) -> Result<(Review, patron::Command), String> {
    let review = match live {
        Some((imports, _)) => imports
            .store
            .readers()
            .review_patrons(actor, origin, &agency, &rows),
        None => {
            elzevir_store::review_patrons(&data.join("elzevir.db"), actor, origin, &agency, &rows)
        }
    }?;
    let command = patron::Command {
        origin: origin.to_owned(),
        agency,
        rows,
        stamp: review.stamp.clone(),
        mixed,
    };
    Ok((review, command))
}

fn review_authorities(
    data: &Path,
    actor: i64,
    origin: &str,
    live: LiveStore<'_>,
    document: authority::Document,
) -> Result<(Review, authority::Command), String> {
    let review = match live {
        Some((imports, _)) => imports
            .store
            .readers()
            .review_authorities(actor, origin, &document),
        None => {
            elzevir_store::review_authorities(&data.join("elzevir.db"), actor, origin, &document)
        }
    }?;
    let command = authority::Command {
        origin: origin.to_owned(),
        document,
        stamp: review.stamp.clone(),
    };
    Ok((review, command))
}

pub(super) fn submit(
    data: &Path,
    live: LiveStore<'_>,
    actor: i64,
    command: WriteCommand,
) -> Result<(), BatchError> {
    match submit_output(data, live, actor, command)? {
        WriteOutput::PatronsImported(_)
        | WriteOutput::AuthoritiesImported(_)
        | WriteOutput::RegistrationsImported
        | WriteOutput::MovementsImported => Ok(()),
        _ => Err(BatchError::Conflict("entities require a new review".into())),
    }
}

/// Submits an import command and returns what the writer reported.
pub(super) fn submit_output(
    data: &Path,
    live: LiveStore<'_>,
    actor: i64,
    command: WriteCommand,
) -> Result<WriteOutput, BatchError> {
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
    result.map_err(|_| BatchError::Conflict("entities require a new review".into()))
}
