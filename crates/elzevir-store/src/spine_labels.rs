// SPDX-License-Identifier: GPL-3.0-or-later
//! The spine labels to replace, on SQLite (docs/specs/catalog/call-number.md, section 46).

use elzevir_app::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::spine_labels::{
    LabelNews, LabelQuery, LabelStanding, LabelsTold, PAGE, SpineLabel, SpineLabelPage, TellLabels,
};
use elzevir_domain::catalog::{BatchId, BranchId, InstanceId, ItemId};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

const WAITS: i64 = 0;
const SET_ASIDE: i64 = 1;
const ON_THE_BOOK: i64 = 2;

const fn state(news: LabelNews) -> i64 {
    match news {
        LabelNews::Waits => WAITS,
        LabelNews::SetAside => SET_ASIDE,
        LabelNews::OnTheBook => ON_THE_BOOK,
    }
}

/// Puts the label of `item` in the queue after `batch` changed its number, which was `before`.
///
/// A label that was still to be replaced keeps the number the book has: two changes before one
/// print need one label, and a number that comes back needs none.
pub(crate) fn changed(
    connection: &Connection,
    item: ItemId,
    before: Option<&str>,
    batch: BatchId,
    at: Timestamp,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "INSERT INTO spine_labels (item_id, on_book, state, batch_id, since)
         VALUES (?1, ?2, 0, ?3, ?4)
         ON CONFLICT (item_id) DO UPDATE SET
             on_book = CASE WHEN state = 2 THEN excluded.on_book ELSE on_book END,
             state = 0, batch_id = excluded.batch_id, since = excluded.since,
             told_by = NULL, told_at = NULL",
        params![item.0, before, batch.0, at.as_second()],
    )?;
    Ok(())
}

/// Records what a person says of some labels. The Items do not change, so their versions stay.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &TellLabels,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    command
        .check()
        .map_err(|refusal| refused(CatalogRefusal::CallNumbers(refusal)))?;
    Ok(CatalogOutput::LabelsTold(tell(tx, command)?))
}

fn tell(tx: &WriteTx<'_>, command: &TellLabels) -> Result<LabelsTold, StoreError> {
    let connection = tx.connection();
    let mut done = LabelsTold::default();
    let asked = state(command.news);
    for (item, number) in &command.items {
        let found: Option<(i64, i64)> = connection
            .query_row_cached(
                "SELECT i.instance_id, l.state
                 FROM spine_labels l JOIN items i ON i.id = l.item_id
                 WHERE l.item_id = ?1 AND i.call_number IS ?2",
                params![item.0, number],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((instance, now)) = found else {
            done.other.push(*item);
            continue;
        };
        if now == asked {
            done.right += 1;
            continue;
        }
        connection.execute_cached(
            "UPDATE spine_labels SET state = ?2, told_by = ?3, told_at = ?4 WHERE item_id = ?1",
            params![item.0, asked, tx.actor(), command.at.as_second()],
        )?;
        done.changed.push((*item, InstanceId(instance)));
    }
    Ok(done)
}

/// Takes from the queue the Items that `deletion` had, before they go for good.
pub(crate) fn forget(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM spine_labels
         WHERE item_id IN (SELECT id FROM deleted_items
                           WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL)",
        params![deletion],
    )?;
    Ok(())
}

/// The labels of the Items that are not deleted, each with where it stands, in the order of
/// [`LabelStanding::ALL`].
const LABELS: &str = "SELECT l.item_id AS item, l.on_book, l.batch_id AS batch, l.since,
            l.told_by, l.told_at, i.call_number AS number, i.barcode, i.instance_id,
            i.home_branch AS branch,
            CASE WHEN l.state = 2 THEN 2
                 WHEN i.call_number IS l.on_book THEN 3
                 ELSE l.state END AS standing
     FROM spine_labels l JOIN items i ON i.id = l.item_id";

const fn place(standing: LabelStanding) -> i64 {
    match standing {
        LabelStanding::Waiting => 0,
        LabelStanding::SetAside => 1,
        LabelStanding::Replaced => 2,
        LabelStanding::CameBack => 3,
    }
}

fn label(row: &Row<'_>) -> rusqlite::Result<SpineLabel> {
    let told = match row.get::<_, Option<i64>>(7)? {
        Some(at) => {
            let at = Timestamp::from_second(at)
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(7, at))?;
            Some((at, row.get(8)?))
        }
        None => None,
    };
    Ok(SpineLabel {
        item: ItemId(row.get(0)?),
        barcode: row.get(1)?,
        title: row.get(2)?,
        branch: row.get(3)?,
        on_book: row.get(4)?,
        number: row.get(5)?,
        batch: BatchId(row.get(6)?),
        told,
    })
}

/// The page `asked` for.
pub(crate) fn page(
    connection: &Connection,
    asked: &LabelQuery,
) -> Result<SpineLabelPage, CatalogReadError> {
    read(connection, asked).map_err(|error| CatalogReadError(error.to_string()))
}

fn read(connection: &Connection, asked: &LabelQuery) -> rusqlite::Result<SpineLabelPage> {
    let branch = asked.branch.map(|branch| branch.0);
    let batch = asked.batch.map(|batch| batch.0);
    let mut counts = [0; 4];
    let mut query = connection.prepare_cached(&format!(
        "SELECT standing, count(*) FROM ({LABELS})
         WHERE (?1 IS NULL OR branch = ?1) AND (?2 IS NULL OR batch = ?2) GROUP BY standing"
    ))?;
    let mut rows = query.query(params![branch, batch])?;
    while let Some(row) = rows.next()? {
        let standing = usize::try_from(row.get::<_, i64>(0)?).unwrap_or(usize::MAX);
        if let Some(count) = counts.get_mut(standing) {
            *count = usize::try_from(row.get::<_, i64>(1)?).unwrap_or(0);
        }
    }
    let branches = connection
        .prepare_cached(
            "SELECT b.id, b.name FROM branches b
             WHERE b.id IN (SELECT i.home_branch FROM spine_labels l
                            JOIN items i ON i.id = l.item_id)
             ORDER BY b.name COLLATE NAMES, b.id",
        )?
        .query_map([], |row| Ok((BranchId(row.get(0)?), row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let skipped = asked.page.saturating_sub(1).saturating_mul(PAGE);
    let labels = connection
        .prepare_cached(&format!(
            "SELECT q.item, q.barcode, n.title, b.name, q.on_book, q.number, q.batch, q.told_at,
                    a.login
             FROM ({LABELS}) q JOIN instances n ON n.id = q.instance_id
             JOIN branches b ON b.id = q.branch
             LEFT JOIN staff_accounts a ON a.id = q.told_by
             WHERE q.standing = ?1 AND (?2 IS NULL OR q.branch = ?2)
                   AND (?3 IS NULL OR q.batch = ?3)
             ORDER BY CASE WHEN q.standing = 2 THEN -q.told_at END, b.name COLLATE NAMES, q.on_book IS NULL,
                      q.on_book, n.title COLLATE NAMES, q.item
             LIMIT ?4 OFFSET ?5"
        ))?
        .query_map(
            params![
                place(asked.standing),
                branch,
                batch,
                i64::try_from(PAGE).unwrap_or(i64::MAX),
                i64::try_from(skipped).unwrap_or(i64::MAX)
            ],
            label,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(SpineLabelPage {
        labels,
        counts,
        branches,
    })
}
