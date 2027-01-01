// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved reports on the manager's page (docs/specs/operations/reports.md, "Manager's
//! page"). A pin is of a report of the institution and names one revision, whatever is saved
//! later.

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::reports::panel::{MAX_PINS, Offered, Pinned, fits};
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::{Connection, params};

use crate::staff_profiles::{Standing, standing};
use crate::{CommandFailed, StoreError, WriteTx};

/// The pinned ones, by name.
pub(in crate::reports) fn pinned(db: &Connection) -> rusqlite::Result<Vec<Pinned>> {
    db.prepare(
        "SELECT d.id, d.name, r.body, p.revision = d.revision FROM report_pins p
         JOIN report_definitions d ON d.id = p.report_id
         JOIN report_revisions r ON r.report_id = p.report_id AND r.revision = p.revision
         ORDER BY d.name COLLATE NAMES, d.id",
    )?
    .query_map([], |row| {
        Ok(Pinned {
            report_id: row.get(0)?,
            name: row.get(1)?,
            definition: row.get(2)?,
            last: row.get(3)?,
        })
    })?
    .collect()
}

/// The reports of the institution the page can show, but not those it shows as they are now.
pub(in crate::reports) fn offered(db: &Connection) -> rusqlite::Result<Vec<Offered>> {
    let mut found = db.prepare(
        "SELECT d.id, d.revision, d.name, r.body FROM report_definitions d
         JOIN report_revisions r ON r.report_id = d.id AND r.revision = d.revision
         WHERE d.owner IS NULL AND r.mode = 'blocks'
           AND NOT EXISTS (SELECT 1 FROM report_pins p
                           WHERE p.report_id = d.id AND p.revision = d.revision)
         ORDER BY d.name COLLATE NAMES, d.id",
    )?;
    let mut rows = found.query([])?;
    let mut offered = Vec::new();
    while let Some(row) = rows.next()? {
        if fits(&row.get::<_, String>(3)?).is_ok() {
            offered.push(Offered {
                report_id: row.get(0)?,
                revision: row.get(1)?,
                name: row.get(2)?,
            });
        }
    }
    Ok(offered)
}

/// Pins this revision of a report, or takes the report off the page.
pub(super) fn set(
    tx: &WriteTx<'_>,
    operator: StaffId,
    report_id: i64,
    revision: Option<i64>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = || CommandFailed::Rejected(WriteRefusal::ReportRevision);
    let db = tx.connection();
    let may = match standing(db, operator.0)? {
        Standing::Active(permissions) => permissions.contains(&Permission::System),
        _ => false,
    };
    if !may || tx.actor() != Some(operator.0) {
        return Err(refused());
    }
    let changed = match revision {
        None => db
            .execute("DELETE FROM report_pins WHERE report_id = ?1", [report_id])
            .map_err(StoreError::from)?,
        Some(revision) => {
            let head = super::load(db, operator, report_id, None, false)
                .map_err(StoreError::from)?
                .filter(|head| head.revision == revision && fits(&head.body).is_ok())
                .ok_or_else(refused)?;
            if !super::of_institution(db, report_id).map_err(StoreError::from)? {
                return Err(refused());
            }
            db.execute(
                "INSERT INTO report_pins (report_id, revision)
                 SELECT ?1, ?2 WHERE (SELECT count(*) FROM report_pins WHERE report_id <> ?1) < ?3
                 ON CONFLICT (report_id) DO UPDATE SET revision = excluded.revision",
                params![head.id, head.revision, MAX_PINS],
            )
            .map_err(StoreError::from)?
        }
    };
    if changed == 1 {
        Ok(WriteOutput::ReportLibraryChanged)
    } else {
        Err(refused())
    }
}
