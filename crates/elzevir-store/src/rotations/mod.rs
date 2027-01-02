// SPDX-License-Identifier: GPL-3.0-or-later
//! Rotations of Items among branches, on SQLite (docs/specs/circulation/rotation.md).

pub(crate) mod limits;
mod plan;
mod read;

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::rotations::{
    DueItem, MAX_ROTATIONS, RotatingItem, Rotation, RotationCommand, RotationDetails,
    RotationError, RotationId, RotationOutput, RotationPage, RotationRefusal, Rotations,
    SentOnPlan, StageEntry,
};
use elzevir_app::staff::StaffId;
use elzevir_app::transfers::TransferWhy;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::hold::HoldItem;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::rotation::{MoveReason, Next, Plan, Stage, StageId};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::holds::{CheckinItem, hold_at_checkin};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

pub(crate) use plan::{AtDesk, Planned, at_desk, follow};
pub(crate) use read::in_use;

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: RotationRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Rotation(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// The reason stored with a move of a rotation.
pub(crate) const fn reason(why: MoveReason) -> &'static str {
    match why {
        MoveReason::DaysOver => TransferWhy::NextStage.stored(),
        MoveReason::OutOfPlace => TransferWhy::ToStage.stored(),
    }
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &RotationCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    let output = match command.checked().map_err(refused)? {
        RotationCommand::Add(details) => RotationOutput::Rotation(add(db, &details)?),
        RotationCommand::Change {
            rotation,
            row_version,
            details,
        } => {
            version(db, rotation, row_version)?;
            change(db, rotation, &details)?
        }
        RotationCommand::Switch {
            rotation,
            row_version,
            on,
        } => {
            version(db, rotation, row_version)?;
            switch(db, rotation, on)?
        }
        RotationCommand::SetStages {
            rotation,
            row_version,
            stages,
        } => {
            version(db, rotation, row_version)?;
            set_stages(db, rotation, &stages)?;
            touched(db, rotation)?
        }
        RotationCommand::Remove {
            rotation,
            row_version,
        } => {
            version(db, rotation, row_version)?;
            db.execute_cached("DELETE FROM rotations WHERE id = ?1", [rotation.0])
                .map_err(storage)?;
            RotationOutput::Rotation(rotation)
        }
        RotationCommand::AddItems {
            rotation,
            barcodes,
            today,
        } => add_items(db, rotation, &barcodes, today)?,
        RotationCommand::RemoveItems { rotation, items } => remove_items(db, rotation, &items)?,
        RotationCommand::KeepLonger {
            rotation,
            item,
            today,
        } => keep_longer(db, rotation, item, today)?,
        RotationCommand::Send { from, items, at } => {
            RotationOutput::Sent(send(db, (from, &at), &items, &tx.circulation_policy()?)?)
        }
    };
    Ok(WriteOutput::Rotation(output))
}

