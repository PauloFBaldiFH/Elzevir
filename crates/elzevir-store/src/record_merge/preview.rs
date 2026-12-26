// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screen reads before a merge (docs/specs/catalog/record-merge.md, section 8). It
//! writes nothing; the counts are of the rows the command moves.

use elzevir_app::block_deletion::Emptied;
use elzevir_app::entity_image::WorkImage;
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_merge::WorkConflict;
use elzevir_app::record_merge::{Hindrance, MergePreview, Moves, Pair, Side, work_conflicts};
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, Params, params};

use super::titles::{hub, work};
use super::{deposited, naming, record, related};
use crate::StoreError;
use crate::cached::CachedStatements;
use crate::instance_deletion::named_by;
use crate::instance_move::relating;
use crate::interlibrary::not_ours;
use crate::record_bin::{hub_now, instance_now, work_now};
use crate::statements::current_version;

/// The preview of merging `absorbed` into `kept`; `None` when there is nothing to compare.
pub(crate) fn preview(
    connection: &Connection,
    kept: EntityRef,
    absorbed: EntityRef,
) -> Result<Option<MergePreview>, StoreError> {
    if kept == absorbed || kept.entity != absorbed.entity {
        return Ok(None);
    }
    for block in [kept, absorbed] {
        if current_version(connection, block)?.is_none() {
            return Ok(None);
        }
    }
    let mut read = match kept.entity {
        EntityKind::Item => return Ok(None),
        EntityKind::Instance => {
            instances(connection, InstanceId(kept.id), InstanceId(absorbed.id))?
        }
        EntityKind::Work => works(connection, WorkId(kept.id), WorkId(absorbed.id))?,
        EntityKind::Hub => hubs(connection, HubId(kept.id), HubId(absorbed.id))?,
    };
    if read.pair.is_too_much() {
        read.hindrances.push(Hindrance::TooMuch);
    }
    read.names = read
        .pair
        .names()
        .into_iter()
        .map(|named| {
            let title = crate::block_deletion::neighbor(connection, named)?.title;
            Ok((named, title))
        })
        .collect::<Result<_, StoreError>>()?;
    Ok(Some(read))
}

fn read(pair: Pair, moves: Moves) -> MergePreview {
    MergePreview {
        pair,
        names: Vec::new(),
        moves,
        queue: Vec::new(),
        emptied: Vec::new(),
        hindrances: Vec::new(),
    }
}

fn count(connection: &Connection, sql: &str, params: impl Params) -> Result<usize, StoreError> {
    let found: i64 = connection.query_row_cached(sql, params, |row| row.get(0))?;
    Ok(usize::try_from(found).unwrap_or_default())
}

