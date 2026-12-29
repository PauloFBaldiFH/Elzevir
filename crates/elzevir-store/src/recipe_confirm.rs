// SPDX-License-Identifier: GPL-3.0-or-later
//! What a person confirmed to be written at once, and how far it went (ADR
//! 0048, items 5 to 11; spec `import-recipe.md`, "Confirming everything at
//! once"). The state changes in the transaction of the part that changes it,
//! so what it says is what the catalog holds.
use std::num::NonZeroUsize;
use std::path::Path;

use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::import::joint_catalog::Page as Window;
use elzevir_app::import::recipe::confirm::{
    ChangedRow, Confirmation, ConfirmationCommand, Confirming, RowStop, Said, Standing, StoppedRow,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements as _;
use crate::import_register::entered_at;
use crate::{CommandFailed, ReadPool, StoreError, WriteTx, catalog};

type Failed = CommandFailed<WriteRefusal>;

const UNAVAILABLE: &str = "confirmed imports unavailable";

fn refused(reason: &str) -> Failed {
    catalog::refused(CatalogRefusal::ImportConflict(reason.into()))
}

fn number(count: usize) -> Result<i64, Failed> {
    i64::try_from(count).map_err(|_| refused("invalid recipe cursor"))
}

/// Confirms, stops or goes on, for a person who may write the import.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &ConfirmationCommand,
) -> Result<WriteOutput, Failed> {
    let c = tx.connection();
    let Some(actor) = tx.actor() else {
        return Err(CommandFailed::Rejected(WriteRefusal::AuthorityImport));
    };
    if !crate::elzevir::mixed_permissions(c, actor)? {
        return Err(CommandFailed::Rejected(WriteRefusal::AuthorityImport));
    }
    let id = match command {
        ConfirmationCommand::Confirm(confirming) => confirm(tx, actor, confirming)?,
        // Whoever may write an import may stop one.
        ConfirmationCommand::Stop(id) => {
            stand(c, *id, "state = 'asked'", "state = 'writing'", None)?
        }
        ConfirmationCommand::GoOn(id) => stand(
            c,
            *id,
            "state = 'writing'",
            "state IN ('writing', 'asked')",
            Some(actor),
        )?,
    };
    Ok(WriteOutput::RecipeConfirmed(id))
}

fn confirm(tx: &WriteTx<'_>, actor: i64, confirming: &Confirming) -> Result<i64, Failed> {
    let c = tx.connection();
    let first = number(confirming.first)?;
    let at = crate::joint_catalog::cursor(c, &confirming.staged, &confirming.selection)
        .map_err(|_| refused("recipe page changed"))?;
    if at != confirming.first || confirming.first >= confirming.total {
        return Err(refused("recipe page changed"));
    }
    c.execute(
        "INSERT INTO recipe_confirmations
             (staged, selection, actor, stamp, first, committed, total, confirmed_at, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, 'writing')",
        params![
            confirming.staged,
            confirming.selection,
            actor,
            confirming.stamp,
            first,
            number(confirming.total)?,
            entered_at(tx)?
        ],
    )
    .map_err(StoreError::from)?;
    Ok(c.last_insert_rowid())
}

/// Moves a confirmation to another state, when it is in the one asked and,
/// where that matters, of `actor`.
fn stand(c: &Connection, id: i64, to: &str, from: &str, actor: Option<i64>) -> Result<i64, Failed> {
    // `to` and `from` are fixed texts of this module.
    let moved = c
        .execute(
            &format!(
                "UPDATE recipe_confirmations SET {to}
                 WHERE id = ?1 AND {from} AND (?2 IS NULL OR actor = ?2)"
            ),
            params![id, actor],
        )
        .map_err(StoreError::from)?;
    if moved == 0 {
        return Err(refused("the confirmed import does not stand so"));
    }
    Ok(id)
}

/// Whether the parts of confirmation `id` may be written by `actor`: it is
/// being written, and nobody stopped it.
pub(crate) fn writing(c: &Connection, id: i64, actor: Option<i64>) -> Result<bool, StoreError> {
    Ok(c.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM recipe_confirmations
                        WHERE id = ?1 AND actor = ?2 AND state = 'writing')",
        params![id, actor],
        |row| row.get(0),
    )?)
}

