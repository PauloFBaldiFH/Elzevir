// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_instances`: two records of the same resource become one, whole, with what
//! it takes to undo it (docs/specs/catalog/record-merge.md; ADR 0026, decisions 7 to 12).
//! `titles` has the merges of Works and Hubs.
//! Koha: `Koha::Biblio::merge_with`.

mod kept;
mod moving;
mod preview;
mod titles;
mod undo;
mod undo_titles;

use elzevir_app::block_deletion::{Emptied, EmptiedAbove};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::InstanceImage;
use elzevir_app::hosts::ControlNumber;
use elzevir_app::record_bin::RestoreRefusal;
use elzevir_app::record_merge::{
    FORMAT, InstanceMerge, Manifest, MergeRefusal, Merged, NamedBy, renamed, union,
};
use elzevir_app::undo::{InstancePart, instance_parts};
use elzevir_domain::catalog::{BatchId, HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub(crate) use kept::{kept_merge, merges_of};
pub(crate) use preview::preview;
pub(crate) use titles::{merge_hubs, merge_works};
pub(crate) use undo::undo_merge;

use crate::cached::CachedStatements;
use crate::catalog::{exists, record_changed, refused};
use crate::instance_deletion::take_instance;
use crate::instance_move::{take_hub, take_works};
use crate::interlibrary::not_ours;
use crate::record_bin::{entity, instance_now, write_instance};
use crate::statements::{
    changed, current_version, kind_number, kind_of, read_description, store_description,
};
use crate::{CommandFailed, StoreError, WriteTx, host_links};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

/// The domain of the merges of records in the register of batches.
const DOMAIN: &str = "records";

fn stopped(refusal: MergeRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::Merge(refusal))
}

const fn record(instance: InstanceId) -> EntityRef {
    entity(EntityKind::Instance, instance.0)
}

/// `catalog.merge_instances` (item 1).
pub(crate) fn merge_instances(tx: &WriteTx<'_>, merge: &InstanceMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let (kept, absorbed) = (merge.kept.id, merge.absorbed.id);
    if kept == absorbed {
        return Err(stopped(MergeRefusal::Same));
    }
    for read in [merge.kept, merge.absorbed] {
        as_read(connection, read.entity(), read.version)?;
    }
    if related(connection, kept, absorbed)? {
        return Err(stopped(MergeRefusal::Related));
    }
    if not_ours(connection, record(kept))? || not_ours(connection, record(absorbed))? {
        return Err(stopped(MergeRefusal::OfPartner));
    }
    if deposited(connection, kept)? && deposited(connection, absorbed)? {
        return Err(stopped(MergeRefusal::BothDeposited));
    }
    let before = instance_now(connection, kept)?;
    let gone = instance_now(connection, absorbed)?;
    let merged = union(&before, &gone, &merge.decisions).map_err(stopped)?;
    let emptied = leaving(connection, absorbed, merge.emptied)?;

    let batch = open_batch(tx, record(kept), record(absorbed))?;
    let number = host_links::stored_number(connection, absorbed.0)?;
    let owners = host_links::owners(connection, absorbed.0, number.as_ref())?;
    let parts = instance_parts(&before, &merged);
    write_instance(connection, &merged, &parts, tx.audit_seq())?;
    crate::opac_rules::remember_visibility(connection, absorbed).map_err(StoreError::from)?;
    let queue = moving::queues(connection, kept, absorbed)?;
    let moved = moving::to_kept(connection, kept, absorbed)?;
    let holds = moving::holds_to_kept(connection, kept, absorbed)?;
    let named = name_kept(tx, record(kept), record(absorbed))?;
    register(tx, batch, record(kept), record(absorbed), number.as_ref())?;
    // Last, so that its image has only what stayed with it.
    host_links::unlink(connection, absorbed.0)?;
    take_instance(tx, absorbed)?;
    take_above(tx, &emptied)?;
    host_links::link_again(connection, &owners)?;
    show(tx, kept, &parts)?;

    let manifest = Manifest {
        format: FORMAT,
        after: instance_now(connection, kept)?,
        before,
        queue,
        named,
        moved,
    };
    keep_manifest(connection, batch, &manifest)?;
    Ok(CatalogOutput::Merged(Merged {
        entry: tx.audit_seq(),
        batch,
        kept: record(kept),
        absorbed: record(absorbed),
        above: Some(entity(EntityKind::Work, gone.work.0)),
        moved: each(EntityKind::Item, manifest.moved.items),
        holds,
        emptied,
        named: manifest.named.iter().map(|named| named.subject).collect(),
    }))
}

