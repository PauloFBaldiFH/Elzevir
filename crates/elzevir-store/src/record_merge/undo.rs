// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.undo_merge`: a merge is undone whole, or refused with everything that stands in
//! the way (docs/specs/catalog/record-merge.md, items 15 to 17; ADR 0026, decision 9). The merges
//! of Works and Hubs are undone in `undo_titles`.

use std::collections::HashSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::record_bin::{Restored, Unfit};
use elzevir_app::record_merge::{
    FORMAT, Manifest, Moved, NamedBy, Side, Standing, UndoMerge, UnmergeRefusal, Unmerged,
};
use elzevir_app::undo::{InstancePart, instance_parts};
use elzevir_domain::catalog::{BatchId, InstanceId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::{Checked, DOMAIN, changed_since, each, moving, show, undo_titles};
use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::editing::refresh_identifier_keys;
use crate::record_bin::{bring_back, entity, instance_now, write_instance};
use crate::statements::{
    changed, current_version, kind_number, kind_of, read_description, store_description,
};
use crate::{CommandFailed, StoreError, WriteTx, host_links};

/// A merge that stands, as its rows say.
pub(super) struct Merge {
    pub(super) batch: BatchId,
    /// The audit entry of the merge.
    pub(super) deletion: i64,
    pub(super) kept: EntityRef,
    pub(super) absorbed: EntityRef,
    pub(super) manifest: String,
}

impl Merge {
    /// What the merge kept, in the shape of its level.
    pub(super) fn manifest<Kept: DeserializeOwned>(&self) -> Result<Kept, StoreError> {
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let Format { format } = serde_json::from_str(&self.manifest)?;
        if format > FORMAT {
            return Err(StoreError::Serialize(format!(
                "the manifest of batch {} has the newer format {format}",
                self.batch.0
            )));
        }
        Ok(serde_json::from_str(&self.manifest)?)
    }
}

pub(super) fn stopped(refusal: UnmergeRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::Unmerge(refusal))
}

/// Refuses when something stands in the way.
pub(super) fn free(standing: Vec<Standing>) -> Checked<()> {
    if standing.is_empty() {
        Ok(())
    } else {
        Err(stopped(UnmergeRefusal::Kept(standing)))
    }
}

/// `catalog.undo_merge`.
pub(crate) fn undo_merge(tx: &WriteTx<'_>, command: UndoMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let merge = read(connection, command.batch)?.map_err(stopped)?;
    if let Some(gone) = kept_gone(connection, merge.kept)? {
        // What is with the record it went into would all be named as elsewhere.
        return Err(stopped(UnmergeRefusal::Kept(vec![gone])));
    }
    match merge.kept.entity {
        EntityKind::Hub => undo_titles::hubs(tx, &merge),
        EntityKind::Work => undo_titles::works(tx, &merge),
        _ => instances(tx, &merge),
    }
}

/// Why the kept record is not there, when it is not.
fn kept_gone(connection: &Connection, kept: EntityRef) -> Result<Option<Standing>, StoreError> {
    if current_version(connection, kept)?.is_some() {
        return Ok(None);
    }
    let into: Option<i64> = connection
        .query_row_cached(
            "SELECT batch_id FROM record_merges
             WHERE entity_kind = ?1 AND absorbed_id = ?2 AND active = 1",
            params![kind_number(kept.entity), kept.id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Some(into.map_or(Standing::KeptGone(kept), |batch| {
        Standing::KeptAbsorbed(BatchId(batch))
    })))
}

/// Closes the batch: from here on what named the absorbed record leads to it again.
pub(super) fn close(tx: &WriteTx<'_>, batch: BatchId) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "UPDATE record_merges SET active = 0 WHERE batch_id = ?1",
        params![batch.0],
    )?;
    connection.execute_cached(
        "UPDATE operation_batches
         SET undone_at = unixepoch(), undone_by = (SELECT id FROM staff_accounts WHERE id = ?2)
         WHERE id = ?1",
        params![batch.0, tx.actor()],
    )?;
    Ok(())
}

