// SPDX-License-Identifier: GPL-3.0-or-later
//! Owner-scoped definitions and optimistic revision history on the single writer.

pub(super) mod pins;
pub(super) mod sharing;

use crate::{CommandFailed, StoreError, WriteTx};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::catalog::{BlockSource, BranchSource};
use elzevir_app::reports::definition;
use elzevir_app::reports::sql::reads_sample;
use elzevir_app::reports::studio::{
    Definition, Draft, History, Library, LibraryChange, valid_category,
};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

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
    let mut statement = db.prepare(
        "SELECT d.id, d.name, d.revision, r.mode, r.saved_at, r.body,
                EXISTS(SELECT 1 FROM report_favorites f WHERE f.report_id=d.id), coalesce(c.name, '')
         FROM report_definitions d JOIN report_revisions r
           ON r.report_id=d.id AND r.revision=d.revision
         LEFT JOIN report_categories c ON c.report_id=d.id
         WHERE d.owner=?1 AND (?2 OR r.mode='blocks')
         ORDER BY d.name, d.id LIMIT 100",
    )?;
    let mut rows = statement.query(params![owner.0, sql])?;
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
                *access = Some(scope.allowed(db, owner)?);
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
        library.push((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            mode,
            r.get(4)?,
            r.get(6)?,
            r.get(7)?,
            edited_here,
        ));
    }
    Ok(library)
}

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
             WHERE d.id=?1 AND d.owner=?2 AND (?4 OR (head.mode='blocks' AND r.mode='blocks'))",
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
            "SELECT revision, mode, saved_at FROM report_revisions
             WHERE report_id=?1 AND (?2 OR mode='blocks') ORDER BY revision DESC",
        )?
        .query_map(params![id, sql], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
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
        recipients,
        selected,
        revisions,
    }))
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
    let rights = sharing::rights(tx.connection(), operator).map_err(StoreError::from)?;
    if tx.actor() != Some(operator.0)
        || !rights.is_some_and(|r| (!run.sql || r.sql) && (run.download.is_none() || r.export))
    {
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
    let sql = report_access(db, owner)?;
    if let LibraryChange::Pin { revision, pinned } = change {
        return pins::set(tx, owner, report_id, pinned.then_some(*revision));
    }
    let head = load(db, owner, report_id, None, sql)
        .map_err(StoreError::from)?
        .ok_or(CommandFailed::Rejected(WriteRefusal::ReportRevision))?;
    if tx.actor() != Some(owner.0) {
        return Err(CommandFailed::Rejected(WriteRefusal::ReportRevision));
    }
    match change {
        LibraryChange::Share {
            revision,
            recipient,
            grant,
        } => {
            if head.revision != *revision
                || !sharing::set(db, owner, &head, *recipient, *grant).map_err(StoreError::from)?
            {
                return Err(CommandFailed::Rejected(WriteRefusal::ReportRevision));
            }
            return Ok(WriteOutput::ReportLibraryChanged);
        }
        LibraryChange::Favorite(true) => db.execute(
            "INSERT INTO report_favorites(report_id) VALUES (?1) ON CONFLICT DO NOTHING",
            [report_id],
        ),
        LibraryChange::Favorite(false) => db.execute(
            "DELETE FROM report_favorites WHERE report_id=?1",
            [report_id],
        ),
        LibraryChange::Category(name) if !valid_category(name) || name != name.trim() => {
            return Err(CommandFailed::Rejected(WriteRefusal::ReportRevision));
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
    if name.is_empty()
        || name.chars().count() > 100
        || draft.body.len() > 8192
        || !(0..100).contains(&draft.revision)
    {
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
        if db.execute("INSERT INTO report_definitions(owner,name,revision) SELECT ?1,?2,1 WHERE
            (SELECT count(*) FROM report_definitions WHERE owner=?1)<100 ON CONFLICT(owner,name) DO NOTHING",params![owner.0,name]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        db.last_insert_rowid()
    } else {
        // Keep the entire revision chain under the same access rules.
        let head = load(db, owner, draft.id, None, sql)
            .map_err(StoreError::from)?
            .ok_or_else(refuse)?;
        if Scope::of(&head.mode, &head.body) != scope {
            return Err(refuse());
        }
        if db.execute("UPDATE OR IGNORE report_definitions SET name=?1,revision=revision+1 WHERE id=?2 AND owner=?3 AND revision=?4",params![name,draft.id,owner.0,draft.revision]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        db.execute("DELETE FROM report_shares WHERE report_id=?1", [draft.id])
            .map_err(StoreError::from)?;
        draft.id
    };
    db.execute(
        "INSERT INTO report_revisions(report_id,revision,mode,body) VALUES (?1,?2,?3,?4)",
        params![id, draft.revision + 1, draft.mode, draft.body],
    )
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportSaved(id))
}
