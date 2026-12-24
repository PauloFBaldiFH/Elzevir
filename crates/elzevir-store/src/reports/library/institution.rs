// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports of the institution and their groups (docs/specs/operations/reports.md, "Reports
//! of the institution").

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::institution::{
    Group, GroupChange, GroupId, InstitutionReport, MOST_REPORTS, ReportRefusal, Shelf, group_name,
};
use elzevir_app::reports::search_text;
use elzevir_app::reports::studio::Draft;
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

use super::{listed, report_access};
use crate::{CommandFailed, StoreError, WriteTx};

/// Brings the reports of a database from before the institution had any. A schema that a test
/// rewound may have them already.
pub(crate) fn migrate(connection: &Connection) -> rusqlite::Result<()> {
    let done: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('report_definitions') WHERE name = 'group_id')",
        [],
        |row| row.get(0),
    )?;
    if !done {
        connection.execute_batch(include_str!("../../institution_reports.sql"))?;
    }
    // The History of a report begins with the revisions that the log says were of it. The log
    // of a first revision does not say which report it made.
    connection.execute(
        "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
         SELECT ?1, json_extract(command, '$.report_id'), seq FROM audit_log
          WHERE kind = 'reports.save' AND json_extract(command, '$.report_id') > 0",
        [AuditEntity::Report.number()],
    )?;
    Ok(())
}

/// Every report of the institution this account may open, by shelf and by title.
pub(in crate::reports) fn list(
    db: &Connection,
    account: StaffId,
    sql: bool,
) -> rusqlite::Result<Vec<InstitutionReport>> {
    let mut reports = listed(db, account, None, sql, MOST_REPORTS)?;
    let place = |name: &str| (search_text(name), name.to_owned());
    reports.sort_by_cached_key(|report| {
        let shelf = report.shelf.as_ref().map(|shelf| {
            let subgroup = shelf.subgroup.as_deref().map(place);
            (place(&shelf.group), subgroup)
        });
        (shelf, place(&report.saved.1))
    });
    Ok(reports)
}