fn each(kind: EntityKind, ids: impl IntoIterator<Item = i64>) -> Vec<EntityRef> {
    ids.into_iter().map(|id| entity(kind, id)).collect()
}

/// Says that `absorbed` went into `kept` in `batch`; `number` is the control number that
/// leads to the kept one from now on.
fn register(
    tx: &WriteTx<'_>,
    batch: BatchId,
    kept: EntityRef,
    absorbed: EntityRef,
    number: Option<&ControlNumber>,
) -> Result<(), StoreError> {
    tx.connection().execute_cached(
        "INSERT INTO record_merges
             (batch_id, audit_seq, entity_kind, absorbed_id, kept_id, number, agency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            batch.0,
            tx.audit_seq(),
            kind_number(kept.entity),
            absorbed.id,
            kept.id,
            number.map(|number| &number.number),
            number
                .and_then(|number| number.agency.as_deref())
                .unwrap_or_default()
        ],
    )?;
    Ok(())
}

/// Keeps what undoes the merge of `batch` (item 13).
fn keep_manifest(
    connection: &Connection,
    batch: BatchId,
    manifest: &impl Serialize,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE record_merges SET manifest = ?2 WHERE batch_id = ?1",
        params![batch.0, serde_json::to_string(manifest)?],
    )?;
    Ok(())
}

/// Refuses a block that is not there, or that changed since the person read it.
fn as_read(connection: &Connection, block: EntityRef, read: i64) -> Checked<()> {
    match current_version(connection, block)? {
        None => Err(refused(match block.entity {
            EntityKind::Hub => CatalogRefusal::UnknownHub(HubId(block.id)),
            EntityKind::Work => CatalogRefusal::UnknownWork(WorkId(block.id)),
            _ => CatalogRefusal::UnknownInstance(InstanceId(block.id)),
        })),
        Some(current) if current != read => Err(refused(CatalogRefusal::Stale { read, current })),
        Some(_) => Ok(()),
    }
}

