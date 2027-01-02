// SPDX-License-Identifier: GPL-3.0-or-later
//! What was deleted before the bin kept images, read back from what was kept of it: the
//! MARC of an Instance and the columns of an Item (docs/specs/catalog/record-bin.md,
//! section 10). Koha: `Koha::Old::Biblio::restore`, which has nothing else either.

use elzevir_app::bin_listing::{BinBlock, DescribedBlock, DescribedItem, RecordPlace};
use elzevir_app::catalog::ItemStatus;
use elzevir_app::entity_image::{ItemImage, Named};
use elzevir_app::marc_mapping::exported_record;
use elzevir_app::record_bin::{RestoreRefusal, Unfit};
use elzevir_domain::catalog::{InstanceId, ItemId, Money, WorkId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::entity;
use super::listing::login;
use super::restore::{Checked, Progress, leave_bin, rejoin_order_lines, stopped, work_of};
use crate::cached::CachedStatements;
use crate::catalog::{RecordNumbers, exists, reindex, store_numbered};
use crate::{StoreError, WriteTx};

/// The last entry of the audit log when row `d` was deleted: what a later one deleted is not
/// what the row names.
const SINCE: &str = "coalesce((SELECT seq FROM audit_log WHERE at <= d.deleted_at
                               ORDER BY seq DESC LIMIT 1), 0)";

/// Whether `subject` is in the bin with no image.
pub(super) fn is_described(
    connection: &Connection,
    subject: EntityRef,
) -> Result<bool, StoreError> {
    let sql = match subject.entity {
        EntityKind::Instance => {
            "SELECT 1 FROM deleted_instances
             WHERE id = ?1 AND image IS NULL AND purged_at IS NULL"
        }
        EntityKind::Item => {
            "SELECT 1 FROM deleted_items WHERE id = ?1 AND image IS NULL AND purged_at IS NULL"
        }
        // These went to the bin with their image from the first day.
        EntityKind::Hub | EntityKind::Work => return Ok(false),
    };
    exists(connection, sql, subject.id)
}

