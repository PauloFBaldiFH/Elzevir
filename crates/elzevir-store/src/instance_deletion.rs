// SPDX-License-Identifier: GPL-3.0-or-later
//! The Instances a deletion of Items leaves without Items, deleted when asked unless a
//! reason keeps them, each moved to `deleted_instances` with its MARC as exported, and
//! its Work with it when nothing else is left of it (docs/specs/catalog/item-batches.md,
//! items 31 to 33).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::item_deletion::{DeletedList, KeepRecord, RecordOutcome, RecordResult};
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::Limits;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::reindex;
use crate::export::Within;
use crate::instance_move::{forget_description, remove_lone_work};
use crate::record_bin::entity;
use crate::statements::{kind_number, kind_of};
use crate::{CommandFailed, StoreError, WriteTx};

/// Deletes, or keeps with its reason, each Instance that lost an Item in `deleted` and
/// has none left, in the order of its first deleted Item (item 31). Koha:
/// `Koha::BackgroundJob::BatchDeleteItem::process` with `delete_biblios`, which runs
/// `C4::Biblio::DelBiblio` for each record left without Items.
pub(crate) fn delete_emptied(
    tx: &WriteTx<'_>,
    deleted: &DeletedList,
) -> Result<Vec<RecordOutcome>, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let mut records = Vec::new();
    for instance in deleted.instances_losing_items() {
        let Some((title, work)) = emptied(connection, instance)? else {
            continue;
        };
        let result = match first_keep(connection, instance)? {
            Some(reason) => RecordResult::Kept { reason },
            None => RecordResult::Deleted {
                work: delete_instance(tx, instance, work)?,
            },
        };
        records.push(RecordOutcome {
            instance,
            title,
            result,
        });
    }
    Ok(records)
}

/// The title and Work of `instance` when it has no Item left, else `None`.
fn emptied(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Option<(String, WorkId)>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT title, work_id FROM instances n
             WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM items WHERE instance_id = n.id)",
            params![instance.0],
            |row| Ok((row.get(0)?, WorkId(row.get(1)?))),
        )
        .optional()?)
}

/// The first reason to keep `instance`, in the order of [`KeepRecord::ALL`].
pub(crate) fn first_keep(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Option<KeepRecord>, StoreError> {
    for reason in KeepRecord::ALL {
        if keeps(connection, reason, instance)? {
            return Ok(Some(reason));
        }
    }
    Ok(None)
}

/// Whether `reason` keeps `instance`.
pub(crate) fn keeps(
    connection: &Connection,
    reason: KeepRecord,
    instance: InstanceId,
) -> Result<bool, StoreError> {
    let itself = entity(EntityKind::Instance, instance.0);
    Ok(keeper(connection, reason, instance, &|other| other == itself)?.is_some())
}

/// What keeps an Instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keeper {
    /// The row of the reason: the subscription, the order line, the deposit's Instance.
    Row(i64),
    /// Another block.
    Block(EntityRef),
}

/// The first thing that keeps `instance` for `reason`, other than the blocks that go in the
/// same deletion, which `goes` tells (record-bin.md, item 24).
pub(crate) fn keeper(
    connection: &Connection,
    reason: KeepRecord,
    instance: InstanceId,
    goes: &dyn Fn(EntityRef) -> bool,
) -> Result<Option<Keeper>, StoreError> {
    let first = |sql: &str| -> Result<Option<i64>, StoreError> {
        Ok(connection
            .prepare_cached(sql)?
            .query_row(params![instance.0], |row| row.get(0))
            .optional()?)
    };
    Ok(match reason {
        KeepRecord::Subscription => {
            first("SELECT id FROM subscriptions WHERE instance_id = ?1 ORDER BY id LIMIT 1")?
                .map(Keeper::Row)
        }
        // Only the links resolved to a record of this catalog: a host entry naming a
        // record that is not here links to nothing.
        KeepRecord::HostOrPart => {
            let mut query = connection.prepare_cached(
                "SELECT host_id FROM instance_hosts WHERE part_id = ?1
                 UNION ALL SELECT part_id FROM instance_hosts WHERE host_id = ?1
                 UNION ALL SELECT host_id FROM instance_parts WHERE part_id = ?1
                 UNION ALL SELECT part_id FROM instance_parts WHERE host_id = ?1",
            )?;
            let mut rows = query.query(params![instance.0])?;
            let mut found = None;
            while let (None, Some(row)) = (found, rows.next()?) {
                let other = entity(EntityKind::Instance, row.get(0)?);
                found = (!goes(other)).then_some(Keeper::Block(other));
            }
            found
        }
        KeepRecord::Deposit => {
            first("SELECT instance_id FROM repo_deposits WHERE instance_id = ?1 LIMIT 1")?
                .map(Keeper::Row)
        }
        // Koha warns that the record's orders will be cancelled and deletes it; here a
        // line still waiting for it keeps it (orders.md, item 10).
        KeepRecord::Order => first(
            "SELECT id FROM order_lines WHERE instance_id = ?1 AND status <> 'cancelled'
             ORDER BY id LIMIT 1",
        )?
        .map(Keeper::Row),
        // Koha deletes the request with the record, and its fee stays owed.
        KeepRecord::CopyAsked => first(
            "SELECT r.id FROM article_copies c JOIN interlibrary_requests r ON r.id = c.request_id
             WHERE c.instance_id = ?1 AND r.finished_on IS NULL ORDER BY r.id LIMIT 1",
        )?
        .map(Keeper::Row),
        // The Instance's own statements go with it.
        KeepRecord::Linked => {
            named_by(connection, entity(EntityKind::Instance, instance.0), goes)?.map(Keeper::Block)
        }
    })
}

