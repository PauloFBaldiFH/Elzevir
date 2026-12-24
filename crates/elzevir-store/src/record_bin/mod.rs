// SPDX-License-Identifier: GPL-3.0-or-later
//! The bin of the catalog: every deletion of a Hub, Work, Instance or Item puts its image
//! here first, and `catalog.restore` brings it back (docs/specs/catalog/record-bin.md;
//! ADR 0026).

mod described;
mod fitting;
mod image;
mod kept_saves;
mod listing;
mod purge;
mod renaming;
mod restore;
mod undo;

use elzevir_app::entity_image::{EntityImage, HubImage, InstanceImage, WorkImage};
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, params};

pub(crate) use described::described;
pub(crate) use kept_saves::{kept_save, last_save};
pub(crate) use listing::{deletion, deletions, past_deletions};
pub(crate) use purge::purge_deletion;
pub(crate) use restore::{bring_back, restore, restore_deletion};
pub(crate) use undo::{ItemsBack, before, keep, undo_save, write_instance, write_work};

use crate::cached::CachedStatements;
use crate::catalog::ReadFailure;
use crate::{StoreError, WriteTx};

/// The columns the bin adds to tables that were there before it, each with its table.
const COLUMNS: [(&str, &str, &str); 9] = [
    (
        "deleted_instances",
        "image",
        "ALTER TABLE deleted_instances ADD COLUMN image TEXT
             CHECK (image IS NULL OR json_valid(image));",
    ),
    (
        "deleted_instances",
        "audit_seq",
        "ALTER TABLE deleted_instances ADD COLUMN audit_seq INTEGER;",
    ),
    (
        "deleted_instances",
        "was_hidden",
        "ALTER TABLE deleted_instances ADD COLUMN was_hidden INTEGER NOT NULL DEFAULT 0
             CHECK (was_hidden IN (0, 1));",
    ),
    (
        "deleted_instances",
        "purged_at",
        "ALTER TABLE deleted_instances ADD COLUMN purged_at TEXT;",
    ),
    (
        "deleted_items",
        "image",
        "ALTER TABLE deleted_items ADD COLUMN image TEXT
             CHECK (image IS NULL OR json_valid(image));",
    ),
    (
        "deleted_items",
        "audit_seq",
        "ALTER TABLE deleted_items ADD COLUMN audit_seq INTEGER;",
    ),
    (
        "deleted_items",
        "purged_at",
        "ALTER TABLE deleted_items ADD COLUMN purged_at TEXT;",
    ),
    // How many days the bin keeps an image before it is listed for review, 0 for ever; empty
    // for the default. The library chooses it on the screen of slice 3 (item 20).
    (
        "catalog_settings",
        "bin_days",
        "ALTER TABLE catalog_settings ADD COLUMN bin_days INTEGER
             CHECK (bin_days IS NULL OR bin_days BETWEEN 0 AND 36500);",
    ),
    // Whether what is past the period is purged without a person (ADR 0026, choice 1).
    (
        "catalog_settings",
        "bin_auto_purge",
        "ALTER TABLE catalog_settings ADD COLUMN bin_auto_purge INTEGER NOT NULL DEFAULT 0
             CHECK (bin_auto_purge IN (0, 1));",
    ),
];

/// Adds the columns of the bin that are missing, and says which of the Instances deleted
/// before it were hidden from the OPAC, read from their MARCXML (item 6).
pub(crate) fn add_columns(connection: &Connection) -> Result<(), StoreError> {
    let mut hidden_added = false;
    for (table, column, sql) in COLUMNS {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
            hidden_added |= column == "was_hidden";
        }
    }
    if !hidden_added {
        return Ok(());
    }
    let mut deleted = connection.prepare("SELECT id, marcxml FROM deleted_instances")?;
    let mut rows = deleted.query([])?;
    let mut hide =
        connection.prepare("UPDATE deleted_instances SET was_hidden = 1 WHERE id = ?1")?;
    while let Some(row) = rows.next()? {
        let marcxml: String = row.get(1)?;
        if elzevir_app::marc_mapping::marcxml_opac_hidden(&marcxml) {
            hide.execute(params![row.get::<_, i64>(0)?])?;
        }
    }
    Ok(())
}