/// The undoing of a merge of Instances.
fn instances(tx: &WriteTx<'_>, merge: &Merge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let manifest: Manifest = merge.manifest()?;
    let (batch, kept, absorbed) = (
        merge.batch,
        InstanceId(merge.kept.id),
        InstanceId(merge.absorbed.id),
    );
    free(standing(connection, kept, &manifest)?)?;
    let owners = host_links::owners(connection, kept.0, None)?;
    close(tx, batch)?;
    let restored = bring_back(tx, merge.deletion)?;
    let mut unfit = restored.unfit.clone();

    moving::to_absorbed(connection, kept, absorbed, &manifest.moved)?;
    moving::holds_back(connection, kept, absorbed, &manifest.queue)?;
    let parts = instance_parts(&manifest.before, &manifest.after);
    add(
        &mut unfit,
        write_instance(connection, &manifest.before, &parts, merge.deletion)?,
    );
    refresh_identifier_keys(
        connection,
        kept,
        &instance_now(connection, kept)?.identifiers,
    )?;
    let named = name_absorbed(tx, &manifest.named)?;
    host_links::link_again(connection, &owners)?;
    show(tx, kept, &parts)?;
    if parts.contains(&InstancePart::Title) {
        host_links::reindex_parts(tx, absorbed)?;
    }
    record_changed(tx, absorbed)?;

    let now = instance_now(connection, absorbed)?;
    Ok(CatalogOutput::Unmerged(Unmerged {
        batch,
        kept: merge.kept,
        absorbed: merge.absorbed,
        above: Some(entity(EntityKind::Work, now.work.0)),
        moved: each(EntityKind::Item, items_of(connection, absorbed)?),
        restored: above(&restored, merge.absorbed),
        named,
        unfit,
    }))
}

/// The Hubs and Works that came back with `absorbed`.
pub(super) fn above(restored: &Restored, absorbed: EntityRef) -> Vec<EntityRef> {
    restored
        .entities()
        .into_iter()
        .filter(|back| matches!(back.entity, EntityKind::Hub | EntityKind::Work))
        .filter(|back| *back != absorbed)
        .collect()
}

pub(super) fn add(unfits: &mut Vec<Unfit>, more: Vec<Unfit>) {
    for unfit in more {
        if !unfits.contains(&unfit) {
            unfits.push(unfit);
        }
    }
}

