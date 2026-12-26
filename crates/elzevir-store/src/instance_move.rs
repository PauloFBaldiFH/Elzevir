// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_instance` (docs/specs/catalog/moving.md, §4).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::instance_move::{EmptiedWork, InstanceMove, MoveWork, MovingInstance, Removed};
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{exists, record_changed, refused};
use crate::courses::lists::{Of, repoint};
use crate::instance_deletion::named_by;
use crate::interlibrary::not_ours;
use crate::record_bin::entity;
use crate::statements::kind_number;
use crate::{CommandFailed, StoreError, WriteTx};

/// Points the Instance to the destination Work and, when the move empties the source Work
/// and the screen asked for it, deletes that Work and its Hub left without Works (items 14
/// to 21).
pub(crate) fn move_instance(
    tx: &WriteTx<'_>,
    movement: &InstanceMove,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let stored: Option<(i64, i64)> = connection
        .query_row(
            "SELECT work_id, row_version FROM instances WHERE id = ?1",
            params![movement.instance.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((from, current)) = stored else {
        return Err(refused(CatalogRefusal::UnknownInstance(movement.instance)));
    };
    if current != movement.version {
        return Err(refused(CatalogRefusal::Stale {
            read: movement.version,
            current,
        }));
    }
    if from == movement.to.0 {
        return Err(refused(CatalogRefusal::InstanceAlreadyThere(movement.to)));
    }
    if !exists(
        connection,
        "SELECT 1 FROM works WHERE id = ?1",
        movement.to.0,
    )? {
        return Err(refused(CatalogRefusal::UnknownWork(movement.to)));
    }
    for block in [
        entity(EntityKind::Instance, movement.instance.0),
        entity(EntityKind::Work, movement.to.0),
    ] {
        if not_ours(connection, block)? {
            return Err(refused(CatalogRefusal::OfPartner));
        }
    }
    let from = WorkId(from);
    let emptied = !others_left(connection, from, movement.instance)?;
    connection
        .execute(
            "UPDATE instances SET work_id = ?2 WHERE id = ?1",
            params![movement.instance.0, movement.to.0],
        )
        .map_err(StoreError::from)?;
    let removed = if emptied && movement.emptied == EmptiedWork::Remove {
        if related(connection, from)? {
            return Err(refused(CatalogRefusal::WorkStillRelated(from)));
        }
        // The reading lists that ask for any edition of it follow its last edition.
        repoint(connection, &Of::Work(from.0), movement.to.0).map_err(StoreError::from)?;
        remove_work(tx, from)?
    } else {
        Removed::Nothing
    };
    record_changed(tx, movement.instance)?;
    Ok(CatalogOutput::InstanceMoved {
        instance: movement.instance,
        from,
        to: movement.to,
        removed,
    })
}

/// Whether the Work has an Instance other than this one.
fn others_left(
    connection: &Connection,
    work: WorkId,
    instance: InstanceId,
) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM instances WHERE work_id = ?1 AND id <> ?2",
            params![work.0, instance.0],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Whether another Work relates to this one, by a relation row or a statement whose
/// object is the Work (item 21).
fn related(connection: &Connection, work: WorkId) -> Result<bool, StoreError> {
    let itself = entity(EntityKind::Work, work.0);
    Ok(relating(connection, work, &|other| other == itself)?.is_some())
}

/// The first block that relates to `work`, by a relation row or a statement, other than the
/// ones that go in the same deletion, which `goes` tells (record-bin.md, item 24).
pub(crate) fn relating(
    connection: &Connection,
    work: WorkId,
    goes: &dyn Fn(EntityRef) -> bool,
) -> Result<Option<EntityRef>, StoreError> {
    let mut query = connection.prepare_cached(
        "SELECT work_id FROM work_relations WHERE related_work_id = ?1 ORDER BY work_id",
    )?;
    let mut rows = query.query(params![work.0])?;
    while let Some(row) = rows.next()? {
        let other = entity(EntityKind::Work, row.get(0)?);
        if !goes(other) {
            return Ok(Some(other));
        }
    }
    named_by(connection, entity(EntityKind::Work, work.0), goes)
}

/// Deletes the emptied Work, and its Hub when no other Work is left in it, each in the bin
/// first (item 15; record-bin.md, item 8). The Work's own rows cascade; its statements, classes and saved-list places are keyed by
/// kind and id, so they go by hand. Authorities stay: other Works share them.
fn remove_work(tx: &WriteTx<'_>, work: WorkId) -> Result<Removed, StoreError> {
    let connection = tx.connection();
    let hub: Option<i64> = connection.query_row(
        "SELECT hub_id FROM works WHERE id = ?1",
        params![work.0],
        |row| row.get(0),
    )?;
    take_works(tx, &[work])?;
    let Some(hub) = hub else {
        return Ok(Removed::Work);
    };
    if exists(connection, "SELECT 1 FROM works WHERE hub_id = ?1", hub)? {
        return Ok(Removed::Work);
    }
    take_hub(tx, HubId(hub))?;
    Ok(Removed::WorkAndHub(HubId(hub)))
}

/// Deletes Works without Instances, with their statements, classes and saved-list places, all
/// in the bin first. Works that relate to each other go together: each image is taken while
/// every relation is still there.
pub(crate) fn take_works(tx: &WriteTx<'_>, works: &[WorkId]) -> Result<(), StoreError> {
    let connection = tx.connection();
    for &work in works {
        crate::record_bin::keep_work(tx, work)?;
    }
    for work in works {
        connection.execute(
            "DELETE FROM work_relations WHERE work_id = ?1",
            params![work.0],
        )?;
    }
    for work in works {
        let head = format!("w{}", work.0);
        forget(connection, EntityKind::Work, work.0, &head)?;
        connection.execute("DELETE FROM works WHERE id = ?1", params![work.0])?;
    }
    Ok(())
}

/// Deletes a Hub without Works, as [`take_works`] does Works.
pub(crate) fn take_hub(tx: &WriteTx<'_>, hub: HubId) -> Result<(), StoreError> {
    let connection = tx.connection();
    crate::record_bin::keep_hub(tx, hub)?;
    forget(connection, EntityKind::Hub, hub.0, &format!("h{}", hub.0))?;
    connection.execute("DELETE FROM hubs WHERE id = ?1", params![hub.0])?;
    Ok(())
}

/// Deletes what names an entity by kind and id: its statements (with their nested
/// statements), its classes and its family in saved lists.
pub(crate) fn forget(
    connection: &Connection,
    kind: EntityKind,
    id: i64,
    head: &str,
) -> Result<(), StoreError> {
    forget_description(connection, kind, id)?;
    connection.execute(
        "DELETE FROM saved_list_families WHERE head = ?1",
        params![head],
    )?;
    Ok(())
}

/// Deletes an entity's statements (with their nested statements) and classes, which are
/// keyed by kind and id.
pub(crate) fn forget_description(
    connection: &Connection,
    kind: EntityKind,
    id: i64,
) -> Result<(), StoreError> {
    let kind = kind_number(kind);
    // Nested statements go with the one above them; asking for the first ones alone lets the
    // index of the subject answer, instead of a reading of the whole table.
    connection.execute(
        "DELETE FROM statements WHERE subject_kind = ?1 AND subject_id = ?2 AND parent IS NULL",
        params![kind, id],
    )?;
    connection.execute(
        "DELETE FROM entity_classes WHERE subject_kind = ?1 AND subject_id = ?2",
        params![kind, id],
    )?;
    Ok(())
}

/// Deletes a Work that has no Instance left and that no other Work relates to (item 21),
/// with its statements, classes and saved-list places, all in the bin first; its Hub stays,
/// even without Works (item-batches.md, item 32). Whether it went.
pub(crate) fn remove_lone_work(tx: &WriteTx<'_>, work: WorkId) -> Result<bool, StoreError> {
    let connection = tx.connection();
    if exists(
        connection,
        "SELECT 1 FROM instances WHERE work_id = ?1",
        work.0,
    )? || related(connection, work)?
    {
        return Ok(false);
    }
    take_works(tx, &[work])?;
    Ok(true)
}

/// The Instance as the move dialog shows it, with its Items and its Work (item 25).
pub(crate) fn moving_instance(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Option<MovingInstance>, StoreError> {
    let found = connection
        .query_row(
            "SELECT row_version, title, place, publisher, date, work_id,
                    (SELECT count(*) FROM items WHERE items.instance_id = instances.id),
                    NOT EXISTS (SELECT 1 FROM instances other
                                WHERE other.work_id = instances.work_id
                                  AND other.id <> instances.id)
             FROM instances WHERE id = ?1",
            params![instance.0],
            |row| {
                Ok((
                    MovingInstance {
                        instance,
                        version: row.get(0)?,
                        title: row.get(1)?,
                        place: row.get(2)?,
                        publisher: row.get(3)?,
                        date: row.get(4)?,
                        // A count is never negative.
                        items: usize::try_from(row.get::<_, i64>(6)?).unwrap_or_default(),
                        from: MoveWork {
                            id: WorkId(0),
                            title: String::new(),
                            agent: None,
                            family: FamilyHead::Work(WorkId(0)),
                        },
                        last: row.get(7)?,
                        related: false,
                    },
                    WorkId(row.get(5)?),
                ))
            },
        )
        .optional()?;
    let Some((mut moving, work)) = found else {
        return Ok(None);
    };
    let Some(from) = move_work(connection, work)? else {
        return Ok(None);
    };
    moving.from = from;
    moving.related = related(connection, work)?;
    Ok(Some(moving))
}

/// A Work's title and main agent (item 25).
pub(crate) fn move_work(
    connection: &Connection,
    work: WorkId,
) -> Result<Option<MoveWork>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT works.title,
                    (SELECT agents.heading FROM contributions
                     JOIN agents ON agents.id = contributions.agent_id
                     WHERE contributions.work_id = works.id
                     ORDER BY contributions.is_primary DESC, contributions.position LIMIT 1),
                    works.hub_id
             FROM works WHERE works.id = ?1",
            params![work.0],
            |row| {
                let hub: Option<i64> = row.get(2)?;
                Ok(MoveWork {
                    id: work,
                    agent: row.get(1)?,
                    family: hub.map_or(FamilyHead::Work(work), |hub| FamilyHead::Hub(HubId(hub))),
                    title: row.get(0)?,
                })
            },
        )
        .optional()
}
