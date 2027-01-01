// SPDX-License-Identifier: GPL-3.0-or-later
//! A shared definition can only be opened as a new draft, never as its owner.
use super::{Draft, Scope, StaffId};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) struct Rights {
    pub(super) sql: bool,
    pub(super) export: bool,
}

pub(super) fn rights(db: &Connection, account: StaffId) -> rusqlite::Result<Option<Rights>> {
    db.prepare_cached(
        "SELECT max(permission='report_sql'), max(permission='report_export')
         FROM staff_permissions WHERE staff_id=?1
           AND NOT EXISTS (SELECT 1 FROM disabled_staff WHERE staff_id=?1)
         HAVING max(permission='staff_interface') AND max(permission='report_studio')",
    )?
    .query_row([account.0], |row| {
        Ok(Rights {
            sql: row.get(0)?,
            export: row.get(1)?,
        })
    })
    .optional()
}

/// Whether an account runs this report of the institution, or marks it, without the Studio, and
/// whether it takes files. Nothing for a report that is a person's.
pub(super) fn runner(
    db: &Connection,
    account: StaffId,
    report: i64,
) -> rusqlite::Result<Option<bool>> {
    db.prepare_cached(
        "SELECT max(permission='report_export')
         FROM staff_permissions WHERE staff_id=?1
           AND NOT EXISTS (SELECT 1 FROM disabled_staff WHERE staff_id=?1)
           AND EXISTS (SELECT 1 FROM report_definitions WHERE id=?2 AND owner IS NULL)
         HAVING max(permission='staff_interface') AND max(permission='run_reports')",
    )?
    .query_row([account.0, report], |row| row.get(0))
    .optional()
}

fn eligible(
    db: &Connection,
    owner: StaffId,
    recipient: StaffId,
    receiver: &Rights,
    draft: &Draft,
) -> rusqlite::Result<bool> {
    let Some(sender) = rights(db, owner)? else {
        return Ok(false);
    };
    let scope = Scope::of(&draft.mode, &draft.body);
    Ok(owner != recipient
        && sender.export
        && (draft.mode == "blocks" || (sender.sql && receiver.sql))
        && scope.allowed(db, owner)?
        && scope.allowed(db, recipient)?)
}

pub(super) fn set(
    db: &Connection,
    owner: StaffId,
    head: &Draft,
    recipient: StaffId,
    grant: bool,
) -> rusqlite::Result<bool> {
    let args = params![head.id, head.revision, recipient.0];
    if !grant {
        return Ok(db.execute(
            "DELETE FROM report_shares WHERE report_id=?1 AND revision=?2 AND recipient=?3",
            args,
        )? == 1);
    }
    let Some(receiver) = rights(db, recipient)? else {
        return Ok(false);
    };
    if !eligible(db, owner, recipient, &receiver, head)? {
        return Ok(false);
    }
    Ok(db.execute(
        "INSERT INTO report_shares(report_id,revision,recipient)
         SELECT ?1,?2,?3 WHERE (SELECT count(*) FROM report_shares WHERE report_id=?1)<20
           AND (SELECT count(*) FROM report_shares WHERE recipient=?3)<100
         ON CONFLICT DO NOTHING",
        args,
    )? == 1)
}

pub(in crate::reports) fn received(
    db: &mut Connection,
    recipient: StaffId,
    selected: Option<(i64, i64)>,
) -> rusqlite::Result<Vec<Draft>> {
    let snapshot = db.transaction()?;
    let (id, revision) = selected.unzip();
    let mut query=snapshot.prepare(
        "SELECT d.owner,d.id,d.name,r.revision,r.mode,r.body
         FROM report_shares s JOIN report_definitions d ON d.id=s.report_id AND d.revision=s.revision
         JOIN report_revisions r ON r.report_id=d.id AND r.revision=d.revision
         WHERE s.recipient=?1 AND (?2 IS NULL OR (d.id=?2 AND d.revision=?3))
         ORDER BY d.name COLLATE NAMES,d.id LIMIT 100")?;
    let mut rows = query.query(params![recipient.0, id, revision])?;
    let mut visible = Vec::new();
    let Some(receiver) = rights(&snapshot, recipient)? else {
        return Ok(visible);
    };
    while let Some(row) = rows.next()? {
        let draft = Draft {
            id: row.get(1)?,
            name: row.get(2)?,
            revision: row.get(3)?,
            mode: row.get(4)?,
            body: row.get(5)?,
        };
        if eligible(
            &snapshot,
            StaffId(row.get(0)?),
            recipient,
            &receiver,
            &draft,
        )? {
            visible.push(draft);
        }
    }
    Ok(visible)
}