/// Whether one of the two is a host or a part of the other, at any distance, or a statement
/// of one names the other (item 9): the record that stays would
/// refer to itself.
fn related(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<bool, StoreError> {
    Ok(host_links::related(connection, kept.0, absorbed.0)?
        || naming(connection, record(absorbed))?.contains(&record(kept))
        || naming(connection, record(kept))?.contains(&record(absorbed)))
}

fn deposited(connection: &Connection, instance: InstanceId) -> Result<bool, StoreError> {
    exists(
        connection,
        "SELECT 1 FROM repo_deposits WHERE instance_id = ?1",
        instance.0,
    )
}

/// The Work and the Hub that go with `absorbed`, from the nearest, by the answer of the
/// person (item 4).
fn leaving(
    connection: &Connection,
    absorbed: InstanceId,
    answer: Option<EmptiedAbove>,
) -> Checked<Vec<EntityRef>> {
    let emptied = crate::block_deletion::emptied_by(connection, record(absorbed))?;
    let Some(answer) = answer else {
        return match emptied.first() {
            Some(first) => Err(stopped(MergeRefusal::Emptied(first.block))),
            None => Ok(Vec::new()),
        };
    };
    let mut leaving = Vec::with_capacity(emptied.len());
    for Emptied { block, kept_by, .. } in emptied {
        let asked = match block.entity {
            EntityKind::Hub => answer.takes_hub(),
            _ => answer.takes_work(),
        };
        // A Hub is empty only when the Work under it went.
        if !asked {
            break;
        }
        if let Some(by) = kept_by {
            return Err(stopped(MergeRefusal::EmptiedKept(by)));
        }
        leaving.push(block);
    }
    Ok(leaving)
}

/// Puts the blocks left empty in the bin, the Work before its Hub.
fn take_above(tx: &WriteTx<'_>, emptied: &[EntityRef]) -> Result<(), StoreError> {
    for block in emptied {
        match block.entity {
            EntityKind::Hub => take_hub(tx, HubId(block.id))?,
            _ => take_works(tx, &[WorkId(block.id)])?,
        }
    }
    Ok(())
}

/// Opens the batch of the merge being written, which ends with it (item 12).
fn open_batch(
    tx: &WriteTx<'_>,
    kept: EntityRef,
    absorbed: EntityRef,
) -> Result<BatchId, StoreError> {
    let connection = tx.connection();
    let kind = match kept.entity {
        EntityKind::Hub => "hub",
        EntityKind::Work => "work",
        _ => "instance",
    };
    let change = serde_json::json!({ "merge": { kind: kept.id, "absorbed": absorbed.id } });
    connection.execute_cached(
        "INSERT INTO operation_batches
             (domain, change, author_id, started_at, finished_at, asked, changed)
         VALUES (?1, ?2, (SELECT id FROM staff_accounts WHERE id = ?3),
                 unixepoch(), unixepoch(), 1, 1)",
        params![DOMAIN, change.to_string(), tx.actor()],
    )?;
    Ok(BatchId(connection.last_insert_rowid()))
}

/// The entities with a statement, nested or not, that names `named`, each once.
fn naming(connection: &Connection, named: EntityRef) -> Result<Vec<EntityRef>, StoreError> {
    let mut query = connection.prepare_cached(
        "WITH RECURSIVE up (parent, subject_kind, subject_id) AS (
             SELECT parent, subject_kind, subject_id FROM statements
             WHERE entity_kind = ?1 AND entity_id = ?2
             UNION
             SELECT s.parent, s.subject_kind, s.subject_id
             FROM statements s JOIN up ON s.id = up.parent)
         SELECT DISTINCT subject_kind, subject_id FROM up WHERE parent IS NULL ORDER BY 1, 2",
    )?;
    let rows = query
        .query_map(params![kind_number(named.entity), named.id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    rows.into_iter()
        .map(|(kind, id)| Ok(entity(kind_of(kind)?, id)))
        .collect()
}

/// Every other entity that named the absorbed record names the kept one (item 5).
fn name_kept(tx: &WriteTx<'_>, kept: EntityRef, absorbed: EntityRef) -> Checked<Vec<NamedBy>> {
    let connection = tx.connection();
    let mut named = Vec::new();
    for subject in naming(connection, absorbed)? {
        // What it says of itself went to the kept one with the rest (item 2).
        if subject == absorbed {
            continue;
        }
        let before = read_description(connection, subject)?;
        let Some(after) = renamed(&before, absorbed, kept) else {
            continue;
        };
        store_description(connection, subject, &after)?;
        changed(tx, subject)?;
        named.push(NamedBy {
            subject,
            before,
            after: read_description(connection, subject)?,
        });
    }
    Ok(named)
}

/// Tells who shows `instance` that `parts` of it changed.
fn show(tx: &WriteTx<'_>, instance: InstanceId, parts: &[InstancePart]) -> Result<(), StoreError> {
    record_changed(tx, instance)?;
    if parts.contains(&InstancePart::Title) {
        // A part's document holds its host's title (parts-and-host.md, item 25).
        host_links::reindex_parts(tx, instance)?;
    }
    Ok(())
}

/// The entity that stands for `named` now: itself, or the one it was merged into, through as
/// many merges as there were (ADR 0026, decision 7).
pub(crate) fn standing(connection: &Connection, named: EntityRef) -> Result<EntityRef, StoreError> {
    let mut standing = named;
    // Each step leads to a record that was in the catalog after the one before left it, so
    // this ends.
    while let Some(kept) = connection
        .query_row_cached(
            "SELECT kept_id FROM record_merges
             WHERE entity_kind = ?1 AND absorbed_id = ?2 AND active = 1",
            params![kind_number(standing.entity), standing.id],
            |row| row.get(0),
        )
        .optional()?
    {
        standing.id = kept;
    }
    Ok(standing)
}

/// The refusal of restoring what the merge of audit entry `deletion` put in the bin (item
/// 13); `None` when no merge that stands did.
pub(crate) fn merged_away(
    connection: &Connection,
    deletion: i64,
) -> Result<Option<RestoreRefusal>, StoreError> {
    let found: Option<(i64, i64, i64)> = connection
        .query_row_cached(
            "SELECT batch_id, entity_kind, kept_id FROM record_merges
             WHERE audit_seq = ?1 AND active = 1",
            params![deletion],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    found
        .map(|(batch, kind, kept)| {
            Ok(RestoreRefusal::Merged {
                into: entity(kind_of(kind)?, kept),
                batch: BatchId(batch),
            })
        })
        .transpose()
}

/// Forgets how to undo the merge of audit entry `deletion`, whose record went for good (item
/// 14).
pub(crate) fn forget_manifest(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE record_merges SET manifest = NULL WHERE audit_seq = ?1",
        params![deletion],
    )?;
    Ok(())
}

/// The parts of `now` that are not as the merge left them, among the ones it changed.
fn changed_since(manifest: &Manifest, now: &InstanceImage) -> Vec<InstancePart> {
    let merged = instance_parts(&manifest.before, &manifest.after);
    instance_parts(&manifest.after, now)
        .into_iter()
        .filter(|part| merged.contains(part))
        .collect()
}
