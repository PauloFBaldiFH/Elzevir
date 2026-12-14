// SPDX-License-Identifier: GPL-3.0-or-later
//! Card batches on SQLite (docs/specs/circulation/patron-cards.md, items 32 to 36).
//!
//! [`CardBatchCommand::checked`] applies the rules that need no database; the batch, its
//! size with what it already holds and the patrons that can still get a card are checked
//! here, in the command's transaction. Positions only order a batch's entries: a removed
//! entry leaves a gap, and a move numbers the batch again from 1, as for label batches.

use std::collections::BTreeSet;

use elzevir_app::card_batches::{
    CardBatchChanged, CardBatchCommand, CardBatchId, CardBatchOutput, CardBatchRefusal,
    CardEntryId, Direction, within_limit,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::label_batches::{duplicates, moved};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: CardBatchRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::CardBatches(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The database's time, in UTC, as the audit log keeps it.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Item 33: an anonymized patron leaves every batch (the patron's anonymization runs it).
pub(crate) const ANONYMIZED: &str = "DELETE FROM card_batch_entries WHERE patron_id = ?1";

/// Item 33: the merged patron's entries move to the patron kept, in place (`?1` kept, `?2`
/// merged).
pub(crate) const MERGED: &str = "UPDATE card_batch_entries SET patron_id = ?1 WHERE patron_id = ?2";

/// Item 33: the batches that name the patron, for their data export.
pub(crate) const EXPORTED: &str = "SELECT b.id AS batch, b.description, count(*) AS position
    FROM card_batch_entries e
    JOIN card_batches b ON b.id = e.batch_id
    JOIN card_batch_entries before ON before.batch_id = e.batch_id
        AND (before.position, before.id) <= (e.position, e.id)
    WHERE e.patron_id = ?1
    GROUP BY e.id
    ORDER BY b.id, position";

/// Applies a card batch command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CardBatchCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let command = command.checked().map_err(refused)?;
    let connection = tx.connection();
    let changed = match &command {
        CardBatchCommand::Create {
            description,
            patrons,
        } => {
            connection
                .execute(
                    &format!(
                        "INSERT INTO card_batches
                             (description, created_at, created_by, changed_at, changed_by)
                         VALUES (?1, {NOW}, ?2, {NOW}, ?2)"
                    ),
                    params![description, tx.actor()],
                )
                .map_err(storage)?;
            let batch = CardBatchId(connection.last_insert_rowid());
            append(connection, batch, patrons)?
        }
        CardBatchCommand::Add { batch, patrons } => {
            let has = entries(connection, *batch)?.len();
            let patrons = within_limit(has, patrons).map_err(refused)?;
            append(connection, *batch, &patrons)?
        }
        CardBatchCommand::Remove {
            batch,
            entries: chosen,
        } => {
            entries(connection, *batch)?;
            remove(connection, *batch, chosen)?
        }
        CardBatchCommand::RemoveDuplicates { batch } => {
            let current = entries(connection, *batch)?;
            remove(connection, *batch, &duplicates(&current))?
        }
        CardBatchCommand::Move {
            batch,
            entries: chosen,
            direction,
        } => move_entries(connection, *batch, chosen, *direction)?,
        CardBatchCommand::Describe { batch, description } => {
            entries(connection, *batch)?;
            connection
                .execute(
                    "UPDATE card_batches SET description = ?2 WHERE id = ?1",
                    params![batch.0, description],
                )
                .map_err(storage)?;
            unchanged(*batch)
        }
        // Only the audit entry the writer makes records a print (item 44); a batch printed
        // must still be there.
        CardBatchCommand::Print { batch, .. } => {
            if let Some(batch) = batch {
                entries(connection, *batch)?;
            }
            return Ok(WriteOutput::CardBatches(CardBatchOutput::Printed));
        }
        CardBatchCommand::Delete { batch } => {
            entries(connection, *batch)?;
            connection
                .execute("DELETE FROM card_batches WHERE id = ?1", [batch.0])
                .map_err(storage)?;
            return Ok(WriteOutput::CardBatches(CardBatchOutput::Deleted(*batch)));
        }
    };
    connection
        .execute(
            &format!("UPDATE card_batches SET changed_at = {NOW}, changed_by = ?2 WHERE id = ?1"),
            params![changed.batch.0, tx.actor()],
        )
        .map_err(storage)?;
    Ok(WriteOutput::CardBatches(CardBatchOutput::Changed(changed)))
}

