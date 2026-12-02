// SPDX-License-Identifier: GPL-3.0-or-later
//! Owner-scoped definitions and optimistic revision history on the single writer.

use crate::{CommandFailed, StoreError, WriteTx};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::studio::{Definition, Draft, History, Library};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

pub(super) fn list(db: &Connection, owner: StaffId, sql: bool) -> rusqlite::Result<Library> {
    let mut statement = db.prepare(
        "SELECT d.id, d.name, d.revision, r.mode, r.saved_at
         FROM report_definitions d JOIN report_revisions r
           ON r.report_id=d.id AND r.revision=d.revision
         WHERE d.owner=?1 AND (?2 OR r.mode='blocks')
         ORDER BY d.name, d.id LIMIT 100",
    )?;
    statement
        .query_map(params![owner.0, sql], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect()
}

pub(super) fn load(
    db: &Connection,
    owner: StaffId,
    id: i64,
    revision: Option<i64>,
    sql: bool,
) -> rusqlite::Result<Option<Draft>> {
    db.query_row(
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
    .optional()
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
    match draft.mode.as_str() {
        "blocks"
            if serde_json::from_str::<Definition>(&draft.body)
                .ok()
                .and_then(|d| d.sql())
                .is_some() => {}
        "sql" if sql && super::studio::accepts_sql(&draft.body) => {}
        _ => return Err(refuse()),
    }
    let id = if draft.id == 0 && draft.revision == 0 {
        if db.execute("INSERT INTO report_definitions(owner,name,revision) SELECT ?1,?2,1 WHERE
            (SELECT count(*) FROM report_definitions WHERE owner=?1)<100 ON CONFLICT(owner,name) DO NOTHING",params![owner.0,name]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        db.last_insert_rowid()
    } else {
        if db.execute("UPDATE OR IGNORE report_definitions SET name=?1,revision=revision+1 WHERE id=?2 AND owner=?3 AND revision=?4 AND
            (?5 OR EXISTS(SELECT 1 FROM report_revisions WHERE report_id=?2 AND revision=?4 AND mode='blocks'))",params![name,draft.id,owner.0,draft.revision,sql]).map_err(StoreError::from)? != 1 {return Err(refuse());}
        draft.id
    };
    db.execute(
        "INSERT INTO report_revisions(report_id,revision,mode,body) VALUES (?1,?2,?3,?4)",
        params![id, draft.revision + 1, draft.mode, draft.body],
    )
    .map_err(StoreError::from)?;
    Ok(WriteOutput::ReportSaved(id))
}