/// Whether `instance` left the catalog while the OPAC showed it (item 57).
pub(crate) fn withdrawn(connection: &Connection, instance: InstanceId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM deleted_instances WHERE id = ?1 AND was_hidden = 0")?
        .exists(params![instance.0])
}

/// Which table of the bin keeps `kind`.
const fn table(kind: EntityKind) -> &'static str {
    match kind {
        EntityKind::Hub => "deleted_hubs",
        EntityKind::Work => "deleted_works",
        EntityKind::Instance => "deleted_instances",
        EntityKind::Item => "deleted_items",
    }
}

fn unread(error: ReadFailure) -> StoreError {
    match error {
        ReadFailure::Store(error) => error,
        ReadFailure::Sql(error) => error.into(),
        ReadFailure::UnknownCode { .. } => StoreError::Sqlite(error.to_string()),
    }
}

/// The image of `instance`, which is in the catalog.
pub(crate) fn instance_now(
    connection: &Connection,
    instance: InstanceId,
) -> Result<InstanceImage, StoreError> {
    image::instance(connection, instance).map_err(unread)
}

/// The image of `work`, which is in the catalog.
pub(crate) fn work_now(connection: &Connection, work: WorkId) -> Result<WorkImage, StoreError> {
    image::work(connection, work).map_err(unread)
}

/// What `block`, a Work or an Instance in the catalog, says of itself; of an Instance,
/// without where it came from, its covers and its places in lists. `None` for another kind.
pub(crate) fn image_now(
    connection: &Connection,
    block: EntityRef,
) -> Result<Option<EntityImage>, StoreError> {
    Ok(match block.entity {
        EntityKind::Work => Some(EntityImage::Work(Box::new(work_now(
            connection,
            WorkId(block.id),
        )?))),
        EntityKind::Instance => Some(EntityImage::Instance(Box::new(
            image::described_instance(connection, InstanceId(block.id)).map_err(unread)?,
        ))),
        EntityKind::Hub | EntityKind::Item => None,
    })
}

/// The whole image of `block`, which is in the catalog.
pub(crate) fn whole_now(
    connection: &Connection,
    block: EntityRef,
) -> Result<EntityImage, StoreError> {
    Ok(match block.entity {
        EntityKind::Hub => EntityImage::Hub(hub_now(connection, HubId(block.id))?),
        EntityKind::Work => EntityImage::Work(Box::new(work_now(connection, WorkId(block.id))?)),
        EntityKind::Instance => {
            EntityImage::Instance(Box::new(instance_now(connection, InstanceId(block.id))?))
        }
        EntityKind::Item => EntityImage::Item(Box::new(image::item(connection, ItemId(block.id))?)),
    })
}

/// The image of `hub`, which is in the catalog.
pub(crate) fn hub_now(connection: &Connection, hub: HubId) -> Result<HubImage, StoreError> {
    image::hub(connection, hub)
}

/// Puts `hub` in the bin, still in the catalog, with its image.
pub(crate) fn keep_hub(tx: &WriteTx<'_>, hub: HubId) -> Result<(), StoreError> {
    let image = EntityImage::Hub(image::hub(tx.connection(), hub)?).encode()?;
    keep_titled(tx, EntityKind::Hub, hub.0, Some(&image))
}

/// Keeps only the number of `hub`, which its Works leave on purpose (item 8).
pub(crate) fn keep_hub_number(tx: &WriteTx<'_>, hub: HubId) -> Result<(), StoreError> {
    keep_titled(tx, EntityKind::Hub, hub.0, None)
}

/// Puts `work` in the bin, still in the catalog, with its image.
pub(crate) fn keep_work(tx: &WriteTx<'_>, work: WorkId) -> Result<(), StoreError> {
    let image = work_now(tx.connection(), work)?;
    let image = EntityImage::Work(Box::new(image)).encode()?;
    keep_titled(tx, EntityKind::Work, work.0, Some(&image))
}

