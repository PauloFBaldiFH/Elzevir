// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's card batches written by the switch (docs/specs/circulation/patron-cards.md,
//! item 47). Koha's `creator_batches.batch_id` stays in `koha_keys`, kind 24, never in the
//! rows.
//!
//! As the label batches come (`koha_label_batches`): each batch's patrons are found among
//! those the switch brought, and every batch comes in one transaction, first those whose
//! Koha number no card batch has, keeping it, then the rest after the highest number.

use elzevir_app::card_batches::{CardBatchId, MAX_ENTRIES};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaCardBatch, KohaCardBatchOutcome, KohaCardBatchWritten};
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_migration::Keyed;
use crate::{CommandFailed, StoreError, WriteTx};

/// `koha_keys.kind` of a card batch.
const BATCH_KEY: i64 = 24;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// A batch's patrons found, and what was left out.
struct Found {
    patrons: Vec<i64>,
    left_out: usize,
    cut: usize,
}

/// Writes Koha's card batches, in Koha's order.
pub(crate) fn apply(tx: &WriteTx<'_>, batches: &[KohaCardBatch]) -> Written<WriteOutput> {
    let connection = tx.connection();
    let mut written = Vec::with_capacity(batches.len());
    let mut waiting = Vec::new();
    for batch in batches {
        let found = patrons(connection, batch).map_err(storage)?;
        let mut result = KohaCardBatchWritten {
            koha_id: batch.koha_id,
            outcome: KohaCardBatchOutcome::Empty,
            entries: found.patrons.len(),
            left_out: found.left_out,
            cut: found.cut,
        };
        if !found.patrons.is_empty() {
            match earlier(connection, batch.koha_id).map_err(storage)? {
                Some(number) => {
                    result.outcome = again(connection, number, batch, &found.patrons)?;
                }
                None if is_free(connection, batch.koha_id).map_err(storage)? => {
                    let wanted = i64::try_from(batch.koha_id).ok();
                    let number = insert(tx, wanted, batch, &found.patrons)?;
                    result.outcome = KohaCardBatchOutcome::Added(number);
                }
                None => waiting.push((written.len(), found.patrons)),
            }
        }
        written.push(result);
    }
    for (index, patrons) in waiting {
        let (Some(result), Some(batch)) = (written.get_mut(index), batches.get(index)) else {
            continue;
        };
        result.outcome = KohaCardBatchOutcome::Added(insert(tx, None, batch, &patrons)?);
    }
    Ok(WriteOutput::KohaCardBatchesMigrated(written))
}

/// The patrons the switch brought for the batch's entries, in order, up to
/// [`MAX_ENTRIES`]; an anonymized patron is one that is no longer there.
fn patrons(connection: &Connection, batch: &KohaCardBatch) -> rusqlite::Result<Found> {
    let mut statement = connection.prepare_cached(
        "SELECT p.id FROM koha_keys k JOIN patrons p ON p.id = k.local_id
         WHERE k.kind = ?1 AND k.koha_key = ?2 AND p.anonymized_at IS NULL",
    )?;
    let mut found = Found {
        patrons: Vec::new(),
        left_out: batch.numberless,
        cut: 0,
    };
    for borrowernumber in &batch.patrons {
        let patron = statement
            .query_row(
                params![Keyed::Patron as i64, borrowernumber.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        match patron {
            Some(patron) if found.patrons.len() < MAX_ENTRIES => found.patrons.push(patron),
            Some(_) => found.cut += 1,
            None => found.left_out += 1,
        }
    }
    Ok(found)
}

/// The card batch an earlier switch brought for this Koha number, if it is still here.
fn earlier(connection: &Connection, koha_id: u64) -> rusqlite::Result<Option<CardBatchId>> {
    connection
        .query_row(
            "SELECT b.id FROM koha_keys k JOIN card_batches b ON b.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![BATCH_KEY, koha_id.to_string()],
            |row| row.get(0).map(CardBatchId),
        )
        .optional()
}

/// Whether no card batch has this number.
fn is_free(connection: &Connection, number: u64) -> rusqlite::Result<bool> {
    let Ok(number) = i64::try_from(number) else {
        return Ok(false);
    };
    let taken = connection
        .query_row("SELECT 1 FROM card_batches WHERE id = ?1", [number], |_| {
            Ok(())
        })
        .optional()?;
    Ok(taken.is_none())
}

/// Writes a new card batch, with `number` or else the next after the highest ever used.
fn insert(
    tx: &WriteTx<'_>,
    number: Option<i64>,
    batch: &KohaCardBatch,
    patrons: &[i64],
) -> Written<CardBatchId> {
    let connection = tx.connection();
    let created = batch.created_at.or(batch.changed_at);
    let changed = batch.changed_at.or(created);
    connection
        .execute(
            "INSERT INTO card_batches
                 (id, description, created_at, created_by, changed_at, changed_by)
             VALUES (?1, ?2,
                     coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?3, 'unixepoch'),
                              strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                     ?4,
                     coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?5, 'unixepoch'),
                              strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                     ?4)",
            params![number, batch.description, created, tx.actor(), changed],
        )
        .map_err(storage)?;
    let id = CardBatchId(connection.last_insert_rowid());
    entries(connection, id, patrons).map_err(storage)?;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![BATCH_KEY, batch.koha_id.to_string(), id.0],
        )
        .map_err(storage)?;
    Ok(id)
}

/// A batch an earlier switch brought: left as it is when Koha's description and entries
/// are still its own, else updated in place (labels.md, item 30).
fn again(
    connection: &Connection,
    number: CardBatchId,
    batch: &KohaCardBatch,
    patrons: &[i64],
) -> Written<KohaCardBatchOutcome> {
    let description: Option<String> = connection
        .query_row(
            "SELECT description FROM card_batches WHERE id = ?1",
            [number.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let mut statement = connection
        .prepare_cached(
            "SELECT patron_id FROM card_batch_entries WHERE batch_id = ?1 ORDER BY position, id",
        )
        .map_err(storage)?;
    let held = statement
        .query_map([number.0], |row| row.get::<_, i64>(0))
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(storage)?;
    if description == batch.description && held == patrons {
        return Ok(KohaCardBatchOutcome::Unchanged(number));
    }
    connection
        .execute(
            "UPDATE card_batches SET description = ?2,
                 changed_at = coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?3, 'unixepoch'),
                                       strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
             WHERE id = ?1",
            params![number.0, batch.description, batch.changed_at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "DELETE FROM card_batch_entries WHERE batch_id = ?1",
            [number.0],
        )
        .map_err(storage)?;
    entries(connection, number, patrons).map_err(storage)?;
    Ok(KohaCardBatchOutcome::Updated(number))
}

/// The batch's entries, at positions from 1.
fn entries(connection: &Connection, batch: CardBatchId, patrons: &[i64]) -> rusqlite::Result<()> {
    let mut statement = connection.prepare_cached(
        "INSERT INTO card_batch_entries (batch_id, position, patron_id) VALUES (?1, ?2, ?3)",
    )?;
    for (position, patron) in (1_i64..).zip(patrons) {
        statement.execute(params![batch.0, position, patron])?;
    }
    Ok(())
}