fn items_of(connection: &Connection, instance: InstanceId) -> Result<Vec<i64>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT id FROM items WHERE instance_id = ?1 ORDER BY id")?
        .query_map(params![instance.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The merge of `batch`, or why there is none to undo.
fn read(
    connection: &Connection,
    batch: BatchId,
) -> Result<Result<Merge, UnmergeRefusal>, StoreError> {
    let found = connection
        .query_row_cached(
            "SELECT m.entity_kind, m.kept_id, m.absorbed_id, m.audit_seq, b.undone_at, m.manifest
             FROM operation_batches b JOIN record_merges m ON m.batch_id = b.id
             WHERE b.id = ?1 AND b.domain = ?2",
            params![batch.0, DOMAIN],
            |row| {
                let undone: Option<i64> = row.get(4)?;
                let manifest: Option<String> = row.get(5)?;
                let blocks: (i64, i64, i64, i64) =
                    (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
                Ok(match (undone, manifest) {
                    (Some(_), _) => Err(UnmergeRefusal::Undone(batch)),
                    (None, None) => Err(UnmergeRefusal::Purged(batch)),
                    (None, Some(manifest)) => Ok((blocks, manifest)),
                })
            },
        )
        .optional()?;
    let ((kind, kept, absorbed, deletion), manifest) = match found {
        None => return Ok(Err(UnmergeRefusal::Unknown(batch))),
        Some(Err(refusal)) => return Ok(Err(refusal)),
        Some(Ok(found)) => found,
    };
    let kind = kind_of(kind)?;
    Ok(Ok(Merge {
        batch,
        deletion,
        kept: entity(kind, kept),
        absorbed: entity(kind, absorbed),
        manifest,
    }))
}

/// Everything that stands in the way of undoing a merge of Instances (item 17).
fn standing(
    connection: &Connection,
    kept: InstanceId,
    manifest: &Manifest,
) -> Result<Vec<Standing>, StoreError> {
    let mut found = Vec::new();
    let parts = changed_since(manifest, &instance_now(connection, kept)?);
    if !parts.is_empty() {
        found.push(Standing::Changed(parts));
    }
    rows(connection, kept, &manifest.moved, &mut found)?;
    holds(connection, manifest, &mut found)?;
    renamed_since(connection, &manifest.named, &mut found)?;
    Ok(found)
}

/// The entities whose statements the merge changed and that changed since.
pub(super) fn renamed_since(
    connection: &Connection,
    named: &[NamedBy],
    found: &mut Vec<Standing>,
) -> Result<(), StoreError> {
    for named in named {
        // One that went since has nothing to go back.
        if current_version(connection, named.subject)?.is_some()
            && read_description(connection, named.subject)? != named.after
        {
            found.push(Standing::Named(named.subject));
        }
    }
    Ok(())
}

/// Where a block that moved with a merge is now.
pub(super) fn whereabouts(
    connection: &Connection,
    block: EntityRef,
    kept: i64,
) -> Result<Option<Standing>, StoreError> {
    let (sql, bin) = match block.entity {
        EntityKind::Item => (
            "SELECT instance_id FROM items WHERE id = ?1",
            "SELECT 1 FROM deleted_items WHERE id = ?1 AND purged_at IS NULL",
        ),
        EntityKind::Instance => (
            "SELECT work_id FROM instances WHERE id = ?1",
            "SELECT 1 FROM deleted_instances WHERE id = ?1 AND purged_at IS NULL",
        ),
        _ => (
            "SELECT hub_id FROM works WHERE id = ?1",
            "SELECT 1 FROM deleted_works WHERE id = ?1 AND purged_at IS NULL",
        ),
    };
    let at: Option<Option<i64>> = connection
        .query_row_cached(sql, params![block.id], |row| row.get(0))
        .optional()?;
    Ok(match at {
        Some(at) if at == Some(kept) => None,
        Some(_) => Some(Standing::Elsewhere(block)),
        None => connection
            .prepare_cached(bin)?
            .exists(params![block.id])?
            .then_some(Standing::InBin(block)),
    })
}

/// The rows that moved and are with a third record now.
fn rows(
    connection: &Connection,
    kept: InstanceId,
    moved: &Moved,
    found: &mut Vec<Standing>,
) -> Result<(), StoreError> {
    for &item in &moved.items {
        found.extend(whereabouts(
            connection,
            entity(EntityKind::Item, item),
            kept.0,
        )?);
    }
    let at = |sql: &str, id: i64| -> rusqlite::Result<Option<InstanceId>> {
        connection
            .query_row_cached(sql, params![id], |row| {
                Ok(row.get::<_, Option<i64>>(0)?.map(InstanceId))
            })
            .optional()
            .map(Option::flatten)
    };
    let elsewhere = |sql: &str, row: i64| -> rusqlite::Result<bool> {
        Ok(at(sql, row)?.is_some_and(|instance| instance != kept))
    };
    for &row in &moved.subscriptions {
        if elsewhere("SELECT instance_id FROM subscriptions WHERE id = ?1", row)? {
            found.push(Standing::Subscription(row));
        }
    }
    for &row in &moved.order_lines {
        if elsewhere("SELECT instance_id FROM order_lines WHERE id = ?1", row)? {
            found.push(Standing::OrderLine(row));
        }
    }
    for &row in &moved.suggestions {
        if elsewhere("SELECT instance_id FROM suggestions WHERE id = ?1", row)? {
            found.push(Standing::Suggestion(row));
        }
    }
    for &row in &moved.gift_titles {
        if elsewhere("SELECT instance_id FROM gift_titles WHERE id = ?1", row)? {
            found.push(Standing::GiftTitle(row));
        }
    }
    if let Some(deposit) = &moved.deposit {
        let elsewhere = connection
            .prepare_cached("SELECT 1 FROM repo_deposits WHERE hex(id) = ?1 AND instance_id <> ?2")?
            .exists(params![deposit, kept.0])?;
        if elsewhere {
            found.push(Standing::Deposit);
        }
    }
    Ok(())
}

/// The holds waiting, or in transit, with an Item that goes to the other side.
fn holds(
    connection: &Connection,
    manifest: &Manifest,
    found: &mut Vec<Standing>,
) -> Result<(), StoreError> {
    let moved: HashSet<i64> = manifest.moved.items.iter().copied().collect();
    for hold in &manifest.queue {
        let item: Option<i64> = connection
            .query_row_cached(
                "SELECT item_id FROM holds WHERE id = ?1 AND found IS NOT NULL",
                params![hold.hold],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if item.is_some_and(|item| moved.contains(&item) != (hold.of == Side::Absorbed)) {
            found.push(Standing::Hold(hold.hold));
        }
    }
    Ok(())
}

/// Each entity whose statements the merge changed says again what it said.
pub(super) fn name_absorbed(tx: &WriteTx<'_>, named: &[NamedBy]) -> Checked<Vec<EntityRef>> {
    let connection = tx.connection();
    let mut done = Vec::with_capacity(named.len());
    for NamedBy {
        subject, before, ..
    } in named
    {
        if current_version(connection, *subject)?.is_none() {
            continue;
        }
        store_description(connection, *subject, before)?;
        changed(tx, *subject)?;
        done.push(*subject);
    }
    Ok(done)
}