/// Keeps that a part was written, with its rows that had changed.
pub(crate) fn wrote(
    c: &Connection,
    id: i64,
    page: Window,
    changed: &[ChangedRow],
) -> Result<(), Failed> {
    for one in changed {
        let row = |row: u64| i64::try_from(row).map_err(|_| refused("invalid recipe row"));
        c.execute_cached(
            "INSERT INTO recipe_confirmation_changes (confirmation, row, item_row, said, was)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                row(one.row)?,
                row(one.item_row.unwrap_or(0))?,
                one.said.code(),
                one.was.code()
            ],
        )
        .map_err(StoreError::from)?;
    }
    c.execute_cached(
        "UPDATE recipe_confirmations
         SET committed = ?2, state = CASE WHEN ?2 >= total THEN 'done' ELSE state END
         WHERE id = ?1",
        params![id, number(page.end)?],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

/// Keeps which row stopped the import.
pub(crate) fn stopped(c: &Connection, id: i64, at: StoppedRow) -> Result<(), StoreError> {
    let row = |row: u64| i64::try_from(row).unwrap_or(i64::MAX);
    c.execute(
        "UPDATE recipe_confirmations
         SET state = 'row', stopped_row = ?2, stopped_item_row = ?3, stopped_why = ?4
         WHERE id = ?1",
        params![
            id,
            row(at.row),
            at.item_row.map(row),
            match at.why {
                RowStop::Deleted => "deleted",
                RowStop::Refused => "refused",
            }
        ],
    )?;
    Ok(())
}

/// The last confirmation of a staged set, whatever recipe it was of.
/// # Errors
/// Reports a catalog that cannot be read.
pub fn recipe_confirmation(path: &Path, staged: &str) -> Result<Option<Confirmation>, String> {
    read(path, |c| {
        c.query_row(
            "SELECT id, actor, stamp, confirmed_at, first, committed, total, state,
                    stopped_row, stopped_item_row, stopped_why,
                    (SELECT count(*) FROM recipe_confirmation_changes WHERE confirmation = id),
                    (SELECT max(i.batch_id) FROM import_batches i
                     WHERE committed > first AND i.staged = recipe_confirmations.staged
                       AND i.selection = recipe_confirmations.selection)
             FROM recipe_confirmations WHERE staged = ?1 ORDER BY id DESC LIMIT 1",
            [staged],
            confirmation,
        )
        .optional()
    })
}

/// A column that is never negative.
pub(crate) fn count<T: TryFrom<i64>>(row: &Row<'_>, at: usize) -> rusqlite::Result<T> {
    let number: i64 = row.get(at)?;
    T::try_from(number).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(at, number))
}

fn confirmation(row: &Row<'_>) -> rusqlite::Result<Confirmation> {
    let state: String = row.get(7)?;
    let why: Option<String> = row.get(10)?;
    let stopped: Option<i64> = row.get(8)?;
    let item: Option<i64> = row.get(9)?;
    let standing = match (state.as_str(), stopped) {
        ("done", _) => Standing::Done,
        ("asked", _) => Standing::Asked,
        ("row", Some(at)) => Standing::Row(StoppedRow {
            row: at.unsigned_abs(),
            item_row: item.map(i64::unsigned_abs),
            why: match why.as_deref() {
                Some("deleted") => RowStop::Deleted,
                _ => RowStop::Refused,
            },
        }),
        _ => Standing::Writing,
    };
    Ok(Confirmation {
        id: row.get(0)?,
        actor: row.get(1)?,
        stamp: row.get(2)?,
        confirmed_at: row.get(3)?,
        first: count(row, 4)?,
        committed: count(row, 5)?,
        total: count(row, 6)?,
        standing,
        changed: count(row, 11)?,
        import: row.get(12)?,
    })
}

/// The rows of a confirmation that were not what the review said, after the
/// first `from`, at most `most`.
/// # Errors
/// Reports a catalog that cannot be read.
pub fn recipe_changes(
    path: &Path,
    confirmation: i64,
    from: u64,
    most: usize,
) -> Result<Vec<ChangedRow>, String> {
    let limit = |count: u64| i64::try_from(count).unwrap_or(i64::MAX);
    read(path, |c| {
        c.prepare(
            "SELECT row, item_row, said, was FROM recipe_confirmation_changes
             WHERE confirmation = ?1 ORDER BY row, item_row LIMIT ?2 OFFSET ?3",
        )?
        .query_map(
            params![
                confirmation,
                i64::try_from(most).unwrap_or(i64::MAX),
                limit(from)
            ],
            |row| {
                let item: u64 = count(row, 1)?;
                let said = |at: usize| -> rusqlite::Result<Said> {
                    let code: String = row.get(at)?;
                    Said::from_code(&code).ok_or(rusqlite::Error::InvalidQuery)
                };
                Ok(ChangedRow {
                    row: count(row, 0)?,
                    item_row: (item > 0).then_some(item),
                    said: said(2)?,
                    was: said(3)?,
                })
            },
        )?
        .collect()
    })
}

fn read<T>(
    path: &Path,
    what: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> Result<T, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .read(|c| what(c).map_err(|_| UNAVAILABLE.to_owned()))
}
