// SPDX-License-Identifier: GPL-3.0-or-later
//! The import activity and source rows a recipe page writes (ADR 0017;
//! spec `import-recipe.md`, Keeping preserved cells and lineage, points 1,
//! 2 and 9). Everything here runs inside the page's writer transaction.
use crate::CommandFailed;
use elzevir_app::{
    commands::WriteRefusal,
    import::recipe::{
        project::{ProjectedRow, SYSTEM},
        write::Page,
    },
};
use rusqlite::{Connection, OptionalExtension, params};

fn failed(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    crate::StoreError::from(error).into()
}

/// The open activity of the page's cursor, created by its first page.
pub(super) fn open(
    c: &Connection,
    actor: Option<i64>,
    page: &Page,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let checkpoint = &page.checkpoint;
    let open = c
        .query_row(
            "SELECT id FROM import_activities
             WHERE batch = ?1 AND selection = ?2 AND ended_at IS NULL",
            params![checkpoint.batch, checkpoint.selection],
            |row| row.get(0),
        )
        .optional()
        .map_err(failed)?;
    if let Some(id) = open {
        return Ok(id);
    }
    let lineage = &page.lineage;
    c.query_row(
        "INSERT INTO import_activities (batch, selection, kind, origin, member_sha256,
             recipe_sha256, engine, staff_id, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) RETURNING id",
        params![
            checkpoint.batch,
            checkpoint.selection,
            lineage.kind,
            page.origin,
            lineage.member_sha256,
            lineage.recipe_sha256,
            lineage.engine,
            actor,
            lineage.at,
        ],
        |row| row.get(0),
    )
    .map_err(failed)
}

/// Keeps the source row of one row the page created or bound.
pub(super) fn keep(
    c: &Connection,
    origin: &str,
    row: &ProjectedRow,
    instance: i64,
    activity: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let preserved = serde_json::to_string(&row.preserved)
        .map_err(|_| super::refused("invalid preserved cells"))?;
    c.execute(
        "INSERT INTO import_source_rows (origin, system, external_id, instance_id,
             activity_id, row_sha256, preserved)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            origin,
            SYSTEM,
            row.external_id,
            instance,
            activity,
            row.row_sha256,
            preserved
        ],
    )
    .map_err(failed)?;
    Ok(())
}

/// Ends the activity on the member's last page; an activity that kept no
/// source row is removed, since nothing links to it.
pub(super) fn close(
    c: &Connection,
    activity: i64,
    page: &Page,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let window = &page.checkpoint.page;
    if window.end < window.total {
        return Ok(());
    }
    c.execute(
        "UPDATE import_activities SET ended_at = ?2 WHERE id = ?1",
        params![activity, page.lineage.at],
    )
    .map_err(failed)?;
    c.execute(
        "DELETE FROM import_activities WHERE id = ?1
           AND NOT EXISTS (SELECT 1 FROM import_source_rows WHERE activity_id = ?1)",
        params![activity],
    )
    .map_err(failed)?;
    Ok(())
}