/// The rotation is there and nobody changed it since the person read it.
fn version(db: &Connection, rotation: RotationId, read: i64) -> Result<(), Failed> {
    let kept: Option<i64> = db
        .prepare_cached("SELECT row_version FROM rotations WHERE id = ?1")
        .and_then(|mut query| query.query_row([rotation.0], |row| row.get(0)).optional())
        .map_err(storage)?;
    match kept {
        None => Err(refused(RotationRefusal::UnknownRotation)),
        Some(kept) if kept != read => Err(refused(RotationRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// The rotation was changed.
fn touched(db: &Connection, rotation: RotationId) -> Result<RotationOutput, Failed> {
    db.execute_cached(
        "UPDATE rotations SET row_version = row_version + 1 WHERE id = ?1",
        [rotation.0],
    )
    .map_err(storage)?;
    Ok(RotationOutput::Rotation(rotation))
}

/// Another rotation has the name.
fn name_free(db: &Connection, name: &str, but: Option<RotationId>) -> Result<(), Failed> {
    let register = "SELECT id, name FROM rotations";
    let own = but.map(|rotation| rotation.0);
    let taken = crate::names::taken(db, register, [], name, own).map_err(storage)?;
    if taken {
        Err(refused(RotationRefusal::NameTaken))
    } else {
        Ok(())
    }
}

fn add(db: &Connection, details: &RotationDetails) -> Result<RotationId, Failed> {
    let kept: i64 = db
        .query_row("SELECT count(*) FROM rotations", [], |row| row.get(0))
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_ROTATIONS) {
        return Err(refused(RotationRefusal::TooManyRotations));
    }
    name_free(db, &details.name, None)?;
    db.execute_cached(
        "INSERT INTO rotations (name, note, starts_again, changes_home) VALUES (?1, ?2, ?3, ?4)",
        params![
            details.name,
            details.note,
            details.starts_again,
            details.changes_home
        ],
    )
    .map_err(storage)?;
    Ok(RotationId(db.last_insert_rowid()))
}

fn change(
    db: &Connection,
    rotation: RotationId,
    details: &RotationDetails,
) -> Result<RotationOutput, Failed> {
    name_free(db, &details.name, Some(rotation))?;
    db.execute_cached(
        "UPDATE rotations SET name = ?2, note = ?3, starts_again = ?4, changes_home = ?5
         WHERE id = ?1",
        params![
            rotation.0,
            details.name,
            details.note,
            details.starts_again,
            details.changes_home
        ],
    )
    .map_err(storage)?;
    touched(db, rotation)
}

fn switch(db: &Connection, rotation: RotationId, on: bool) -> Result<RotationOutput, Failed> {
    if on && plan::stages(db, rotation).map_err(storage)?.is_empty() {
        return Err(refused(RotationRefusal::NoStage));
    }
    db.execute_cached(
        "UPDATE rotations SET is_on = ?2 WHERE id = ?1",
        params![rotation.0, on],
    )
    .map_err(storage)?;
    touched(db, rotation)
}

/// Leaves the rotation with these stages. One that has Items is not taken out (item 15).
fn set_stages(db: &Connection, rotation: RotationId, entries: &[StageEntry]) -> Result<(), Failed> {
    let unknown = || refused(RotationRefusal::UnknownStage);
    let mut before: BTreeSet<i64> = plan::stages(db, rotation)
        .map_err(storage)?
        .iter()
        .map(|stage| stage.id.0)
        .collect();
    if entries.is_empty() && is_on(db, rotation)? {
        return Err(refused(RotationRefusal::NoStage));
    }
    for (entry, position) in entries.iter().zip(1_i64..) {
        let written = if let Some(id) = entry.id {
            if !before.remove(&id) {
                return Err(unknown());
            }
            db.execute_cached(
                "UPDATE rotation_stages SET position = ?2, branch_id = b.id, days = ?4
                 FROM branches b WHERE rotation_stages.id = ?1 AND b.id = ?3",
                params![id, position, entry.branch.0, entry.days],
            )
        } else {
            db.execute_cached(
                "INSERT INTO rotation_stages (rotation_id, position, branch_id, days)
                 SELECT ?1, ?2, id, ?4 FROM branches WHERE id = ?3",
                params![rotation.0, position, entry.branch.0, entry.days],
            )
        };
        if written.map_err(storage)? == 0 {
            return Err(unknown());
        }
    }
    for gone in before {
        let (branch, items): (String, i64) = db
            .prepare_cached(
                "SELECT b.name, (SELECT count(*) FROM rotation_items m WHERE m.stage_id = s.id)
                 FROM rotation_stages s JOIN branches b ON b.id = s.branch_id WHERE s.id = ?1",
            )
            .and_then(|mut query| query.query_row([gone], |row| Ok((row.get(0)?, row.get(1)?))))
            .map_err(storage)?;
        if items > 0 {
            return Err(refused(RotationRefusal::StageInUse {
                branch,
                items: u64::try_from(items).unwrap_or_default(),
            }));
        }
        db.execute_cached("DELETE FROM rotation_stages WHERE id = ?1", [gone])
            .map_err(storage)?;
    }
    Ok(())
}

fn is_on(db: &Connection, rotation: RotationId) -> Result<bool, Failed> {
    db.prepare_cached("SELECT 1 FROM rotations WHERE id = ?1 AND is_on = 1")
        .and_then(|mut query| query.exists([rotation.0]))
        .map_err(storage)
}

/// Adds Items at the first stage (item 5). One already on this rotation stays where it is.
fn add_items(
    db: &Connection,
    rotation: RotationId,
    barcodes: &[String],
    today: Date,
) -> Result<RotationOutput, Failed> {
    exists(db, rotation)?;
    let first = first_stage(db, rotation)?;
    let (mut items, mut unknown) = (Vec::new(), Vec::new());
    for barcode in barcodes {
        let scanned = crate::policy::scanned_barcode(db, barcode).map_err(storage)?;
        let found: Option<i64> = db
            .prepare_cached("SELECT id FROM items WHERE barcode = ?1")
            .and_then(|mut query| query.query_row([scanned], |row| row.get(0)).optional())
            .map_err(storage)?;
        let Some(item) = found else {
            unknown.push(barcode.clone());
            continue;
        };
        items.push(ItemId(item));
        let on = plan::of_item(db, item, false).map_err(storage)?;
        if on.is_some_and(|on| on.rotation == rotation) {
            continue;
        }
        place(db, item, &first, today)?;
    }
    items.sort_unstable();
    items.dedup();
    Ok(RotationOutput::Added { items, unknown })
}

/// The stage where a rotation begins.
fn first_stage(db: &Connection, rotation: RotationId) -> Result<Stage, Failed> {
    (plan::stages(db, rotation)
        .map_err(storage)?
        .first()
        .copied())
    .ok_or_else(|| refused(RotationRefusal::NoStage))
}

/// Puts an Item at the stage `first`, where it is from `today` when it is there now.
fn place(db: &Connection, item: i64, first: &Stage, today: Date) -> Result<(), Failed> {
    db.execute_cached(
        "INSERT INTO rotation_items (item_id, stage_id, since)
         SELECT i.id, ?2, CASE WHEN i.holding_branch = ?3
             AND NOT EXISTS (SELECT 1 FROM transfers t
                             WHERE t.item_id = i.id AND t.arrived_at IS NULL)
             THEN ?4 END
         FROM items i WHERE i.id = ?1
         ON CONFLICT (item_id) DO UPDATE
         SET stage_id = excluded.stage_id, since = excluded.since, longer = 0",
        params![item, first.id.0, first.branch.0, today.to_string()],
    )
    .map_err(storage)?;
    Ok(())
}

/// The rotation called `name`, when it has a stage.
pub(crate) fn named(db: &Connection, name: &str) -> rusqlite::Result<Option<RotationId>> {
    db.prepare_cached(
        "SELECT r.id FROM rotations r WHERE r.name = ?1
         AND EXISTS (SELECT 1 FROM rotation_stages s WHERE s.rotation_id = r.id)",
    )?
    .query_row([name], |row| row.get(0).map(RotationId))
    .optional()
}

/// Puts an Item that was just made on `rotation`, at its first stage.
///
/// Koha: `Koha::StockRotationRota::add_item`
pub(crate) fn start(
    db: &Connection,
    rotation: RotationId,
    item: i64,
    today: Date,
) -> Result<(), Failed> {
    place(db, item, &first_stage(db, rotation)?, today)
}

fn exists(db: &Connection, rotation: RotationId) -> Result<(), Failed> {
    let known = db
        .prepare_cached("SELECT 1 FROM rotations WHERE id = ?1")
        .and_then(|mut query| query.exists([rotation.0]))
        .map_err(storage)?;
    if known {
        Ok(())
    } else {
        Err(refused(RotationRefusal::UnknownRotation))
    }
}

fn remove_items(
    db: &Connection,
    rotation: RotationId,
    items: &[ItemId],
) -> Result<RotationOutput, Failed> {
    exists(db, rotation)?;
    let mut removed = Vec::new();
    for item in items {
        let on = plan::of_item(db, item.0, false).map_err(storage)?;
        if on.is_some_and(|on| on.rotation == rotation)
            && plan::take_out(db, item.0).map_err(storage)?
        {
            removed.push(*item);
        }
    }
    if removed.is_empty() {
        return Err(refused(RotationRefusal::NotOnIt));
    }
    Ok(RotationOutput::Removed(removed))
}

/// Item 14. An Item on its way to the next stage comes back to the one it left.
///
/// Koha: `Koha::StockRotationItem::toggle_indemand`
fn keep_longer(
    db: &Connection,
    rotation: RotationId,
    item: ItemId,
    today: Date,
) -> Result<RotationOutput, Failed> {
    let on = plan::of_item(db, item.0, false)
        .map_err(storage)?
        .filter(|on| on.rotation == rotation)
        .ok_or_else(|| refused(RotationRefusal::NotOnIt))?;
    let stages = plan::stages(db, rotation).map_err(storage)?;
    let plan = Plan {
        stages: &stages,
        starts_again: on.starts_again,
    };
    let leaving = on.standing.since.is_none();
    if leaving && !on_its_way(db, item).map_err(storage)? {
        return Err(refused(RotationRefusal::NotArrived));
    }
    let after = plan
        .kept_longer(&on.standing, today)
        .ok_or_else(|| refused(RotationRefusal::NotArrived))?;
    if leaving {
        db.execute_cached(
            "DELETE FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
            [item.0],
        )
        .map_err(storage)?;
        if let Some(stage) = plan.stage(after.stage).filter(|_| on.changes_home) {
            plan::set_home(db, item.0, stage.branch).map_err(storage)?;
        }
    }
    db.execute_cached(
        "UPDATE rotation_items SET stage_id = ?2, since = ?3, longer = ?4 WHERE item_id = ?1",
        params![
            item.0,
            after.stage.0,
            after.since.map(|day| day.to_string()),
            after.longer
        ],
    )
    .map_err(storage)?;
    Ok(RotationOutput::Kept(item))
}

/// Whether the Item left for the next stage of its rotation and did not arrive.
fn on_its_way(db: &Connection, item: ItemId) -> rusqlite::Result<bool> {
    db.prepare_cached(
        "SELECT 1 FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL AND reason = ?2",
    )?
    .exists(params![item.0, TransferWhy::NextStage.stored()])
}

/// Sends the Items that are still due (item 11).
fn send(
    db: &Connection,
    (from, at): (BranchId, &Zoned),
    items: &[ItemId],
    policy: &CirculationPolicy,
) -> Result<SentOnPlan, Failed> {
    let mut done = SentOnPlan::default();
    let mut rotations = BTreeSet::new();
    for item in items {
        let (rotation, went) = send_one(db, (from, at), *item, policy).map_err(storage)?;
        match went {
            Went::Changed => done.changed += 1,
            Went::Held => done.held += 1,
            Went::Barred => done.barred += 1,
            Went::Away => done.sent.push(*item),
            Went::Nowhere => done.stayed.push(*item),
        }
        rotations.extend(rotation);
    }
    done.rotations = rotations.into_iter().collect();
    Ok(done)
}

/// What became of an Item that was to be sent.
enum Went {
    /// It is not due any more, or is not there.
    Changed,
    /// A hold waits for it.
    Held,
    /// A limit between branches keeps it.
    Barred,
    /// It left.
    Away,
    /// It goes on to a stage here, or its plan ended here.
    Nowhere,
}

/// One Item, and its rotation when something was written.
fn send_one(
    db: &Connection,
    (from, at): (BranchId, &Zoned),
    item: ItemId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<(Option<RotationId>, Went)> {
    let changed = Ok((None, Went::Changed));
    let Some(on) = plan::of_item(db, item.0, true)? else {
        return changed;
    };
    if !read::stands_at(db, item, from)? {
        return changed;
    }
    let today = at.date();
    let stages = plan::stages(db, on.rotation)?;
    let plan = Plan {
        stages: &stages,
        starts_again: on.starts_again,
    };
    let home = read::home(db, item)?;
    let (to, why) = match plan.next(&on.standing, from, today) {
        Next::Stays | Next::Arrives => return changed,
        Next::Goes { stage, reason } => (stage.branch, Some((stage.id, reason))),
        Next::Ends if on.changes_home => (from, None),
        Next::Ends => (home, None),
    };
    let found = crate::returns::item_with_id(db, item.0, today)?;
    if crate::transfers::blocked(db, found.policy, from, to)? {
        return Ok((None, Went::Barred));
    }
    if to != from && wanted(db, &found, (from, today), policy)? {
        return Ok((None, Went::Held));
    }
    match why {
        Some((stage, _)) => stand(db, item, stage, (to == from).then_some(today))?,
        None => {
            plan::take_out(db, item.0)?;
        }
    }
    if why.is_some() && on.changes_home {
        plan::set_home(db, item.0, to)?;
    }
    if to == from {
        return Ok((Some(on.rotation), Went::Nowhere));
    }
    let why = why.map_or(TransferWhy::ToHome.stored(), |(_, why)| reason(why));
    db.execute_cached(
        "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![item.0, from.0, to.0, why, at.to_string()],
    )?;
    Ok((Some(on.rotation), Went::Away))
}

fn stand(
    db: &Connection,
    item: ItemId,
    stage: StageId,
    since: Option<Date>,
) -> rusqlite::Result<()> {
    plan::stand(db, item.0, Some(stage), since)
}

/// Whether a hold would take the Item if it were read at the desk (item 12).
fn wanted(
    db: &Connection,
    item: &crate::returns::Item,
    (from, today): (BranchId, Date),
    policy: &CirculationPolicy,
) -> rusqlite::Result<bool> {
    let rules = crate::circulation_rules::read_rules(db)?;
    let at_desk = CheckinItem {
        item: HoldItem {
            id: ItemId(item.id),
            home: item.home,
            holding: from,
            policy: item.policy,
        },
        instance: item.instance,
    };
    let days = (today, policy.holds_counted_until(today));
    hold_at_checkin(db, &rules, &at_desk, (days, policy)).map(|hold| hold.is_some())
}

fn unavailable(error: impl std::fmt::Display) -> RotationError {
    RotationError::Unavailable(error.to_string())
}

impl Rotations for ElzevirStore {
    fn rotations(&self) -> Result<Vec<Rotation>, RotationError> {
        self.readers().read(read::rotations).map_err(unavailable)
    }

    fn rotating(
        &self,
        rotation: RotationId,
        offset: usize,
    ) -> Result<RotationPage<RotatingItem>, RotationError> {
        self.readers()
            .read(|connection| read::rotating(connection, rotation, offset))
            .map_err(unavailable)
    }

    fn to_send(
        &self,
        branch: BranchId,
        today: Date,
        offset: usize,
    ) -> Result<RotationPage<DueItem>, RotationError> {
        self.readers()
            .read(|connection| read::to_send(connection, (branch, today), offset))
            .map_err(unavailable)
    }

    fn change_rotations(
        &self,
        actor: StaffId,
        command: RotationCommand,
    ) -> Result<RotationOutput, RotationError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Rotation(command))
            .map_err(|error| match error {
                SubmitError::Busy => RotationError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Rotation(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Rotation(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(RotationError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