const fn unchanged(batch: CardBatchId) -> CardBatchChanged {
    CardBatchChanged {
        batch,
        added: 0,
        removed: 0,
        gone: 0,
    }
}

/// The batch's entries in order with their patrons; refuses an unknown batch.
fn entries(connection: &Connection, batch: CardBatchId) -> Checked<Vec<(CardEntryId, PatronId)>> {
    let known = connection
        .query_row(
            "SELECT 1 FROM card_batches WHERE id = ?1",
            [batch.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(CardBatchRefusal::UnknownBatch(batch)));
    }
    let mut statement = connection
        .prepare_cached(
            "SELECT id, patron_id FROM card_batch_entries WHERE batch_id = ?1
             ORDER BY position, id",
        )
        .map_err(storage)?;
    statement
        .query_map([batch.0], |row| {
            Ok((CardEntryId(row.get(0)?), PatronId(row.get(1)?)))
        })
        .map_err(storage)?
        .collect::<Result<_, _>>()
        .map_err(storage)
}

/// Appends the patrons that can still get a card (present and not anonymized, item 33)
/// after the batch's last entry; counts the rest gone.
fn append(
    connection: &Connection,
    batch: CardBatchId,
    patrons: &[PatronId],
) -> Checked<CardBatchChanged> {
    let last: i64 = connection
        .query_row(
            "SELECT coalesce(max(position), 0) FROM card_batch_entries WHERE batch_id = ?1",
            [batch.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO card_batch_entries (batch_id, position, patron_id)
             SELECT ?1, ?2, id FROM patrons WHERE id = ?3 AND anonymized_at IS NULL",
        )
        .map_err(storage)?;
    let mut added = 0;
    for patron in patrons {
        let position = last.saturating_add(i64::try_from(added).unwrap_or(i64::MAX)) + 1;
        added += insert
            .execute(params![batch.0, position, patron.0])
            .map_err(storage)?;
    }
    Ok(CardBatchChanged {
        batch,
        added,
        removed: 0,
        gone: patrons.len() - added,
    })
}

/// Removes the chosen entries of the batch; counts those already gone.
fn remove(
    connection: &Connection,
    batch: CardBatchId,
    chosen: &[CardEntryId],
) -> Checked<CardBatchChanged> {
    let mut delete = connection
        .prepare_cached("DELETE FROM card_batch_entries WHERE id = ?1 AND batch_id = ?2")
        .map_err(storage)?;
    let distinct: BTreeSet<CardEntryId> = chosen.iter().copied().collect();
    let mut removed = 0;
    for entry in &distinct {
        removed += delete.execute(params![entry.0, batch.0]).map_err(storage)?;
    }
    Ok(CardBatchChanged {
        batch,
        added: 0,
        removed,
        gone: distinct.len() - removed,
    })
}

/// Moves the chosen entries one place and numbers the batch again from 1.
fn move_entries(
    connection: &Connection,
    batch: CardBatchId,
    chosen: &[CardEntryId],
    direction: Direction,
) -> Checked<CardBatchChanged> {
    let current = entries(connection, batch)?;
    let order: Vec<CardEntryId> = current.iter().map(|(entry, _)| *entry).collect();
    let chosen: BTreeSet<CardEntryId> = chosen.iter().copied().collect();
    let gone = chosen.iter().filter(|entry| !order.contains(entry)).count();
    let mut number = connection
        .prepare_cached("UPDATE card_batch_entries SET position = ?2 WHERE id = ?1")
        .map_err(storage)?;
    for (place, entry) in (1_i64..).zip(moved(&order, &chosen, direction)) {
        number.execute(params![entry.0, place]).map_err(storage)?;
    }
    Ok(CardBatchChanged {
        gone,
        ..unchanged(batch)
    })
}
