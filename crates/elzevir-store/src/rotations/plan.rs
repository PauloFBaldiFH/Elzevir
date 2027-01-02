// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is on its rotation, and what its plan does with it at the desk
//! (docs/specs/circulation/rotation.md, items 6 to 14).

use elzevir_app::rotations::RotationId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkin::ReturnPolicy;
use elzevir_domain::rotation::{Next, Plan, Stage, StageId, Standing};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::cached::CachedStatements;

/// An Item on a rotation.
pub(super) struct Placed {
    /// The rotation.
    pub rotation: RotationId,
    /// Each stage becomes the home branch.
    pub changes_home: bool,
    /// The first stage follows the last one.
    pub starts_again: bool,
    /// Where the Item is on it.
    pub standing: Standing,
}

/// Reads [`Placed`] from `r.id, r.changes_home, r.starts_again, m.stage_id, m.since, m.longer`,
/// the first at `column`.
pub(super) fn placed(row: &Row<'_>, column: usize) -> rusqlite::Result<Placed> {
    Ok(Placed {
        rotation: RotationId(row.get(column)?),
        changes_home: row.get(column + 1)?,
        starts_again: row.get(column + 2)?,
        standing: Standing {
            stage: StageId(row.get(column + 3)?),
            since: day(row, column + 4)?,
            longer: row.get(column + 5)?,
        },
    })
}

/// A stored day.
fn day(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(column)?
        .map(|text| {
            text.parse().map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    column,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })
        })
        .transpose()
}

/// The stages of a rotation, in order.
pub(super) fn stages(
    connection: &Connection,
    rotation: RotationId,
) -> rusqlite::Result<Vec<Stage>> {
    connection
        .prepare_cached(
            "SELECT id, branch_id, days FROM rotation_stages
             WHERE rotation_id = ?1 ORDER BY position, id",
        )?
        .query_map([rotation.0], |row| {
            Ok(Stage {
                id: StageId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                days: row.get(2)?,
            })
        })?
        .collect()
}

/// The Item on its rotation; `None` when it is on none. With `moving`, only on one that is on,
/// in a library that has the module on (items 1 and 2).
pub(super) fn of_item(
    connection: &Connection,
    item: i64,
    moving: bool,
) -> rusqlite::Result<Option<Placed>> {
    connection
        .prepare_cached(
            "SELECT r.id, r.changes_home, r.starts_again, m.stage_id, m.since, m.longer
             FROM rotation_items m JOIN rotation_stages s ON s.id = m.stage_id
             JOIN rotations r ON r.id = s.rotation_id
             WHERE m.item_id = ?1
               AND (NOT ?2 OR r.is_on = 1 AND EXISTS
                    (SELECT 1 FROM module_settings WHERE module = 'rotation' AND is_on = 1))",
        )?
        .query_row(params![item, moving], |row| placed(row, 0))
        .optional()
}

/// What the plan of an Item does with it at a desk.
pub(crate) struct Planned {
    changes_home: bool,
    next: Next,
}

impl Planned {
    /// The days of the Item start here, which not even a hold puts off (item 8).
    pub(crate) const fn arrives(&self) -> bool {
        matches!(self.next, Next::Arrives)
    }
}

/// An Item read at a desk, as its plan needs it.
pub(crate) struct AtDesk {
    /// The Item.
    pub item: i64,
    /// The branch it belongs to.
    pub home: BranchId,
    /// The desk's branch.
    pub desk: BranchId,
    /// Today.
    pub today: Date,
}

/// What the plan of the Item read at the desk does, and the rule its return follows then; `None`
/// when it is on no rotation that is on, and the usual rule decides (items 12 and 13).
///
/// Koha: `C4::Circulation::AddReturn`, `Koha::StockRotationItem::investigate`
pub(crate) fn at_desk(
    connection: &Connection,
    at: &AtDesk,
    may_go: impl Fn(BranchId) -> rusqlite::Result<bool>,
) -> rusqlite::Result<Option<(ReturnPolicy, Planned)>> {
    let Some(placed) = of_item(connection, at.item, true)? else {
        return Ok(None);
    };
    let stages = stages(connection, placed.rotation)?;
    let plan = Plan {
        stages: &stages,
        starts_again: placed.starts_again,
    };
    let next = plan.next(&placed.standing, at.desk, at.today);
    let policy = match next {
        Next::Goes { stage, reason } if may_go(stage.branch)? => {
            ReturnPolicy::Rotates(stage.branch, reason)
        }
        Next::Ends if !placed.changes_home => ReturnPolicy::Home,
        // Also the Item that may not go to its next stage now.
        Next::Stays | Next::Arrives | Next::Goes { .. } | Next::Ends => ReturnPolicy::Stays,
    };
    Ok(Some((
        policy,
        Planned {
            changes_home: placed.changes_home,
            next,
        },
    )))
}

/// Writes what the plan did with the Item, which `left` for the branch of its next stage or
/// stayed at the desk.
pub(crate) fn follow(
    connection: &Connection,
    at: &AtDesk,
    planned: &Planned,
    left: bool,
) -> rusqlite::Result<()> {
    match planned.next {
        Next::Arrives => stand(connection, at.item, None, Some(at.today)),
        Next::Goes { stage, .. } if left || stage.branch == at.desk => {
            let since = (stage.branch == at.desk).then_some(at.today);
            stand(connection, at.item, Some(stage.id), since)?;
            if planned.changes_home {
                set_home(connection, at.item, stage.branch)?;
            }
            Ok(())
        }
        Next::Ends if left || planned.changes_home || at.home == at.desk => {
            take_out(connection, at.item).map(drop)
        }
        // A limit between branches keeps it here, and it stays due; or it did not leave for
        // its home yet.
        Next::Stays | Next::Goes { .. } | Next::Ends => Ok(()),
    }
}

/// The Item is at `stage`, or at the one it was, since a day or on its way.
pub(super) fn stand(
    connection: &Connection,
    item: i64,
    stage: Option<StageId>,
    since: Option<Date>,
) -> rusqlite::Result<()> {
    connection
        .execute_cached(
            "UPDATE rotation_items
             SET stage_id = coalesce(?2, stage_id), since = ?3, longer = 0 WHERE item_id = ?1",
            params![
                item,
                stage.map(|stage| stage.0),
                since.map(|day| day.to_string())
            ],
        )
        .map(drop)
}

/// The Item leaves its rotation; whether it was on one.
pub(super) fn take_out(connection: &Connection, item: i64) -> rusqlite::Result<bool> {
    connection
        .execute_cached("DELETE FROM rotation_items WHERE item_id = ?1", [item])
        .map(|gone| gone > 0)
}

/// The branch becomes the home of the Item, as Koha's `advance` always does.
pub(super) fn set_home(
    connection: &Connection,
    item: i64,
    branch: BranchId,
) -> rusqlite::Result<()> {
    let changed = connection.execute_cached(
        "UPDATE items SET home_branch = ?2, row_version = row_version + 1
         WHERE id = ?1 AND home_branch <> ?2",
        params![item, branch.0],
    )?;
    if changed > 0 {
        connection.execute_cached(
            "INSERT OR IGNORE INTO availability_changes (instance_id)
             SELECT instance_id FROM items WHERE id = ?1",
            [item],
        )?;
    }
    Ok(())
}
