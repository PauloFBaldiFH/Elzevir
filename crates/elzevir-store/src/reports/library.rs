// SPDX-License-Identifier: GPL-3.0-or-later
//! Owner-scoped definitions and optimistic revision history on the single writer.

use crate::{CommandFailed, StoreError, WriteTx};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::catalog::BranchSource;
use elzevir_app::reports::studio::{Definition, Draft, History, Library};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

fn scoped(mode: &str, body: &str) -> bool {
    mode == "blocks"
        && serde_json::from_str::<Definition>(body)
            .is_ok_and(|d| BranchSource::for_version(d.version).is_some())
}

fn assigned(db: &Connection, owner: StaffId) -> rusqlite::Result<bool> {
    Ok(!super::circulation::branches(db, owner)?.is_empty())
}

pub(super) fn list(db: &Connection, owner: StaffId, sql: bool) -> rusqlite::Result<Library> {
    let mut statement = db.prepare(
        "SELECT d.id, d.name, d.revision, r.mode, r.saved_at, r.body
         FROM report_definitions d JOIN report_revisions r
           ON r.report_id=d.id AND r.revision=d.revision
         WHERE d.owner=?1 AND (?2 OR r.mode='blocks')
         ORDER BY d.name, d.id LIMIT 100",
    )?;
    let mut rows = statement.query(params![owner.0, sql])?;
    let mut library = Vec::new();
    let mut access = None;
    while let Some(r) = rows.next()? {
        let mode: String = r.get(3)?;
        if scoped(&mode, &r.get::<_, String>(5)?) {
            if access.is_none() {
                access = Some(assigned(db, owner)?);
            }
            if access == Some(false) {
                continue;
            }
        }
        library.push((r.get(0)?, r.get(1)?, r.get(2)?, mode, r.get(4)?));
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
    if draft.as_ref().is_some_and(|d| scoped(&d.mode, &d.body)) && !assigned(db, owner)? {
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
    Ok(Some(History {
        selected,
        revisions,
    }))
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
    let allowed = |grant: &str| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_permissions WHERE staff_id=?1 AND permission=?2)",
            params![owner.0, grant],
            |r| r.get::<_, bool>(0),
        )
        .map_err(StoreError::from)
    };
    let sql = allowed("report_sql")?;
    if !allowed("staff_interface")? || !allowed("report_studio")? {
        return Err(refuse());
    }
    let circulation = match draft.mode.as_str() {
        "blocks" => {
            let definition =
                serde_json::from_str::<Definition>(&draft.body).map_err(|_| refuse())?;
            if definition.sql().is_some() {
                false
            } else if definition.branch_sql().is_some()
                && assigned(db, owner).map_err(StoreError::from)?
            {
                true
            } else {
                return Err(refuse());
            }
        }
        "sql" if sql && super::studio::accepts_sql(&draft.body) => false,
        _ => return Err(refuse()),
    };
    let id = if draft.id == 0 && draft.revision == 0 {
        if db.execute("INSERT INTO report_definitions(owner,name,revision) SELECT ?1,?2,1 WHERE
            (SELECT count(*) FROM report_definitions WHERE owner=?1)<100 ON CONFLICT(owner,name) DO NOTHING",params![owner.0,name]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        db.last_insert_rowid()
    } else {
        // Keep the entire revision chain under the same circulation grant.
        let head = load(db, owner, draft.id, None, sql)
            .map_err(StoreError::from)?
            .ok_or_else(refuse)?;
        if scoped(&head.mode, &head.body) != circulation {
            return Err(refuse());
        }
        if db.execute("UPDATE OR IGNORE report_definitions SET name=?1,revision=revision+1 WHERE id=?2 AND owner=?3 AND revision=?4",params![name,draft.id,owner.0,draft.revision]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        draft.id
    };
    db.execute(
        "INSERT INTO report_revisions(report_id,revision,mode,body) VALUES (?1,?2,?3,?4)",
        params![id, draft.revision + 1, draft.mode, draft.body],
    )
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportSaved(id))
}
