// SPDX-License-Identifier: GPL-3.0-or-later
//! The definitions of a person and of the institution, and their revisions, on the single
//! writer. Two changes that start from the same revision never overwrite one another.

pub(crate) mod address;
#[cfg(test)]
mod address_tests;
pub(crate) mod deliveries;
#[cfg(test)]
mod deliveries_tests;
pub(crate) mod institution;
#[cfg(test)]
mod institution_tests;
pub(crate) mod kept;
#[cfg(test)]
mod kept_tests;
pub(super) mod pins;
pub(crate) mod schedules;
#[cfg(test)]
mod schedules_tests;
pub(super) mod sharing;
#[cfg(test)]
mod upgrade_tests;

use crate::{CommandFailed, StoreError, WriteTx};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::catalog::{BlockSource, BranchSource};
use elzevir_app::reports::definition;
use elzevir_app::reports::institution::{InstitutionReport, Shelf};
use elzevir_app::reports::sql::reads_sample;
use elzevir_app::reports::studio::{
    Definition, Draft, History, Library, LibraryChange, Revision, valid_category,
};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

/// The most reports a person keeps.
const MOST_OWN: usize = 100;

/// Whether a title can be kept as it is.
fn fits(name: &str) -> bool {
    !name.is_empty() && name == name.trim() && name.chars().count() <= 100
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Scope {
    Inventory,
    Assigned,
    Funds,
}

impl Scope {
    fn of(mode: &str, body: &str) -> Self {
        if mode == "blocks"
            && let Ok(d) = serde_json::from_str::<Definition>(body)
        {
            if d.version == BlockSource::FUND_VERSION {
                return Self::Funds;
            }
            if BranchSource::for_version(d.version).is_some() {
                return Self::Assigned;
            }
        }
        Self::Inventory
    }

    fn allowed(self, db: &Connection, owner: StaffId) -> rusqlite::Result<bool> {
        match self {
            Self::Inventory => Ok(true),
            Self::Assigned => Ok(!super::circulation::branches(db, owner)?.is_empty()),
            Self::Funds => super::fund_orders::allowed(db, owner),
        }
    }
}

pub(super) fn list(db: &Connection, owner: StaffId, sql: bool) -> rusqlite::Result<Library> {
    let own = listed(db, owner, Some(owner), sql, MOST_OWN)?;
    Ok(own.into_iter().map(|report| report.saved).collect())
}

/// The reports of one owner, or of the institution, that this account may open, with the mark
/// it gave to each.
fn listed(
    db: &Connection,
    account: StaffId,
    owner: Option<StaffId>,
    sql: bool,
    most: usize,
) -> rusqlite::Result<Vec<InstitutionReport>> {
    let mut statement = db.prepare(
        "SELECT d.id, d.name, d.revision, r.mode, r.saved_at, r.body,
                EXISTS(SELECT 1 FROM report_favorites f WHERE f.report_id=d.id AND f.staff_id=?1),
                coalesce(c.name, ''), coalesce(p.name, g.name), iif(p.id IS NULL, NULL, g.name)
         FROM report_definitions d JOIN report_revisions r
           ON r.report_id=d.id AND r.revision=d.revision
         LEFT JOIN report_categories c ON c.report_id=d.id
         LEFT JOIN report_groups g ON g.id=d.group_id
         LEFT JOIN report_groups p ON p.id=g.parent
         WHERE d.owner IS ?3 AND (?2 OR r.mode='blocks')
         ORDER BY d.name COLLATE NAMES, d.id LIMIT ?4",
    )?;
    let owner = owner.map(|owner| owner.0);
    let most = i64::try_from(most).unwrap_or(i64::MAX);
    let mut rows = statement.query(params![account.0, sql, owner, most])?;
    let mut library = Vec::new();
    let mut assigned = None;
    let mut funds = None;
    while let Some(r) = rows.next()? {
        let mode: String = r.get(3)?;
        let body: String = r.get(5)?;
        let scope = Scope::of(&mode, &body);
        if let Some(access) = match scope {
            Scope::Inventory => None,
            Scope::Assigned => Some(&mut assigned),
            Scope::Funds => Some(&mut funds),
        } {
            if access.is_none() {
                *access = Some(scope.allowed(db, account)?);
            }
            if *access == Some(false) {
                continue;
            }
        }
        // Blocks over the catalog, of either version, and statements over the relations of the
        // report model open where they run.
        let edited_here = match mode.as_str() {
            "blocks" => definition::open(&body).is_err(),
            _ => reads_sample(&body),
        };
        let subgroup = r.get(9)?;
        library.push(InstitutionReport {
            saved: (
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                mode,
                r.get(4)?,
                r.get(6)?,
                r.get(7)?,
                edited_here,
            ),
            shelf: r
                .get::<_, Option<String>>(8)?
                .map(|group| Shelf { group, subgroup }),
        });
    }
    Ok(library)
}

/// A report this account may open: its own, or one of the institution.
pub(super) fn load(
    db: &Connection,
    owner: StaffId,
    id: i64,
    revision: Option<i64>,
    sql: bool,
) -> rusqlite::Result<Option<Draft>> {
    let draft = db
        .query_row(
            "SELECT d.name, r.revision, r.mode, r.body
             FROM report_definitions d
             JOIN report_revisions head ON head.report_id=d.id AND head.revision=d.revision
             JOIN report_revisions r ON r.report_id=d.id AND r.revision=coalesce(?3,d.revision)
             WHERE d.id=?1 AND (d.owner=?2 OR d.owner IS NULL) AND (?4 OR (head.mode='blocks' AND r.mode='blocks'))",
            params![id, owner.0, revision, sql],
            |r| {
                Ok(Draft {
                    id,
                    name: r.get(0)?,
                    revision: r.get(1)?,
                    mode: r.get(2)?,
                    body: r.get(3)?,
                })
            },
        )
        .optional()?;
    if let Some(d) = &draft
        && !Scope::of(&d.mode, &d.body).allowed(db, owner)?
    {
        return Ok(None);
    }
    Ok(draft)
}

pub(super) fn history(
    db: &mut Connection,
    owner: StaffId,
    id: i64,
    revision: Option<i64>,
    sql: bool,
) -> rusqlite::Result<Option<History>> {
    let snapshot = db.transaction()?;
    let selected = load(&snapshot, owner, id, revision, sql)?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let revisions = snapshot
        .prepare(
            "SELECT r.revision, r.mode, r.saved_at, a.login
             FROM report_revisions r LEFT JOIN staff_accounts a ON a.id=r.saved_by
             WHERE r.report_id=?1 AND (?2 OR r.mode='blocks') ORDER BY r.revision DESC",
        )?
        .query_map(params![id, sql], |r| {
            Ok(Revision {
                number: r.get(0)?,
                mode: r.get(1)?,
                saved_at: r.get(2)?,
                saved_by: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let recipients = snapshot
        .prepare(
            "SELECT a.id,a.login FROM report_shares s JOIN staff_accounts a ON a.id=s.recipient
         WHERE s.report_id=?1 AND s.revision=?2 ORDER BY a.login",
        )?
        .query_map(params![id, selected.revision], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(History {
        of_institution: of_institution(&snapshot, id)?,
        recipients,
        selected,
        revisions,
    }))
}

/// Whether nobody owns the report.
fn of_institution(db: &Connection, id: i64) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT owner IS NULL FROM report_definitions WHERE id=?1",
        [id],
        |row| row.get(0),
    )
}

fn report_access(db: &Connection, owner: StaffId) -> Result<bool, CommandFailed<WriteRefusal>> {
    sharing::rights(db, owner)
        .map_err(StoreError::from)?
        .map(|rights| rights.sql)
        .ok_or(CommandFailed::Rejected(WriteRefusal::ReportRevision))
}

// The writer already inserted the safe audit payload in the command savepoint.
// Rejecting here rolls that row back before the web response is released.
pub(crate) fn record_run(
    tx: &WriteTx<'_>,
    operator: StaffId,
    run: &elzevir_app::reports::studio::Run,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    let may = match sharing::rights(db, operator).map_err(StoreError::from)? {
        Some(rights) => (!run.sql || rights.sql) && (run.download.is_none() || rights.export),
        // Without the Studio, only a saved report of the institution runs, and never in SQL.
        None => match &run.saved {
            Some(saved) if !run.sql => sharing::runner(db, operator, saved.report_id)
                .map_err(StoreError::from)?
                .is_some_and(|export| run.download.is_none() || export),
            _ => false,
        },
    };
    if tx.actor() != Some(operator.0) || !may {
        return Err(CommandFailed::Rejected(WriteRefusal::ReportRevision));
    }
    Ok(WriteOutput::ReportRunRecorded)
}

pub(crate) fn apply_change(
    tx: &WriteTx<'_>,
    owner: StaffId,
    report_id: i64,
    change: &LibraryChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let db = tx.connection();
    if let LibraryChange::Pin { revision, pinned } = change {
        report_access(db, owner)?;
        return pins::set(tx, owner, report_id, pinned.then_some(*revision));
    }
    let runner = || sharing::runner(db, owner, report_id).map_err(StoreError::from);
    let sql = match change {
        // The mark is of whoever runs the report, with the Studio or without.
        LibraryChange::Favorite(_) if runner()?.is_some() => sharing::rights(db, owner)
            .map_err(StoreError::from)?
            .is_some_and(|rights| rights.sql),
        _ => report_access(db, owner)?,
    };
    let head = load(db, owner, report_id, None, sql)
        .map_err(StoreError::from)?
        .ok_or(CommandFailed::Rejected(WriteRefusal::ReportRevision))?;
    let refuse = || CommandFailed::Rejected(WriteRefusal::ReportRevision);
    if tx.actor() != Some(owner.0) {
        return Err(refuse());
    }
    let shared = of_institution(db, report_id).map_err(StoreError::from)?;
    let for_all = match change {
        LibraryChange::Favorite(_) => shared,
        LibraryChange::Share { .. } | LibraryChange::Category(_) | LibraryChange::Give { .. } => {
            false
        }
        LibraryChange::Shelve(_) | LibraryChange::Remove { .. } | LibraryChange::Pin { .. } => true,
    };
    if shared != for_all {
        return Err(refuse());
    }
    match change {
        LibraryChange::Give {
            revision,
            name,
            shelf,
        } => {
            institution::is_last(db, &head, *revision)?;
            institution::give(db, &head, name, shelf.as_ref())?;
            return Ok(WriteOutput::ReportLibraryChanged);
        }
        LibraryChange::Shelve(shelf) => {
            institution::shelve(db, report_id, shelf.as_ref())?;
            return Ok(WriteOutput::ReportLibraryChanged);
        }
        LibraryChange::Remove { revision, name } => {
            institution::is_last(db, &head, *revision)?;
            institution::remove(db, &head, name)?;
            return Ok(WriteOutput::ReportLibraryChanged);
        }
        LibraryChange::Share {
            revision,
            recipient,
            grant,
        } => {
            if head.revision != *revision
                || !sharing::set(db, owner, &head, *recipient, *grant).map_err(StoreError::from)?
            {
                return Err(refuse());
            }
            return Ok(WriteOutput::ReportLibraryChanged);
        }
        LibraryChange::Favorite(true) => db.execute(
            "INSERT INTO report_favorites(report_id,staff_id) VALUES (?1,?2) ON CONFLICT DO NOTHING",
            [report_id, owner.0],
        ),
        LibraryChange::Favorite(false) => db.execute(
            "DELETE FROM report_favorites WHERE report_id=?1 AND staff_id=?2",
            [report_id, owner.0],
        ),
        LibraryChange::Category(name) if !valid_category(name) || name != name.trim() => {
            return Err(refuse());
        }
        LibraryChange::Category(name) if name.is_empty() => db.execute(
            "DELETE FROM report_categories WHERE report_id=?1",
            [report_id],
        ),
        LibraryChange::Pin { .. } => Ok(0),
        LibraryChange::Category(name) => db.execute(
            "INSERT INTO report_categories(report_id,name) VALUES (?1,?2)
             ON CONFLICT(report_id) DO UPDATE SET name=excluded.name",
            params![report_id, name],
        ),
    }
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportLibraryChanged)
}

pub(crate) fn save(
    tx: &WriteTx<'_>,
    owner: StaffId,
    draft: &Draft,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refuse = || CommandFailed::Rejected(WriteRefusal::ReportRevision);
    let db = tx.connection();
    let name = draft.name.trim();
    if !fits(name) || draft.body.len() > 8192 || !(0..100).contains(&draft.revision) {
        return Err(refuse());
    }
    let sql = report_access(db, owner)?;
    let scope = match draft.mode.as_str() {
        // Every entity of format version 2 is of the institution, and a run checks the rest.
        "blocks" if definition::Definition::read(&draft.body).is_ok() => Scope::Inventory,
        "blocks" => {
            let definition =
                serde_json::from_str::<Definition>(&draft.body).map_err(|_| refuse())?;
            if definition.sql().is_some() {
                Scope::Inventory
            } else if definition.branch_sql().is_some() {
                Scope::Assigned
            } else if definition.fund_sql().is_some() {
                Scope::Funds
            } else {
                return Err(refuse());
            }
        }
        "sql" if sql && super::sql::accepts(&draft.body) => Scope::Inventory,
        _ => return Err(refuse()),
    };
    if !scope.allowed(db, owner).map_err(StoreError::from)? {
        return Err(refuse());
    }
    let id = if draft.id == 0 && draft.revision == 0 {
        institution::has_room(db, Some(owner), MOST_OWN)?;
        institution::is_free(db, Some(owner), 0, name)?;
        db.execute(
            "INSERT INTO report_definitions(owner,name,revision) VALUES (?1,?2,1)",
            params![owner.0, name],
        )
        .map_err(StoreError::from)?;
        db.last_insert_rowid()
    } else {
        // Keep the entire revision chain under the same access rules.
        let head = load(db, owner, draft.id, None, sql)
            .map_err(StoreError::from)?
            .ok_or_else(refuse)?;
        if Scope::of(&head.mode, &head.body) != scope {
            return Err(refuse());
        }
        institution::is_last(db, &head, draft.revision)?;
        let shared = of_institution(db, draft.id).map_err(StoreError::from)?;
        institution::is_free(db, (!shared).then_some(owner), draft.id, name)?;
        db.execute(
            "UPDATE report_definitions SET name=?1,revision=revision+1 WHERE id=?2",
            params![name, draft.id],
        )
        .map_err(StoreError::from)?;
        db.execute("DELETE FROM report_shares WHERE report_id=?1", [draft.id])
            .map_err(StoreError::from)?;
        draft.id
    };
    db.execute(
        "INSERT INTO report_revisions(report_id,revision,mode,body,saved_by)
         VALUES (?1,?2,?3,?4,?5)",
        params![id, draft.revision + 1, draft.mode, draft.body, owner.0],
    )
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportSaved(id))
}