/// Every group and, after each, its subgroups.
pub(in crate::reports) fn groups(db: &Connection) -> rusqlite::Result<Vec<Group>> {
    let mut groups: Vec<(Option<String>, Group)> = db
        .prepare(
            "SELECT g.id, g.parent, g.name, p.name,
                    (SELECT count(*) FROM report_definitions d WHERE d.group_id = g.id)
                    + (SELECT count(*) FROM report_groups s
                         JOIN report_definitions d ON d.group_id = s.id WHERE s.parent = g.id)
             FROM report_groups g LEFT JOIN report_groups p ON p.id = g.parent",
        )?
        .query_map([], |row| {
            let group = Group {
                id: GroupId(row.get(0)?),
                parent: row.get::<_, Option<i64>>(1)?.map(GroupId),
                name: row.get(2)?,
                reports: crate::reports::count(row.get(4)?),
            };
            Ok((row.get(3)?, group))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let place = |name: &str| (search_text(name), name.to_owned());
    groups.sort_by_cached_key(|(parent, group)| match parent {
        Some(parent) => (place(parent), Some(place(&group.name))),
        None => (place(&group.name), None),
    });
    Ok(groups.into_iter().map(|(_, group)| group).collect())
}

/// The group with this name in this place, letter case aside.
fn named(
    db: &Connection,
    parent: Option<i64>,
    name: &str,
) -> rusqlite::Result<Option<(i64, String)>> {
    let same = name.to_lowercase();
    let groups: Vec<(i64, String)> = db
        .prepare_cached("SELECT id, name FROM report_groups WHERE parent IS ?1 ORDER BY id")?
        .query_map([parent], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(groups
        .into_iter()
        .find(|(_, name)| name.to_lowercase() == same))
}

fn named_or_new(db: &Connection, parent: Option<i64>, name: &str) -> rusqlite::Result<i64> {
    if let Some((id, _)) = named(db, parent, name)? {
        return Ok(id);
    }
    db.execute(
        "INSERT INTO report_groups (parent, name) VALUES (?1, ?2)",
        params![parent, name],
    )?;
    Ok(db.last_insert_rowid())
}

/// The number of a shelf, whose groups are created when nobody used them before.
fn shelf_id(
    db: &Connection,
    shelf: Option<&Shelf>,
) -> Result<Option<i64>, CommandFailed<WriteRefusal>> {
    let Some(shelf) = shelf else {
        return Ok(None);
    };
    let fits = |name: &str| group_name(name).as_deref() == Some(name);
    if !fits(&shelf.group) || !shelf.subgroup.as_deref().is_none_or(fits) {
        return Err(refused());
    }
    let group = named_or_new(db, None, &shelf.group).map_err(StoreError::from)?;
    Ok(Some(match &shelf.subgroup {
        Some(subgroup) => named_or_new(db, Some(group), subgroup).map_err(StoreError::from)?,
        None => group,
    }))
}

const fn refused() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::ReportRevision)
}

/// Refuses a change that started from another revision, and says who saved the last one.
pub(super) fn is_last(
    db: &Connection,
    head: &Draft,
    revision: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if head.revision == revision {
        return Ok(());
    }
    let (by, at) = db
        .query_row(
            "SELECT a.login, r.saved_at FROM report_revisions r
             LEFT JOIN staff_accounts a ON a.id = r.saved_by
             WHERE r.report_id = ?1 AND r.revision = ?2",
            [head.id, head.revision],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(StoreError::from)?;
    Err(CommandFailed::Rejected(
        ReportRefusal::Behind { by, at }.into(),
    ))
}

/// Refuses a title that another report of the same place has.
pub(super) fn is_free(
    db: &Connection,
    owner: Option<StaffId>,
    id: i64,
    name: &str,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let taken: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM report_definitions
              WHERE owner IS ?1 AND name = ?2 AND id <> ?3)",
            params![owner.map(|owner| owner.0), name, id],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if taken {
        return Err(CommandFailed::Rejected(ReportRefusal::Taken.into()));
    }
    Ok(())
}

/// Refuses one more report where there are already `most`.
pub(super) fn has_room(
    db: &Connection,
    owner: Option<StaffId>,
    most: usize,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let kept: i64 = db
        .query_row(
            "SELECT count(*) FROM report_definitions WHERE owner IS ?1",
            [owner.map(|owner| owner.0)],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if crate::reports::count(kept) >= most as u64 {
        return Err(CommandFailed::Rejected(ReportRefusal::Full { most }.into()));
    }
    Ok(())
}

/// The owner gives the report away: its copies in the hands of others go, and so does the
/// category, which was the owner's own.
pub(super) fn give(
    db: &Connection,
    head: &Draft,
    name: &str,
    shelf: Option<&Shelf>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if !super::fits(name) {
        return Err(refused());
    }
    is_free(db, None, head.id, name)?;
    has_room(db, None, MOST_REPORTS)?;
    let shelf = shelf_id(db, shelf)?;
    db.execute(
        "UPDATE report_definitions SET owner = NULL, name = ?2, group_id = ?3 WHERE id = ?1",
        params![head.id, name, shelf],
    )
    .map_err(StoreError::from)?;
    for own in [
        "DELETE FROM report_shares WHERE report_id = ?1",
        "DELETE FROM report_categories WHERE report_id = ?1",
    ] {
        db.execute(own, [head.id]).map_err(StoreError::from)?;
    }
    Ok(())
}

/// Puts a report of the institution on a shelf.
pub(super) fn shelve(
    db: &Connection,
    id: i64,
    shelf: Option<&Shelf>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let shelf = shelf_id(db, shelf)?;
    db.execute(
        "UPDATE report_definitions SET group_id = ?2 WHERE id = ?1 AND owner IS NULL",
        params![id, shelf],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

/// Removes a report of the institution with its revisions.
pub(super) fn remove(
    db: &Connection,
    head: &Draft,
    name: &str,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if head.name != name {
        return Err(refused());
    }
    db.execute(
        "DELETE FROM report_definitions WHERE id = ?1 AND owner IS NULL",
        [head.id],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

pub(crate) fn change_group(
    tx: &WriteTx<'_>,
    by: StaffId,
    group: GroupId,
    change: &GroupChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    report_access(db, by)?;
    if tx.actor() != Some(by.0) {
        return Err(refused());
    }
    let parent: Option<i64> = db
        .query_row(
            "SELECT parent FROM report_groups WHERE id = ?1",
            [group.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(refused)?;
    match change {
        GroupChange::Remove => {
            db.execute("DELETE FROM report_groups WHERE id = ?1", [group.0])
                .map_err(StoreError::from)?;
        }
        GroupChange::Rename(name) => {
            let name = group_name(name).ok_or_else(refused)?;
            match named(db, parent, &name).map_err(StoreError::from)? {
                Some((other, _)) if other != group.0 => {
                    join(db, group.0, other).map_err(StoreError::from)?;
                }
                _ => {
                    db.execute(
                        "UPDATE report_groups SET name = ?2 WHERE id = ?1",
                        params![group.0, name],
                    )
                    .map_err(StoreError::from)?;
                }
            }
        }
    }
    Ok(WriteOutput::ReportLibraryChanged)
}

/// Creates the groups the switch from Koha found, and counts those that were not here.
pub(crate) fn bring_groups(
    tx: &WriteTx<'_>,
    shelves: &[Shelf],
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let kept = || {
        db.query_row("SELECT count(*) FROM report_groups", [], |row| row.get(0))
            .map(crate::reports::count)
            .map_err(StoreError::from)
    };
    let before = kept()?;
    for shelf in shelves {
        shelf_id(db, Some(shelf))?;
    }
    let brought = usize::try_from(kept()?.saturating_sub(before)).unwrap_or(usize::MAX);
    Ok(WriteOutput::ReportGroupsBrought(brought))
}

/// Moves what stands in a group to another, and removes the group.
fn join(db: &Connection, from: i64, to: i64) -> rusqlite::Result<()> {
    let subgroups: Vec<(i64, String)> = db
        .prepare("SELECT id, name FROM report_groups WHERE parent = ?1")?
        .query_map([from], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, name) in subgroups {
        if let Some((same, _)) = named(db, Some(to), &name)? {
            // A subgroup has none inside it, so this goes no further.
            join(db, id, same)?;
        } else {
            db.execute(
                "UPDATE report_groups SET parent = ?2 WHERE id = ?1",
                [id, to],
            )?;
        }
    }
    db.execute(
        "UPDATE report_definitions SET group_id = ?2 WHERE group_id = ?1",
        [from, to],
    )?;
    db.execute("DELETE FROM report_groups WHERE id = ?1", [from])?;
    Ok(())
}