/// Writes Instance `id` back from its MARC (item 62).
pub(super) fn restore_instance(
    tx: &WriteTx<'_>,
    id: InstanceId,
    progress: &mut Progress,
) -> Checked<()> {
    let connection = tx.connection();
    let subject = entity(EntityKind::Instance, id.0);
    let (work, marcxml, hidden, version): (WorkId, String, bool, i64) = connection
        .query_row_cached(
            "SELECT work_id, marcxml, was_hidden, unixepoch(deleted_at)
             FROM deleted_instances WHERE id = ?1",
            params![id.0],
            |row| Ok((WorkId(row.get(0)?), row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(StoreError::from)?;
    let Some((mut record, titles)) = exported_record(&marcxml) else {
        return Err(stopped(RestoreRefusal::Unreadable(subject)));
    };
    record.instance.opac_hidden = hidden;
    let in_bin = exists(
        connection,
        "SELECT 1 FROM deleted_works WHERE id = ?1 AND purged_at IS NULL",
        work.0,
    )?;
    let work = if in_bin {
        work_of(connection, work, progress)?
    } else {
        work
    };
    let written = !exists(connection, "SELECT 1 FROM works WHERE id = ?1", work.0)?;
    let numbers = RecordNumbers {
        work,
        instance: id,
        version,
    };
    store_numbered(connection, &record, &titles, numbers, written)?;
    if written {
        leave_bin(connection, entity(EntityKind::Work, work.0))?;
        progress.restored.works.push(work);
    }
    rejoin_order_lines(connection, id)?;
    leave_bin(connection, subject)?;
    reindex(tx, id)?;
    progress.restored.instances.push(id);
    progress.unfits.add(Unfit::FromDescription(subject));
    Ok(())
}

/// The Items of `instance` deleted by the same person up to a minute before it (item 64).
pub(super) fn items_with(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Vec<ItemId>, StoreError> {
    Ok(items_of(connection, instance)?
        .into_iter()
        .filter(|item| item.with_record)
        .map(|item| ItemId(item.block.entity.id))
        .collect())
}

/// The image of Item `id` as far as its columns go, with the last entry of the audit log
/// before it was deleted (item 63).
pub(super) fn item(
    connection: &Connection,
    id: ItemId,
) -> Result<Option<(ItemImage, i64)>, StoreError> {
    Ok(connection
        .query_row_cached(
            &format!(
                "SELECT d.instance_id, d.barcode, d.inventory_number, d.home_branch, h.name,
                        d.holding_branch, a.name, d.policy_id, p.name, d.call_number,
                        d.copy_number, d.sublocation_id, s.name, d.collection_id, c.name,
                        d.not_for_loan, d.damaged, d.lost, d.withdrawn, d.restricted,
                        d.price_cents, d.replacement_price_cents, d.acquired_on, d.last_seen,
                        d.lost_on, d.damaged_on, d.withdrawn_on, d.statements,
                        unixepoch(d.deleted_at), {SINCE},
                        d.came_from, d.replacement_price_on
                 FROM deleted_items d
                 LEFT JOIN branches h ON h.id = d.home_branch
                 LEFT JOIN branches a ON a.id = d.holding_branch
                 LEFT JOIN circulation_policies p ON p.id = d.policy_id
                 LEFT JOIN sublocations s ON s.id = d.sublocation_id
                 LEFT JOIN collections c ON c.id = d.collection_id
                 WHERE d.id = ?1 AND d.image IS NULL AND d.purged_at IS NULL"
            ),
            params![id.0],
            |row| Ok((image(id, row)?, row.get(29)?)),
        )
        .optional()?)
}

/// A place kept by its number, with the name it has now, or the number when it is gone.
fn named<Id>(row: &Row<'_>, at: usize, id: fn(i64) -> Id) -> rusqlite::Result<Option<Named<Id>>> {
    let Some(number) = row.get::<_, Option<i64>>(at)? else {
        return Ok(None);
    };
    Ok(Some(Named {
        id: id(number),
        name: row
            .get::<_, Option<String>>(at + 1)?
            .unwrap_or_else(|| format!("#{number}")),
    }))
}

/// [`named`] for a column that is never empty.
fn place<Id>(row: &Row<'_>, at: usize, id: fn(i64) -> Id) -> rusqlite::Result<Named<Id>> {
    named(row, at, id)?.ok_or(rusqlite::Error::InvalidColumnType(
        at,
        String::new(),
        Type::Null,
    ))
}

fn image(id: ItemId, row: &Row<'_>) -> rusqlite::Result<ItemImage> {
    let statements: Vec<Statement> =
        serde_json::from_str(row.get_ref(27)?.as_str()?).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(27, Type::Text, Box::new(error))
        })?;
    Ok(ItemImage {
        id,
        row_version: row.get(28)?,
        instance: InstanceId(row.get(0)?),
        barcode: row.get(1)?,
        inventory_number: row.get(2)?,
        home_branch: place(row, 3, elzevir_domain::catalog::BranchId)?,
        holding_branch: place(row, 5, elzevir_domain::catalog::BranchId)?,
        policy: place(row, 7, elzevir_domain::catalog::PolicyId)?,
        call_number: row.get(9)?,
        copy_number: row.get(10)?,
        sublocation: named(row, 11, elzevir_domain::catalog::SublocationId)?,
        passing: None,
        collection: named(row, 13, elzevir_domain::catalog::CollectionId)?,
        status: ItemStatus {
            not_for_loan: row.get(15)?,
            damaged: row.get(16)?,
            lost: row.get(17)?,
            withdrawn: row.get(18)?,
            restricted: row.get(19)?,
        },
        price: row.get::<_, Option<i64>>(20)?.map(Money),
        replacement_price: row.get::<_, Option<i64>>(21)?.map(Money),
        acquired_on: row.get(22)?,
        came_from: row.get(30)?,
        replacement_price_on: row.get(31)?,
        last_seen: row.get(23)?,
        lost_on: row.get(24)?,
        damaged_on: row.get(25)?,
        withdrawn_on: row.get(26)?,
        numbering: None,
        description: Description {
            classes: Vec::new(),
            statements,
        },
        identities: Vec::new(),
        issue: None,
        order_line: None,
        label_batches: Vec::new(),
        course_rules: Vec::new(),
        taken: Vec::new(),
        source: None,
    })
}

/// What was kept of `subject`, for its page (item 65).
pub(crate) fn described(
    connection: &Connection,
    subject: EntityRef,
) -> Result<Option<DescribedBlock>, StoreError> {
    if !is_described(connection, subject)? {
        return Ok(None);
    }
    let (block, at, by) = connection.query_row_cached(
        match subject.entity {
            EntityKind::Item => ITEM,
            _ => {
                "SELECT id, title, work_id, NULL, NULL, NULL, deleted_at, deleted_by
                 FROM deleted_instances WHERE id = ?1"
            }
        },
        params![subject.id],
        |row| {
            Ok((
                block(subject.entity, row)?,
                row.get(6)?,
                row.get::<_, Option<i64>>(7)?,
            ))
        },
    )?;
    let record = block.parent.filter(|_| subject.entity == EntityKind::Item);
    Ok(Some(DescribedBlock {
        at,
        by: login(connection, by)?,
        items: match subject.entity {
            EntityKind::Instance => items_of(connection, InstanceId(subject.id))?,
            _ => Vec::new(),
        },
        record: match record {
            Some(record) => Some(record_place(connection, record)?),
            None => None,
        },
        block,
    }))
}

/// Where `record`, of an Item of the bin, is.
fn record_place(connection: &Connection, record: EntityRef) -> Result<RecordPlace, StoreError> {
    if exists(
        connection,
        "SELECT 1 FROM instances WHERE id = ?1",
        record.id,
    )? {
        return Ok(RecordPlace::Catalog);
    }
    if is_described(connection, record)? {
        return Ok(RecordPlace::Described);
    }
    let deletion: Option<i64> = connection
        .query_row_cached(
            "SELECT audit_seq FROM deleted_instances
             WHERE id = ?1 AND image IS NOT NULL AND purged_at IS NULL",
            params![record.id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(deletion.map_or(RecordPlace::Gone, RecordPlace::Deletion))
}

/// Item `?1` of the bin, in the order [`block`] reads.
const ITEM: &str = "SELECT d.id, d.title, d.instance_id, coalesce(d.barcode, d.inventory_number),
                           d.call_number, b.name, d.deleted_at, d.deleted_by
                    FROM deleted_items d LEFT JOIN branches b ON b.id = d.home_branch
                    WHERE d.id = ?1";

fn block(kind: EntityKind, row: &Row<'_>) -> rusqlite::Result<BinBlock> {
    Ok(BinBlock {
        entity: entity(kind, row.get(0)?),
        title: row.get(1)?,
        parent: Some(entity(
            match kind {
                EntityKind::Item => EntityKind::Instance,
                _ => EntityKind::Work,
            },
            row.get(2)?,
        )),
        code: row.get(3)?,
        call_number: row.get(4)?,
        branch: row.get(5)?,
    })
}

/// The Items of `instance` in the bin, with or without an image, by number (item 64).
fn items_of(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Vec<DescribedItem>, StoreError> {
    let mut query = connection.prepare_cached(
        "SELECT d.id, d.title, d.instance_id, coalesce(d.barcode, d.inventory_number),
                d.call_number, b.name, d.deleted_at,
                d.image IS NULL AND d.deleted_by IS n.deleted_by
                AND unixepoch(n.deleted_at) - unixepoch(d.deleted_at) BETWEEN 0 AND 60
         FROM deleted_instances n JOIN deleted_items d ON d.instance_id = n.id
         LEFT JOIN branches b ON b.id = d.home_branch
         WHERE n.id = ?1 AND d.purged_at IS NULL ORDER BY d.id",
    )?;
    let rows = query.query_map(params![instance.0], |row| {
        Ok(DescribedItem {
            block: block(EntityKind::Item, row)?,
            at: row.get(6)?,
            with_record: row.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}