fn instances(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<MergePreview, StoreError> {
    let of = |sql: &str| count(connection, sql, params![absorbed.0]);
    let both = |sql: &str| count(connection, sql, params![absorbed.0, kept.0]);
    let moves = Moves {
        items: of("SELECT count(*) FROM items WHERE instance_id = ?1")?,
        holds: of("SELECT count(*) FROM holds WHERE instance_id = ?1")?,
        subscriptions: of("SELECT count(*) FROM subscriptions WHERE instance_id = ?1")?,
        order_lines: of("SELECT count(*) FROM order_lines WHERE instance_id = ?1")?,
        suggestions: of("SELECT count(*) FROM suggestions WHERE instance_id = ?1")?,
        lists: both(
            "SELECT count(*) FROM record_list_entries WHERE instance_id = ?1
             AND list_id NOT IN (SELECT list_id FROM record_list_entries WHERE instance_id = ?2)",
        )?,
        covers: both(
            "SELECT (SELECT count(*) FROM covers WHERE instance_id = ?1)
                 + (SELECT count(*) FROM cover_links WHERE instance_id = ?1
                    AND NOT EXISTS (SELECT 1 FROM covers WHERE instance_id = ?2)
                    AND NOT EXISTS (SELECT 1 FROM cover_links WHERE instance_id = ?2))",
        )?,
        deposits: of("SELECT count(*) FROM repo_deposits WHERE instance_id = ?1")?,
        named: others_naming(connection, record(absorbed))?.len(),
        ..Moves::default()
    };
    let pair = Pair::instances(
        instance_now(connection, kept)?,
        instance_now(connection, absorbed)?,
    );
    let mut read = read(pair, moves);
    if read.moves.holds > 0 {
        read.queue = queue_after(connection, kept, absorbed)?;
    }
    read.emptied = crate::block_deletion::emptied_by(connection, record(absorbed))?;
    if related(connection, kept, absorbed)? {
        read.hindrances.push(Hindrance::Related);
    }
    if not_ours(connection, record(kept))? || not_ours(connection, record(absorbed))? {
        read.hindrances.push(Hindrance::OfPartner);
    }
    if deposited(connection, kept)? && deposited(connection, absorbed)? {
        read.hindrances.push(Hindrance::BothDeposited);
    }
    Ok(read)
}

/// The queue as [`super::moving::holds_to_kept`] leaves it: by the date each hold was
/// placed, without the ones waiting for pickup or in transit.
fn queue_after(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<Vec<Side>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT instance_id = ?1 FROM holds
             WHERE instance_id IN (?1, ?2) AND found IS NULL ORDER BY placed_on, id",
        )?
        .query_map(params![kept.0, absorbed.0], |row| {
            Ok(if row.get(0)? {
                Side::Kept
            } else {
                Side::Absorbed
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The entities but itself with a statement that names `named`.
fn others_naming(connection: &Connection, named: EntityRef) -> Result<Vec<EntityRef>, StoreError> {
    let mut naming = naming(connection, named)?;
    naming.retain(|by| *by != named);
    Ok(naming)
}

fn works(
    connection: &Connection,
    kept: WorkId,
    absorbed: WorkId,
) -> Result<MergePreview, StoreError> {
    let (stays, goes) = (work_now(connection, kept)?, work_now(connection, absorbed)?);
    let mut named = others_naming(connection, work(absorbed))?;
    for by in super::moving::numbers(
        connection,
        "SELECT DISTINCT work_id FROM work_relations WHERE related_work_id = ?1",
        params![absorbed.0],
    )? {
        if !named.contains(&work(WorkId(by))) {
            named.push(work(WorkId(by)));
        }
    }
    // A Work in a Hub is in a list by the Hub.
    let family = stays
        .hub
        .or(goes.hub)
        .map_or(FamilyHead::Work(kept), FamilyHead::Hub);
    let moves = Moves {
        instances: count(
            connection,
            "SELECT count(*) FROM instances WHERE work_id = ?1",
            params![absorbed.0],
        )?,
        lists: lists(connection, FamilyHead::Work(absorbed), family)?,
        named: named.len(),
        ..Moves::default()
    };
    let emptied = hubs_left(connection, &stays, &goes)?;
    let mut hindrances = Vec::new();
    if not_ours(connection, work(kept))? || not_ours(connection, work(absorbed))? {
        hindrances.push(Hindrance::OfPartner);
    }
    for (one, other) in [(kept, absorbed), (absorbed, kept)] {
        let not_one = |by: EntityRef| by != work(one);
        if relating(connection, other, &not_one)?.is_some() {
            hindrances.push(Hindrance::Related);
            break;
        }
    }
    Ok(MergePreview {
        emptied,
        hindrances,
        ..read(Pair::works(stays, goes), moves)
    })
}

/// Of two Works in two Hubs, each Hub that has no other Work: it is left empty when the
/// other one is chosen.
fn hubs_left(
    connection: &Connection,
    kept: &WorkImage,
    absorbed: &WorkImage,
) -> Result<Vec<Emptied>, StoreError> {
    if !work_conflicts(kept, absorbed).contains(&WorkConflict::Hub) {
        return Ok(Vec::new());
    }
    let mut left = Vec::new();
    for image in [kept, absorbed] {
        let Some(id) = image.hub else { continue };
        let others = count(
            connection,
            "SELECT count(*) FROM works WHERE hub_id = ?1 AND id <> ?2",
            params![id.0, image.id.0],
        )?;
        if others > 0 {
            continue;
        }
        let goes = |by: EntityRef| by == hub(id) || by == work(absorbed.id);
        let kept_by = named_by(connection, hub(id), &goes)?
            .map(|by| crate::block_deletion::neighbor(connection, by))
            .transpose()?;
        left.push(Emptied {
            block: hub(id),
            title: crate::block_deletion::neighbor(connection, hub(id))?.title,
            kept_by,
        });
    }
    Ok(left)
}

/// The saved lists that have `goes` and not `stays`.
fn lists(
    connection: &Connection,
    goes: FamilyHead,
    stays: FamilyHead,
) -> Result<usize, StoreError> {
    count(
        connection,
        "SELECT count(*) FROM saved_list_families WHERE head = ?1
         AND list_id NOT IN (SELECT list_id FROM saved_list_families WHERE head = ?2)",
        params![goes.name(), stays.name()],
    )
}

fn hubs(connection: &Connection, kept: HubId, absorbed: HubId) -> Result<MergePreview, StoreError> {
    let named = others_naming(connection, hub(absorbed))?;
    let moves = Moves {
        works: count(
            connection,
            "SELECT count(*) FROM works WHERE hub_id = ?1",
            params![absorbed.0],
        )?,
        lists: lists(connection, FamilyHead::Hub(absorbed), FamilyHead::Hub(kept))?,
        named: named.len(),
        ..Moves::default()
    };
    let pair = Pair::hubs(hub_now(connection, kept)?, hub_now(connection, absorbed)?);
    let mut read = read(pair, moves);
    if named.contains(&hub(kept)) || naming(connection, hub(kept))?.contains(&hub(absorbed)) {
        read.hindrances.push(Hindrance::Related);
    }
    Ok(read)
}
