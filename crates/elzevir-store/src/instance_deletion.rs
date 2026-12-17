// SPDX-License-Identifier: GPL-3.0-or-later
//! The Instances a deletion of Items leaves without Items, deleted when asked unless a
//! reason keeps them, each moved to `deleted_instances` with its MARC as exported, and
//! its Work with it when nothing else is left of it (docs/specs/catalog/item-batches.md,
//! items 31 to 33).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::item_deletion::{DeletedList, KeepRecord, RecordOutcome, RecordResult};
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::statement::EntityKind;
use elzevir_marc::Limits;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::reindex;
use crate::export::Within;
use crate::instance_move::{forget_description, remove_lone_work};
use crate::statements::kind_number;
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
    let sql = match reason {
        KeepRecord::Subscription => {
            "SELECT EXISTS (SELECT 1 FROM subscriptions WHERE instance_id = ?1)"
        }
        // Only the links resolved to a record of this catalog: a host entry naming a
        // record that is not here links to nothing.
        KeepRecord::HostOrPart => {
            "SELECT EXISTS (SELECT 1 FROM instance_hosts WHERE part_id = ?1 OR host_id = ?1)
                 OR EXISTS (SELECT 1 FROM instance_parts WHERE part_id = ?1 OR host_id = ?1)"
        }
        KeepRecord::Deposit => "SELECT EXISTS (SELECT 1 FROM repo_deposits WHERE instance_id = ?1)",
        // Koha warns that the record's orders will be cancelled and deletes it; here a
        // line still waiting for it keeps it (orders.md, item 10).
        KeepRecord::Order => {
            "SELECT EXISTS (SELECT 1 FROM order_lines
                            WHERE instance_id = ?1 AND status <> 'cancelled')"
        }
        // A statement naming the Instance, nested or not, whose top statement belongs to
        // another entity; the Instance's own statements go with it.
        KeepRecord::Linked => {
            "WITH RECURSIVE up (parent, subject_kind, subject_id) AS (
                 SELECT parent, subject_kind, subject_id FROM statements
                 WHERE entity_kind = ?2 AND entity_id = ?1
                 UNION ALL
                 SELECT s.parent, s.subject_kind, s.subject_id
                 FROM statements s JOIN up ON s.id = up.parent)
             SELECT EXISTS (SELECT 1 FROM up WHERE parent IS NULL
                            AND NOT (subject_kind = ?2 AND subject_id = ?1))"
        }
    };
    let kind = kind_number(EntityKind::Instance);
    let applies = if reason == KeepRecord::Linked {
        connection.query_row(sql, params![instance.0, kind], |row| row.get(0))?
    } else {
        connection.query_row(sql, params![instance.0], |row| row.get(0))?
    };
    Ok(applies)
}

/// Moves `instance` to `deleted_instances` with its MARC as exported, cancels its holds,
/// forgets its statements and classes, deletes it, and deletes its Work when nothing
/// else is left of it (item 32); the Work deleted, if any. Its list memberships and the
/// rows keyed to it go with it (`ON DELETE CASCADE`). Koha: `C4::Biblio::DelBiblio`.
pub(crate) fn delete_instance(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    work: WorkId,
) -> Result<Option<WorkId>, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let marcxml = marcxml(connection, instance)?;
    connection
        .execute(
            // The time is the database's, in UTC, as for a deleted Item.
            "INSERT INTO deleted_instances (id, work_id, title, marcxml, deleted_at, deleted_by)
             SELECT id, work_id, title, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3
             FROM instances WHERE id = ?1",
            params![instance.0, marcxml, tx.actor()],
        )
        .map_err(StoreError::from)?;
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
    connection
        .execute("DELETE FROM instances WHERE id = ?1", params![instance.0])
        .map_err(StoreError::from)?;
    // The index drops a record it can no longer read (item 33).
    reindex(tx, instance)?;
    Ok(remove_lone_work(connection, work)?.then_some(work))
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
        crate::holds::end_hold(connection, hold, &at, ("CANCELLED", None))?;
    }
    Ok(())
}
