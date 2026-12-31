// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_work` (docs/specs/catalog/moving.md, §5b).

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::listing::FamilyHead;
use elzevir_app::work_move::{EmptiedHub, LeftHub, MovingWork, WorkMove};
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::block_deletion::neighbor;
use crate::cached::CachedStatements;
use crate::catalog::{exists, refused};
use crate::instance_deletion::named_by;
use crate::instance_move::take_hub;
use crate::interlibrary::not_ours;
use crate::record_bin::entity;
use crate::statements::changed;
use crate::{CommandFailed, StoreError, WriteTx};

/// Puts the Work in the destination Hub, or in none, and deletes the Hub it leaves when the
/// move empties it and the screen asked for it (items 33 to 36).
pub(crate) fn move_work(
    tx: &WriteTx<'_>,
    movement: &WorkMove,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let WorkMove { work, to, .. } = *movement;
    let from = checked(connection, movement)?;
    let emptied = match from {
        Some(hub) if movement.emptied == EmptiedHub::Remove && last_of(connection, work, hub)? => {
            if kept_by(connection, hub)?.is_some() {
                return Err(refused(CatalogRefusal::HubStillNamed(hub)));
            }
            Some(hub)
        }
        _ => None,
    };
    set_hub(connection, work, to)?;
    let own = FamilyHead::Work(work);
    let family = to.map_or(own, FamilyHead::Hub);
    // A Work in no Hub is a family of its own, which it is no more in one (item 35).
    if from.is_none() {
        leave_places(connection, own, family)?;
    }
    if let Some(hub) = emptied {
        copy_places(connection, FamilyHead::Hub(hub), family)?;
        take_hub(tx, hub)?;
    }
    show_moved(tx, work, from)?;
    Ok(CatalogOutput::WorkMoved {
        work,
        from,
        to,
        removed: emptied.is_some(),
    })
}

/// The Hub the Work is in, when it can move (item 39).
fn checked(
    connection: &Connection,
    movement: &WorkMove,
) -> Result<Option<HubId>, CommandFailed<WriteRefusal>> {
    let stored: Option<(Option<i64>, i64)> = connection
        .query_row_cached(
            "SELECT hub_id, row_version FROM works WHERE id = ?1",
            params![movement.work.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((from, current)) = stored else {
        return Err(refused(CatalogRefusal::UnknownWork(movement.work)));
    };
    if current != movement.version {
        return Err(refused(CatalogRefusal::Stale {
            read: movement.version,
            current,
        }));
    }
    let from = from.map(HubId);
    if from == movement.to {
        return Err(refused(CatalogRefusal::WorkAlreadyThere));
    }
    if let Some(to) = movement.to
        && !exists(connection, "SELECT 1 FROM hubs WHERE id = ?1", to.0)?
    {
        return Err(refused(CatalogRefusal::UnknownHub(to)));
    }
    if not_ours(connection, entity(EntityKind::Work, movement.work.0))? {
        return Err(refused(CatalogRefusal::OfPartner));
    }
    Ok(from)
}

pub(crate) fn set_hub(
    connection: &Connection,
    work: WorkId,
    hub: Option<HubId>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE works SET hub_id = ?2 WHERE id = ?1 AND hub_id IS NOT ?2",
        params![work.0, hub.map(|hub| hub.0)],
    )?;
    Ok(())
}

/// Whether the Hub has no Work other than this one.
fn last_of(connection: &Connection, work: WorkId, hub: HubId) -> Result<bool, StoreError> {
    Ok(connection
        .query_row_cached(
            "SELECT 1 FROM works WHERE hub_id = ?1 AND id <> ?2 LIMIT 1",
            params![hub.0, work.0],
            |_| Ok(()),
        )
        .optional()?
        .is_none())
}

/// A block other than the Hub itself that links to it.
fn kept_by(connection: &Connection, hub: HubId) -> Result<Option<EntityRef>, StoreError> {
    let itself = entity(EntityKind::Hub, hub.0);
    named_by(connection, itself, &|by| by == itself)
}

/// Puts the family `to` in every saved list where `from` is.
fn copy_places(
    connection: &Connection,
    from: FamilyHead,
    to: FamilyHead,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "INSERT OR IGNORE INTO saved_list_families (list_id, head, added)
         SELECT list_id, ?2, added FROM saved_list_families WHERE head = ?1",
        params![from.name(), to.name()],
    )?;
    Ok(())
}

/// Gives the places of the family `from`, which is one no more, to the family `to`.
pub(crate) fn leave_places(
    connection: &Connection,
    from: FamilyHead,
    to: FamilyHead,
) -> Result<(), StoreError> {
    copy_places(connection, from, to)?;
    connection.execute_cached(
        "DELETE FROM saved_list_families WHERE head = ?1",
        params![from.name()],
    )?;
    Ok(())
}

/// Raises the version of the Work, of the Hub it left and of the one it is in, and of their
/// other Works, whose pages show it (item 36); the Hubs.
pub(crate) fn show_moved(
    tx: &WriteTx<'_>,
    work: WorkId,
    left: Option<HubId>,
) -> Result<Vec<HubId>, StoreError> {
    let connection = tx.connection();
    let joined: Option<i64> = connection.query_row_cached(
        "SELECT hub_id FROM works WHERE id = ?1",
        params![work.0],
        |row| row.get(0),
    )?;
    let mut hubs = Vec::new();
    let mut works = BTreeSet::from([work.0]);
    for hub in left.into_iter().chain(joined.map(HubId)) {
        if hubs.contains(&hub) || !exists(connection, "SELECT 1 FROM hubs WHERE id = ?1", hub.0)? {
            continue;
        }
        changed(tx, entity(EntityKind::Hub, hub.0))?;
        hubs.push(hub);
        let mut others = connection.prepare_cached("SELECT id FROM works WHERE hub_id = ?1")?;
        for other in others.query_map(params![hub.0], |row| row.get(0))? {
            works.insert(other?);
        }
    }
    for other in works {
        changed(tx, entity(EntityKind::Work, other))?;
    }
    Ok(hubs)
}

/// The Work as the dialog that moves it shows it, with its Hub (item 42).
pub(crate) fn moving_work(
    connection: &Connection,
    work: WorkId,
) -> Result<Option<MovingWork>, StoreError> {
    let Some(named) = crate::instance_move::move_work(connection, work)? else {
        return Ok(None);
    };
    let version = connection.query_row_cached(
        "SELECT row_version FROM works WHERE id = ?1",
        params![work.0],
        |row| row.get(0),
    )?;
    let from = match named.family {
        FamilyHead::Hub(hub) => Some(LeftHub {
            hub,
            title: neighbor(connection, entity(EntityKind::Hub, hub.0))?.title,
            last: last_of(connection, work, hub)?,
            kept_by: kept_by(connection, hub)?
                .map(|by| neighbor(connection, by))
                .transpose()?,
        }),
        FamilyHead::Work(_) => None,
    };
    Ok(Some(MovingWork {
        work,
        version,
        title: named.title,
        agent: named.agent,
        from,
    }))
}
