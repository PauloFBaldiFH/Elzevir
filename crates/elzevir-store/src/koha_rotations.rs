// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_rotations`: the rotations of Koha and its limits of Items by library
//! (docs/specs/circulation/rotation.md, items 25 and 26).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{
    KohaItemLimit, KohaRotation, KohaRotationsBatch, KohaRotationsMigrated,
};
use elzevir_app::rotations::{MAX_ROTATIONS, MAX_STAGES};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError, WriteTx};

/// Adds what is not here yet, so that a second run adds nothing.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    batch: &KohaRotationsBatch,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let mut done = KohaRotationsMigrated::default();
    for rotation in &batch.rotations {
        add_rotation(tx.connection(), rotation, batch.today, &mut done)?;
    }
    for limit in &batch.limits {
        add_limit(tx.connection(), limit, &mut done)?;
    }
    Ok(WriteOutput::KohaRotationsBrought(done))
}

/// The branch of each stage, those that did not come among them.
fn branches(
    connection: &Connection,
    rotation: &KohaRotation,
) -> Result<Vec<Option<i64>>, StoreError> {
    (rotation.stages.iter().take(MAX_STAGES))
        .map(|stage| by_code(connection, Coded::Branch, &stage.branch))
        .collect()
}

/// A rotation, known by its name, with each stage as the home branch of its Items, as in Koha.
/// Another part of it finds it here and only adds its Items.
fn add_rotation(
    connection: &Connection,
    rotation: &KohaRotation,
    today: Date,
    done: &mut KohaRotationsMigrated,
) -> Result<(), StoreError> {
    let branches = branches(connection, rotation)?;
    let known: Option<i64> = connection
        .prepare_cached("SELECT id FROM rotations WHERE name = ?1")?
        .query_row([&rotation.name], |row| row.get(0))
        .optional()?;
    let id = if let Some(id) = known {
        id
    } else {
        let kept: i64 =
            connection.query_row("SELECT count(*) FROM rotations", [], |row| row.get(0))?;
        if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_ROTATIONS)
            || branches.iter().all(Option::is_none)
        {
            done.rotations_left += 1;
            done.items_left += rotation.items.len();
            return Ok(());
        }
        done.rotations += 1;
        done.stages_left += rotation.stages.len() - branches.iter().flatten().count();
        add_plan(connection, rotation, &branches)?
    };
    let stages: Vec<(i64, i64)> = connection
        .prepare_cached(
            "SELECT id, branch_id FROM rotation_stages WHERE rotation_id = ?1
             ORDER BY position, id",
        )?
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for item in &rotation.items {
        let stage = placed(&branches, item.stage).and_then(|at| stages.get(at));
        let found = crate::koha_circulation::item(connection, &item.item)?;
        let (Some((stage, branch)), Ok(found)) = (stage, found) else {
            done.items_left += 1;
            continue;
        };
        // One with no move that arrived stands at its stage since the switch, or is on its way.
        done.items += connection.execute_cached(
            "INSERT OR IGNORE INTO rotation_items (item_id, stage_id, since, longer)
             SELECT i.id, ?2, CASE
                 WHEN EXISTS (SELECT 1 FROM transfers t WHERE t.item_id = i.id
                              AND t.arrived_at IS NULL) THEN NULL
                 WHEN i.holding_branch = ?3 THEN coalesce(?4, ?5)
                 ELSE ?4 END, ?6
             FROM items i WHERE i.id = ?1",
            params![
                found,
                stage,
                branch,
                item.since.map(|day| day.to_string()),
                today.to_string(),
                item.longer
            ],
        )?;
    }
    Ok(())
}

/// The place, among the stages that came, of the one at `stage` in Koha.
fn placed(branches: &[Option<i64>], stage: usize) -> Option<usize> {
    branches.get(stage)?.as_ref()?;
    Some(branches.iter().take(stage).flatten().count())
}

/// The rotation with its stages; its number.
fn add_plan(
    connection: &Connection,
    rotation: &KohaRotation,
    branches: &[Option<i64>],
) -> Result<i64, StoreError> {
    connection.execute_cached(
        "INSERT INTO rotations (name, note, starts_again, changes_home, is_on)
         VALUES (?1, ?2, ?3, 1, ?4)",
        params![
            rotation.name,
            rotation.note,
            rotation.starts_again,
            rotation.on
        ],
    )?;
    let id = connection.last_insert_rowid();
    let came = (rotation.stages.iter().zip(branches))
        .filter_map(|(stage, branch)| branch.map(|branch| (stage.days, branch)));
    for ((days, branch), position) in came.zip(1_i64..) {
        connection.execute_cached(
            "INSERT INTO rotation_stages (rotation_id, position, branch_id, days)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, position, branch, days],
        )?;
    }
    Ok(id)
}

/// A limit of an item type, which is a policy here, at a branch.
fn add_limit(
    connection: &Connection,
    limit: &KohaItemLimit,
    done: &mut KohaRotationsMigrated,
) -> Result<(), StoreError> {
    let policy = by_code(connection, Coded::Policy, &limit.item_type)?;
    let branch = by_code(connection, Coded::Branch, &limit.branch)?;
    let (Some(policy), Some(branch)) = (policy, branch) else {
        done.limits_left += 1;
        return Ok(());
    };
    done.limits += connection.execute_cached(
        "INSERT OR IGNORE INTO item_limits (policy_id, branch_id, most) VALUES (?1, ?2, ?3)",
        params![policy, branch, limit.most],
    )?;
    Ok(())
}
