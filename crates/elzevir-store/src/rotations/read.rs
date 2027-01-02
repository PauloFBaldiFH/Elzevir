// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the rotations, the Items on them and those a branch is to send.

use std::collections::BTreeMap;

use elzevir_app::rotations::{
    DueItem, DueMove, ROTATION_PAGE_SIZE, RotatingItem, Rotation, RotationDetails, RotationId,
    RotationPage, StageSeen,
};
use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::rotation::{Next, Plan, Stage, StageId};
use jiff::civil::Date;
use rusqlite::{Connection, Row, params};

use super::plan::{Placed, placed, stages};

/// An Item `i` on a rotation: what [`item`] reads, and then what [`placed`] does.
const ITEM: &str = "SELECT i.id, i.barcode, n.title, i.call_number, p.name, b.name,
        EXISTS (SELECT 1 FROM transfers t WHERE t.item_id = i.id AND t.arrived_at IS NULL),
        EXISTS (SELECT 1 FROM loans l WHERE l.item_id = i.id),
        r.id, r.changes_home, r.starts_again, m.stage_id, m.since, m.longer,
        r.name, i.policy_id, h.name
     FROM rotation_items m
     JOIN rotation_stages s ON s.id = m.stage_id
     JOIN rotations r ON r.id = s.rotation_id
     JOIN items i ON i.id = m.item_id
     JOIN instances n ON n.id = i.instance_id
     JOIN branches b ON b.id = i.holding_branch
     JOIN branches h ON h.id = i.home_branch
     LEFT JOIN sublocations p ON p.id = i.sublocation_id";

/// What keeps an Item off the list of a branch (item 10): nobody finds it on the shelf, or
/// somebody waits for it.
const ON_THE_SHELF: &str = "i.lost = 0 AND i.withdrawn = 0
     AND NOT EXISTS (SELECT 1 FROM items_out o WHERE o.item_id = i.id)
     AND NOT EXISTS (SELECT 1 FROM transfers t WHERE t.item_id = i.id AND t.arrived_at IS NULL)
     AND NOT EXISTS (SELECT 1 FROM holds w WHERE w.item_id = i.id AND w.found IS NOT NULL)";

/// The rotations that move, in a library that has the module on.
const MOVING: &str = "r.is_on = 1
     AND EXISTS (SELECT 1 FROM module_settings WHERE module = 'rotation' AND is_on = 1)";

/// An Item, and where it is on its rotation.
fn item(row: &Row<'_>) -> rusqlite::Result<(RotatingItem, Placed)> {
    let on = placed(row, 8)?;
    Ok((
        RotatingItem {
            item: ItemId(row.get(0)?),
            barcode: row.get(1)?,
            title: row.get(2)?,
            call_number: row.get(3)?,
            location: row.get(4)?,
            stage: on.standing.stage,
            stands_at: row.get(5)?,
            travels: row.get(6)?,
            on_loan: row.get(7)?,
            since: on.standing.since,
            leaves_on: None,
            longer: on.standing.longer,
        },
        on,
    ))
}

/// The rotations, by name, each with its stages.
pub(super) fn rotations(connection: &Connection) -> rusqlite::Result<Vec<Rotation>> {
    let mut seen: BTreeMap<i64, Vec<StageSeen>> = BTreeMap::new();
    let mut statement = connection.prepare_cached(
        "SELECT s.rotation_id, s.id, s.branch_id, s.days, b.name,
                (SELECT count(*) FROM rotation_items m WHERE m.stage_id = s.id)
         FROM rotation_stages s JOIN branches b ON b.id = s.branch_id
         ORDER BY s.rotation_id, s.position, s.id",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        seen.entry(row.get(0)?).or_default().push(StageSeen {
            stage: Stage {
                id: StageId(row.get(1)?),
                branch: BranchId(row.get(2)?),
                days: row.get(3)?,
            },
            branch_name: row.get(4)?,
            items: u64::try_from(row.get::<_, i64>(5)?).unwrap_or_default(),
        });
    }
    connection
        .prepare_cached(
            "SELECT id, row_version, name, note, starts_again, changes_home, is_on
             FROM rotations ORDER BY name COLLATE NAMES, id",
        )?
        .query_map([], |row| {
            let id = row.get(0)?;
            Ok(Rotation {
                id: RotationId(id),
                row_version: row.get(1)?,
                details: RotationDetails {
                    name: row.get(2)?,
                    note: row.get(3)?,
                    starts_again: row.get(4)?,
                    changes_home: row.get(5)?,
                },
                on: row.get(6)?,
                stages: seen.remove(&id).unwrap_or_default(),
            })
        })?
        .collect()
}

