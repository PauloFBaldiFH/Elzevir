// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.undo_merge`: a merge is undone whole, or refused with everything that stands in
//! the way (docs/specs/catalog/record-merge.md, items 15 to 17; ADR 0026, decision 9).

use std::collections::HashSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::record_bin::Unfit;
use elzevir_app::record_merge::{
    FORMAT, Manifest, NamedBy, Side, Standing, UndoMerge, UnmergeRefusal, Unmerged,
};
use elzevir_app::undo::{InstancePart, instance_parts};
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use elzevir_domain::statement::EntityKind;
use rusqlite::{Connection, OptionalExtension, params};

use super::{Checked, DOMAIN, changed_since, moving, record, show};
use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::editing::refresh_identifier_keys;
use crate::record_bin::{bring_back, instance_now, write_instance};
use crate::statements::{
    changed, current_version, kind_number, read_description, store_description,
};
use crate::{StoreError, WriteTx, host_links};

/// A merge that stands, as its rows say.
struct Merge {
    batch: BatchId,
    /// The audit entry of the merge.
    deletion: i64,
    kept: InstanceId,
    absorbed: InstanceId,
    manifest: Manifest,
}

/// `catalog.undo_merge`.
pub(crate) fn undo_merge(tx: &WriteTx<'_>, command: UndoMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let stopped = |refusal| refused(CatalogRefusal::Unmerge(refusal));
    let merge = read(connection, command.batch)?.map_err(stopped)?;
    let standing = standing(connection, &merge)?;
    if !standing.is_empty() {
        return Err(stopped(UnmergeRefusal::Kept(standing)));
    }
    let Merge {
        batch,
        deletion,
        kept,
        absorbed,
        manifest,
    } = merge;
    // From here on what named the absorbed record leads to it again.
    let owners = host_links::owners(connection, kept.0, None)?;
    connection
        .execute_cached(
            "UPDATE record_merges SET active = 0 WHERE batch_id = ?1",
            params![batch.0],
        )
        .map_err(StoreError::from)?;
    connection
        .execute_cached(
            "UPDATE operation_batches
             SET undone_at = unixepoch(), undone_by = (SELECT id FROM staff_accounts WHERE id = ?2)
             WHERE id = ?1",
            params![batch.0, tx.actor()],
        )
        .map_err(StoreError::from)?;
    let restored = bring_back(tx, deletion)?;
    let mut unfit = restored.unfit.clone();

    moving::to_absorbed(connection, kept, absorbed, &manifest.moved)?;
    moving::holds_back(connection, kept, absorbed, &manifest.queue)?;
    let parts = instance_parts(&manifest.before, &manifest.after);
    add(
        &mut unfit,
        write_instance(connection, &manifest.before, &parts)?,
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

    let above = restored
        .entities()
        .into_iter()
        .filter(|back| matches!(back.entity, EntityKind::Hub | EntityKind::Work))
        .collect();
    let now = instance_now(connection, absorbed)?;
    Ok(CatalogOutput::Unmerged(Unmerged {
        batch,
        kept,
        absorbed,
        work: now.work,
        items: items_of(connection, absorbed)?,
        above,
        named,
        unfit,
    }))
}

fn add(unfits: &mut Vec<Unfit>, more: Vec<Unfit>) {
    for unfit in more {
        if !unfits.contains(&unfit) {
            unfits.push(unfit);
        }
    }
}

fn items_of(connection: &Connection, instance: InstanceId) -> Result<Vec<ItemId>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT id FROM items WHERE instance_id = ?1 ORDER BY id")?
        .query_map(params![instance.0], |row| row.get(0).map(ItemId))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The merge of `batch`, or why there is none to undo.
fn read(
    connection: &Connection,
    batch: BatchId,
) -> Result<Result<Merge, UnmergeRefusal>, StoreError> {
    let found = connection
        .query_row_cached(
            "SELECT m.audit_seq, b.undone_at, m.kept_id, m.absorbed_id, m.manifest
             FROM operation_batches b JOIN record_merges m ON m.batch_id = b.id
             WHERE b.id = ?1 AND b.domain = ?2 AND m.entity_kind = ?3",
            params![batch.0, DOMAIN, kind_number(EntityKind::Instance)],
            |row| {
                let undone: Option<i64> = row.get(1)?;
                let manifest: Option<String> = row.get(4)?;
                Ok(match (undone, manifest) {
                    (Some(_), _) => Err(UnmergeRefusal::Undone(batch)),
                    (None, None) => Err(UnmergeRefusal::Purged(batch)),
                    (None, Some(manifest)) => {
                        let instance = |at| row.get(at).map(InstanceId);
                        Ok((row.get(0)?, instance(2)?, instance(3)?, manifest))
                    }
                })
            },
        )
        .optional()?;
    let (deletion, kept, absorbed, manifest) = match found {
        None => return Ok(Err(UnmergeRefusal::Unknown(batch))),
        Some(Err(refusal)) => return Ok(Err(refusal)),
        Some(Ok(found)) => found,
    };
    let manifest: Manifest = serde_json::from_str(&manifest)?;
    if manifest.format > FORMAT {
        return Err(StoreError::Serialize(format!(
            "the manifest of batch {} has the newer format {}",
            batch.0, manifest.format
        )));
    }
    Ok(Ok(Merge {
        batch,
        deletion,
        kept,
        absorbed,
        manifest,
    }))
}

/// Everything that stands in the way (item 17).
fn standing(connection: &Connection, merge: &Merge) -> Result<Vec<Standing>, StoreError> {
    let kept = merge.kept;
    if current_version(connection, record(kept))?.is_none() {
        // What is with the record it went into would all be named as elsewhere.
        let into: Option<i64> = connection
            .query_row_cached(
                "SELECT batch_id FROM record_merges
                 WHERE entity_kind = ?1 AND absorbed_id = ?2 AND active = 1",
                params![kind_number(EntityKind::Instance), kept.0],
                |row| row.get(0),
            )
            .optional()?;
        return Ok(vec![into.map_or(Standing::KeptGone(kept), |batch| {
            Standing::KeptAbsorbed(BatchId(batch))
        })]);
    }
    let mut found = Vec::new();
    let parts = changed_since(&merge.manifest, &instance_now(connection, kept)?);
    if !parts.is_empty() {
        found.push(Standing::Changed(parts));
    }
    rows(connection, merge, &mut found)?;
    holds(connection, merge, &mut found)?;
    for named in &merge.manifest.named {
        // One that went since has nothing to go back.
        if current_version(connection, named.subject)?.is_some()
            && read_description(connection, named.subject)? != named.after
        {
            found.push(Standing::Named(named.subject));
        }
    }
    Ok(found)
}

/// The rows that moved and are with a third record now.
fn rows(
    connection: &Connection,
    merge: &Merge,
    found: &mut Vec<Standing>,
) -> Result<(), StoreError> {
    let moved = &merge.manifest.moved;
    let at = |sql: &str, id: i64| -> rusqlite::Result<Option<InstanceId>> {
        connection
            .query_row_cached(sql, params![id], |row| {
                Ok(row.get::<_, Option<i64>>(0)?.map(InstanceId))
            })
            .optional()
            .map(Option::flatten)
    };
    for &item in &moved.items {
        match at("SELECT instance_id FROM items WHERE id = ?1", item)? {
            Some(instance) if instance == merge.kept => {}
            Some(_) => found.push(Standing::ItemElsewhere(item)),
            None => {
                let in_bin = connection
                    .prepare_cached(
                        "SELECT 1 FROM deleted_items WHERE id = ?1 AND purged_at IS NULL",
                    )?
                    .exists(params![item])?;
                if in_bin {
                    found.push(Standing::ItemDeleted(item));
                }
            }
        }
    }
    let elsewhere = |sql: &str, row: i64| -> rusqlite::Result<bool> {
        Ok(at(sql, row)?.is_some_and(|instance| instance != merge.kept))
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
    if let Some(deposit) = &moved.deposit {
        let elsewhere = connection
            .prepare_cached("SELECT 1 FROM repo_deposits WHERE hex(id) = ?1 AND instance_id <> ?2")?
            .exists(params![deposit, merge.kept.0])?;
        if elsewhere {
            found.push(Standing::Deposit);
        }
    }
    Ok(())
}

/// The holds waiting, or in transit, with an Item that goes to the other side.
fn holds(
    connection: &Connection,
    merge: &Merge,
    found: &mut Vec<Standing>,
) -> Result<(), StoreError> {
    let moved: HashSet<i64> = merge.manifest.moved.items.iter().copied().collect();
    for hold in &merge.manifest.queue {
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
fn name_absorbed(
    tx: &WriteTx<'_>,
    named: &[NamedBy],
) -> Checked<Vec<elzevir_domain::statement::EntityRef>> {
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