/// Keeps a Hub or a Work, which has only its title beside the image.
fn keep_titled(
    tx: &WriteTx<'_>,
    kind: EntityKind,
    id: i64,
    image: Option<&str>,
) -> Result<(), StoreError> {
    let sql = if kind == EntityKind::Hub {
        "INSERT INTO deleted_hubs (id, title, image, audit_seq, deleted_at, deleted_by)
         SELECT id, title, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?4
         FROM hubs WHERE id = ?1"
    } else {
        "INSERT INTO deleted_works (id, title, image, audit_seq, deleted_at, deleted_by)
         SELECT id, title, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?4
         FROM works WHERE id = ?1"
    };
    tx.connection()
        .execute_cached(sql, params![id, image, tx.audit_seq(), tx.actor()])?;
    Ok(())
}

/// Puts `instance` in the bin, still in the catalog, with its image, its MARC as exported
/// and the bytes its image describes (items 3 and 6).
pub(crate) fn keep_instance(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    marcxml: &str,
) -> Result<(), StoreError> {
    let connection = tx.connection();
    let image = image::instance(connection, instance).map_err(unread)?;
    let image = EntityImage::Instance(Box::new(image)).encode()?;
    connection.execute_cached(
        // The time is the database's, in UTC, as for a deleted Item.
        "INSERT INTO deleted_instances (id, work_id, title, marcxml, deleted_at, deleted_by,
                                        image, audit_seq, was_hidden)
         SELECT id, work_id, title, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5,
                EXISTS (SELECT 1 FROM opac_hidden_instances WHERE id = ?1)
                OR EXISTS (SELECT 1 FROM opac_record_changes
                           WHERE instance_id = ?1 AND was_hidden = 1)
         FROM instances WHERE id = ?1",
        params![instance.0, marcxml, tx.actor(), image, tx.audit_seq()],
    )?;
    connection.execute_cached(
        "INSERT INTO deleted_instance_files (instance_id, role, position, content)
         SELECT instance_id, 'picture', position, image FROM covers WHERE instance_id = ?1
         UNION ALL
         SELECT instance_id, 'thumbnail', position, thumbnail FROM covers WHERE instance_id = ?1
         UNION ALL
         SELECT instance_id, 'source', 0, record FROM source_records WHERE instance_id = ?1
         UNION ALL
         SELECT instance_id, 'original', 0, original FROM original_records
         WHERE instance_id = ?1",
        params![instance.0],
    )?;
    Ok(())
}

/// Puts `item` in the bin, still in the catalog, with its image, its columns, its
/// statements and the title of its Instance (item 6).
pub(crate) fn keep_item(tx: &WriteTx<'_>, item: ItemId) -> Result<(), StoreError> {
    let connection = tx.connection();
    let image = image::item(connection, item)?;
    let statements = serde_json::to_string(&image.description.statements)?;
    let image = EntityImage::Item(Box::new(image)).encode()?;
    connection.execute_cached(
        // The time is the database's, in UTC, as the audit log keeps it.
        "INSERT INTO deleted_items (
             id, instance_id, title, barcode, inventory_number, home_branch,
             holding_branch, policy_id, call_number, copy_number, sublocation_id,
             collection_id, not_for_loan, damaged, lost, withdrawn, restricted,
             price_cents, replacement_price_cents, acquired_on, last_seen, lost_on,
             damaged_on, withdrawn_on, statements, deleted_at, deleted_by, image, audit_seq)
         SELECT i.id, i.instance_id, n.title, i.barcode, i.inventory_number,
                i.home_branch, i.holding_branch, i.policy_id, i.call_number,
                i.copy_number, i.sublocation_id, i.collection_id, i.not_for_loan,
                i.damaged, i.lost, i.withdrawn, i.restricted, i.price_cents,
                i.replacement_price_cents, i.acquired_on, i.last_seen, i.lost_on,
                i.damaged_on, i.withdrawn_on, ?2,
                strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3, ?4, ?5
         FROM items i JOIN instances n ON n.id = i.instance_id
         WHERE i.id = ?1",
        params![item.0, statements, tx.actor(), image, tx.audit_seq()],
    )?;
    Ok(())
}

/// The reference to `id` as a `kind`.
pub(crate) const fn entity(kind: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity: kind, id }
}