/// The first entity with a statement, nested or not, that names `named`, other than the ones
/// that go in the same deletion.
pub(crate) fn named_by(
    connection: &Connection,
    named: EntityRef,
    goes: &dyn Fn(EntityRef) -> bool,
) -> Result<Option<EntityRef>, StoreError> {
    let mut query = connection.prepare_cached(
        "WITH RECURSIVE up (parent, subject_kind, subject_id) AS (
             SELECT parent, subject_kind, subject_id FROM statements
             WHERE entity_kind = ?1 AND entity_id = ?2
             UNION
             SELECT s.parent, s.subject_kind, s.subject_id
             FROM statements s JOIN up ON s.id = up.parent)
         SELECT subject_kind, subject_id FROM up WHERE parent IS NULL",
    )?;
    let mut rows = query.query(params![kind_number(named.entity), named.id])?;
    while let Some(row) = rows.next()? {
        let subject = entity(kind_of(row.get(0)?)?, row.get(1)?);
        if !goes(subject) {
            return Ok(Some(subject));
        }
    }
    Ok(None)
}

/// Moves `instance` to the bin with its image and its MARC as exported, cancels its holds,
/// forgets its statements and classes, deletes it, and deletes its Work when nothing
/// else is left of it (item 32); the Work deleted, if any. Its list memberships and the
/// rows keyed to it go with it (`ON DELETE CASCADE`). Koha: `C4::Biblio::DelBiblio`.
pub(crate) fn delete_instance(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    work: WorkId,
) -> Result<Option<WorkId>, CommandFailed<WriteRefusal>> {
    take_instance(tx, instance)?;
    Ok(remove_lone_work(tx, work)?.then_some(work))
}

/// [`delete_instance`] without its Work, which the caller decides about.
pub(crate) fn take_instance(
    tx: &WriteTx<'_>,
    instance: InstanceId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let marcxml = marcxml(connection, instance)?;
    crate::record_bin::keep_instance(tx, instance, &marcxml)?;
    cancel_holds(connection, instance)?;
    // A cancelled line keeps the deleted record's number, as Koha's
    // `deleted_biblionumber`; its `instance_id` goes with the record.
    connection
        .execute(
            "UPDATE order_lines SET deleted_instance_id = instance_id WHERE instance_id = ?1",
            params![instance.0],
        )
        .map_err(StoreError::from)?;
    // An Instance heads no family in saved lists: only its Work does.
    forget_description(connection, EntityKind::Instance, instance.0)?;
    crate::online_collection::announce_deletion(tx, instance)?;
    connection
        .execute("DELETE FROM instances WHERE id = ?1", params![instance.0])
        .map_err(StoreError::from)?;
    // The index drops a record it can no longer read (item 33).
    reindex(tx, instance)?;
    Ok(())
}

/// The record as the one-record MARCXML export writes it, before anything of it goes.
fn marcxml(connection: &Connection, instance: InstanceId) -> Result<String, StoreError> {
    let failed = |error: &dyn std::fmt::Display| {
        StoreError::Serialize(format!("MARCXML of Instance {}: {error}", instance.0))
    };
    let bytes = export_record(
        &Within(connection),
        instance,
        RecordFormat::MarcXml,
        &Limits::default(),
    )
    .map_err(|error| failed(&error))?
    .ok_or_else(|| failed(&"not found"))?;
    String::from_utf8(bytes).map_err(|error| failed(&error))
}

/// Cancels every hold on `instance`, each kept in the ended holds with its number, as
/// Koha's `DelBiblio` cancels them with `deleted_biblionumber` set.
fn cancel_holds(connection: &Connection, instance: InstanceId) -> Result<(), StoreError> {
    let holds: Vec<i64> = connection
        .prepare_cached("SELECT id FROM holds WHERE instance_id = ?1 ORDER BY id")?
        .query_map(params![instance.0], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if holds.is_empty() {
        return Ok(());
    }
    // The database's time in UTC, written as the ended holds keep a moment.
    let at: String = connection.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%S+00:00[UTC]', 'now')",
        [],
        |row| row.get(0),
    )?;
    for hold in holds {
        // A request for any edition goes on with the others (any-edition.md, item 14).
        if crate::hold_requests::take_out(connection, elzevir_domain::hold::HoldId(hold))? {
            continue;
        }
        crate::holds::end_hold(connection, hold, &at, ("CANCELLED", None))?;
    }
    Ok(())
}