/// A page of the Items on a rotation.
pub(super) fn rotating(
    connection: &Connection,
    rotation: RotationId,
    offset: usize,
) -> rusqlite::Result<RotationPage<RotatingItem>> {
    let total: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM rotation_items m JOIN rotation_stages s ON s.id = m.stage_id
             WHERE s.rotation_id = ?1",
        )?
        .query_row([rotation.0], |row| row.get(0))?;
    let stages = stages(connection, rotation)?;
    let bound = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    let rows = connection
        .prepare_cached(&format!(
            "{ITEM} WHERE r.id = ?1 ORDER BY s.position, n.title, i.id LIMIT ?2 OFFSET ?3"
        ))?
        .query_map(
            params![rotation.0, bound(ROTATION_PAGE_SIZE), bound(offset)],
            |row| {
                let (mut item, on) = item(row)?;
                let plan = Plan {
                    stages: &stages,
                    starts_again: on.starts_again,
                };
                item.leaves_on = plan.leaves_on(&on.standing);
                Ok(item)
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(RotationPage {
        rows,
        total: usize::try_from(total).unwrap_or_default(),
    })
}

/// The plans of every rotation, and the names of the branches.
struct Plans {
    stages: BTreeMap<RotationId, Vec<Stage>>,
    names: BTreeMap<BranchId, String>,
}

impl Plans {
    fn read(connection: &Connection) -> rusqlite::Result<Self> {
        let mut plans = Self {
            stages: BTreeMap::new(),
            names: BTreeMap::new(),
        };
        for rotation in rotations(connection)? {
            let stages = rotation.stages.iter().map(|seen| seen.stage).collect();
            for seen in rotation.stages {
                plans.names.insert(seen.stage.branch, seen.branch_name);
            }
            plans.stages.insert(rotation.id, stages);
        }
        Ok(plans)
    }

    fn next(&self, on: &Placed, place: BranchId, today: Date) -> Next {
        let stages = self.stages.get(&on.rotation).map_or(&[][..], Vec::as_slice);
        let plan = Plan {
            stages,
            starts_again: on.starts_again,
        };
        plan.next(&on.standing, place, today)
    }
}

/// A page of the Items that stand at the branch and are due, in the order of the shelves.
pub(super) fn to_send(
    connection: &Connection,
    (branch, today): (BranchId, Date),
    offset: usize,
) -> rusqlite::Result<RotationPage<DueItem>> {
    let plans = Plans::read(connection)?;
    let mut statement = connection.prepare_cached(&format!(
        "{ITEM} WHERE i.holding_branch = ?1 AND {ON_THE_SHELF} AND {MOVING}
         ORDER BY p.name COLLATE NAMES, i.call_number, n.title, i.id"
    ))?;
    let mut rows = statement.query([branch.0])?;
    let (mut page, mut total) = (Vec::new(), 0);
    while let Some(row) = rows.next()? {
        let (item, on) = item(row)?;
        let (to, goes) = match plans.next(&on, branch, today) {
            Next::Stays | Next::Arrives => continue,
            Next::Goes { stage, reason } => (
                stage.branch,
                DueMove::Stage {
                    branch: plans.names.get(&stage.branch).cloned().unwrap_or_default(),
                    why: reason,
                },
            ),
            Next::Ends => match home(connection, item.item)? {
                home if on.changes_home || home == branch => (branch, DueMove::Nowhere),
                home => (
                    home,
                    DueMove::Home {
                        branch: row.get(16)?,
                    },
                ),
            },
        };
        total += 1;
        if total <= offset || page.len() == ROTATION_PAGE_SIZE {
            continue;
        }
        let policy = PolicyId(row.get(15)?);
        page.push(DueItem {
            item,
            rotation: on.rotation,
            rotation_name: row.get(14)?,
            goes,
            barred: crate::transfers::blocked(connection, policy, branch, to)?,
        });
    }
    Ok(RotationPage { rows: page, total })
}

/// The branch an Item belongs to.
pub(super) fn home(connection: &Connection, item: ItemId) -> rusqlite::Result<BranchId> {
    connection
        .prepare_cached("SELECT home_branch FROM items WHERE id = ?1")?
        .query_row([item.0], |row| row.get(0).map(BranchId))
}

/// Whether the Item stands on the shelf of the branch, where nobody waits for it.
pub(super) fn stands_at(
    connection: &Connection,
    item: ItemId,
    branch: BranchId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(&format!(
            "SELECT 1 FROM items i WHERE i.id = ?1 AND i.holding_branch = ?2 AND {ON_THE_SHELF}"
        ))?
        .exists([item.0, branch.0])
}

/// How many Items are on the rotations that are on.
pub(crate) fn in_use(connection: &Connection) -> rusqlite::Result<u64> {
    connection.query_row(
        "SELECT count(*) FROM rotation_items m JOIN rotation_stages s ON s.id = m.stage_id
         JOIN rotations r ON r.id = s.rotation_id WHERE r.is_on = 1",
        [],
        |row| Ok(u64::try_from(row.get::<_, i64>(0)?).unwrap_or_default()),
    )
}
