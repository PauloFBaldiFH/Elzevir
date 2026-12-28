// SPDX-License-Identifier: GPL-3.0-or-later
//! Batches of requests followed together
//! (docs/specs/circulation/interlibrary-loan.md, section 13).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::batches::{
    BATCHES_PAGE_SIZE, Batch, BatchCommand, BatchDetails, BatchError, BatchId, BatchPage,
    BatchRefusal, BatchRow, Batches, Filling, MAX_WORKS,
};
use elzevir_app::interlibrary::requests::{QueueQuery, RequestDetails, RequestId, RequestRefusal};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput, InterlibraryRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::requests::{Failed, at, create, refused as request_refused, storage};
use crate::cached::CachedStatements;
use crate::items_apart::{kept_to, kept_to_actor};
use crate::patron_sight::branches;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

const fn refused(refusal: BatchRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Batch(
        refusal,
    )))
}

/// Applies one command.
pub(super) fn apply(
    tx: &WriteTx<'_>,
    command: &BatchCommand,
) -> Result<InterlibraryOutput, Failed> {
    let (batch, requests) = match command {
        BatchCommand::Add(details) => (add(tx, details)?, Vec::new()),
        BatchCommand::Change {
            batch,
            row_version,
            details,
        } => {
            change(tx, (*batch, *row_version), details)?;
            (*batch, Vec::new())
        }
        BatchCommand::Delete { batch, row_version } => {
            read(tx, (*batch, *row_version))?;
            (*batch, delete(tx.connection(), *batch).map_err(storage)?)
        }
        BatchCommand::Fill { batch, filling } => (*batch, fill(tx, *batch, filling)?),
    };
    Ok(InterlibraryOutput::Batch(batch, requests))
}

/// The branch and the version of `batch`, when the account works at the branch.
fn there(tx: &WriteTx<'_>, batch: BatchId) -> Result<Option<(BranchId, i64)>, Failed> {
    let found = tx
        .connection()
        .query_row_cached(
            "SELECT branch_id, row_version FROM interlibrary_batches WHERE id = ?1",
            params![batch.0],
            |row| Ok((BranchId(row.get(0)?), row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let kept = kept_to(tx)?;
    Ok(found.filter(|(branch, _)| kept.covers(*branch)))
}

/// The batch is there, as the person read it.
fn read(tx: &WriteTx<'_>, (batch, version): (BatchId, i64)) -> Result<(), Failed> {
    match there(tx, batch)? {
        None => Err(refused(BatchRefusal::Unknown)),
        Some((_, now)) if now != version => Err(refused(BatchRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// The batch, other than `own`, that has `name`, whatever the case, the accents and the
/// spaces.
fn named(
    connection: &Connection,
    own: Option<BatchId>,
    name: &str,
) -> rusqlite::Result<Option<String>> {
    let name = folded(name);
    let mut statement = connection.prepare_cached("SELECT id, name FROM interlibrary_batches")?;
    let batches = statement.query_map([], |row| {
        Ok((BatchId(row.get(0)?), row.get::<_, String>(1)?))
    })?;
    for found in batches {
        let (id, other) = found?;
        if Some(id) != own && folded(&other) == name {
            return Ok(Some(other));
        }
    }
    Ok(None)
}

/// The details as stored, at a branch where the account works.
fn taken(
    tx: &WriteTx<'_>,
    own: Option<BatchId>,
    details: &BatchDetails,
) -> Result<BatchDetails, Failed> {
    let details = details.checked().map_err(refused)?;
    let known = tx
        .connection()
        .query_row_cached(
            "SELECT 1 FROM branches WHERE id = ?1",
            params![details.branch.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(BatchRefusal::UnknownBranch));
    }
    if !kept_to(tx)?.covers(details.branch) {
        return Err(refused(BatchRefusal::OtherBranch));
    }
    match named(tx.connection(), own, &details.name).map_err(storage)? {
        Some(other) => Err(refused(BatchRefusal::Repeated(other))),
        None => Ok(details),
    }
}

/// Koha: `Koha::ILL::Batch::create_and_log`.
fn add(tx: &WriteTx<'_>, details: &BatchDetails) -> Result<BatchId, Failed> {
    let details = taken(tx, None, details)?;
    tx.connection()
        .execute_cached(
            "INSERT INTO interlibrary_batches (name, branch_id, note) VALUES (?1, ?2, ?3)",
            params![details.name, details.branch.0, details.note],
        )
        .map_err(storage)?;
    Ok(BatchId(tx.connection().last_insert_rowid()))
}

/// Koha: `Koha::ILL::Batch::update_and_log`.
fn change(
    tx: &WriteTx<'_>,
    (batch, version): (BatchId, i64),
    details: &BatchDetails,
) -> Result<(), Failed> {
    read(tx, (batch, version))?;
    let details = taken(tx, Some(batch), details)?;
    tx.connection()
        .execute_cached(
            "UPDATE interlibrary_batches
             SET name = ?2, branch_id = ?3, note = ?4, row_version = row_version + 1
             WHERE id = ?1",
            params![batch.0, details.name, details.branch.0, details.note],
        )
        .map_err(storage)?;
    Ok(())
}

/// Deletes the batch, and says which requests it had, which stay.
///
/// Koha: `Koha::ILL::Batch::delete_and_log`; `illrequests.batch_id`, `ON DELETE SET NULL`.
fn delete(connection: &Connection, batch: BatchId) -> rusqlite::Result<Vec<RequestId>> {
    let requests = connection
        .prepare_cached("SELECT id FROM interlibrary_requests WHERE batch_id = ?1 ORDER BY id")?
        .query_map([batch.0], |row| row.get(0).map(RequestId))?
        .collect::<rusqlite::Result<_>>()?;
    connection.execute_cached(
        "UPDATE interlibrary_requests SET batch_id = NULL, row_version = row_version + 1
         WHERE batch_id = ?1",
        [batch.0],
    )?;
    connection.execute_cached("DELETE FROM interlibrary_batches WHERE id = ?1", [batch.0])?;
    Ok(requests)
}

/// Makes a request of each work, at the branch of the batch. The first one refused undoes
/// them all (item 105).
fn fill(tx: &WriteTx<'_>, batch: BatchId, filling: &Filling) -> Result<Vec<RequestId>, Failed> {
    let Some((branch, _)) = there(tx, batch)? else {
        return Err(refused(BatchRefusal::Unknown));
    };
    if filling.works.is_empty() {
        return Err(refused(BatchRefusal::NoWork));
    }
    if filling.works.len() > MAX_WORKS {
        return Err(refused(BatchRefusal::TooMany(filling.works.len())));
    }
    let mut made = Vec::with_capacity(filling.works.len());
    for (line, work) in (1..).zip(&filling.works) {
        let details = RequestDetails {
            work: work.clone(),
            branch,
            needed_by: filling.needed_by,
            note: String::new(),
        };
        let who = (filling.asker, filling.kind, filling.terms.as_ref());
        let request = create(tx, who, &details, (filling.on, filling.past_limit))
            .map_err(|failed| of_line(line, failed))?;
        put(tx.connection(), request, Some(batch)).map_err(storage)?;
        made.push(request);
    }
    Ok(made)
}

/// The refusal of a request as one of the batch.
fn of_line(line: usize, failed: Failed) -> Failed {
    match failed {
        CommandFailed::Rejected(WriteRefusal::Interlibrary(InterlibraryRefusal::Request(why))) => {
            refused(BatchRefusal::of_line(line, why))
        }
        other => other,
    }
}

fn put(
    connection: &Connection,
    request: RequestId,
    batch: Option<BatchId>,
) -> rusqlite::Result<()> {
    connection.execute_cached(
        "UPDATE interlibrary_requests SET batch_id = ?2 WHERE id = ?1",
        params![request.0, batch.map(|batch| batch.0)],
    )?;
    Ok(())
}

/// Puts a request in a batch, or takes it out, in any state (item 101), and says which
/// batches it left and entered.
pub(super) fn place(
    tx: &WriteTx<'_>,
    asked: (RequestId, i64),
    batch: Option<BatchId>,
) -> Result<InterlibraryOutput, Failed> {
    let kept = at(tx, asked)?;
    if let Some(batch) = batch
        && there(tx, batch)?.is_none()
    {
        return Err(request_refused(RequestRefusal::UnknownBatch));
    }
    let connection = tx.connection();
    let was: Option<i64> = connection
        .query_row_cached(
            "SELECT batch_id FROM interlibrary_requests WHERE id = ?1",
            params![kept.id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let was = was.map(BatchId);
    if was == batch {
        return Ok(InterlibraryOutput::Placed(kept.id, Vec::new()));
    }
    put(connection, kept.id, batch).map_err(storage)?;
    connection
        .execute_cached(
            "UPDATE interlibrary_requests SET row_version = row_version + 1 WHERE id = ?1",
            params![kept.id.0],
        )
        .map_err(storage)?;
    let moved = was.into_iter().chain(batch).collect();
    Ok(InterlibraryOutput::Placed(kept.id, moved))
}

/// The batches a request may be put in by `actor`, by name.
pub(super) fn choices(
    connection: &Connection,
    actor: StaffId,
) -> Result<Vec<(BatchId, String)>, StoreError> {
    let kept = branches(&kept_to_actor(connection, actor.0)?);
    let mut found: Vec<(BatchId, String)> = connection
        .prepare_cached(
            "SELECT id, name FROM interlibrary_batches
             WHERE ?1 IS NULL OR branch_id IN (SELECT value FROM json_each(?1))",
        )?
        .query_map([kept], |row| Ok((BatchId(row.get(0)?), row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    found.sort_by_cached_key(|(id, name)| (folded(name), *id));
    Ok(found)
}

fn page(
    connection: &Connection,
    actor: StaffId,
    asked: &str,
    offset: usize,
) -> Result<BatchPage, StoreError> {
    let asked = folded(asked);
    let words: Vec<&str> = asked.split_whitespace().collect();
    let mut found = choices(connection, actor)?;
    found.retain(|(_, name)| {
        let name = folded(name);
        words.iter().all(|word| name.contains(word))
    });
    found.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
    let kept = branches(&kept_to_actor(connection, actor.0)?);
    // Those of the branches where the account works are the ones it sees (item 107).
    let mut counted = connection.prepare_cached(
        "SELECT b.name, count(r.id), count(r.finished_on)
         FROM interlibrary_batches g JOIN branches b ON b.id = g.branch_id
         LEFT JOIN interlibrary_requests r ON r.batch_id = g.id
              AND (?2 IS NULL OR r.branch_id IN (SELECT value FROM json_each(?2)))
         WHERE g.id = ?1 GROUP BY g.id",
    )?;
    let total = found.len();
    let mut rows = Vec::new();
    for (id, name) in found.into_iter().skip(offset).take(BATCHES_PAGE_SIZE) {
        rows.push(counted.query_row(params![id.0, kept], |row| {
            let (all, ended) = (super::count_at(row, 1)?, super::count_at(row, 2)?);
            Ok(BatchRow {
                id,
                name,
                branch: row.get(0)?,
                open: all.saturating_sub(ended),
                ended,
            })
        })?);
    }
    Ok(BatchPage { total, rows })
}

/// The batch, or that the account does not work at its branch.
fn one(
    connection: &Connection,
    actor: StaffId,
    batch: BatchId,
) -> Result<Option<Result<Batch, BatchError>>, StoreError> {
    let found = connection
        .prepare_cached(
            "SELECT g.name, g.branch_id, g.note, b.name, g.row_version
             FROM interlibrary_batches g JOIN branches b ON b.id = g.branch_id WHERE g.id = ?1",
        )?
        .query_row([batch.0], |row| {
            Ok(Batch {
                id: batch,
                details: BatchDetails {
                    name: row.get(0)?,
                    branch: BranchId(row.get(1)?),
                    note: row.get(2)?,
                },
                branch: row.get(3)?,
                counts: Default::default(),
                row_version: row.get(4)?,
            })
        })
        .optional()?;
    let Some(found) = found else {
        return Ok(None);
    };
    if !kept_to_actor(connection, actor.0)?.covers(found.details.branch) {
        return Ok(Some(Err(BatchError::Elsewhere)));
    }
    let of_batch = QueueQuery {
        asked_by: actor,
        next: None,
        words: String::new(),
        branch: None,
        batch: Some(batch),
        news: false,
        offset: 0,
    };
    let counts = super::request_reads::counts(connection, &of_batch)?;
    Ok(Some(Ok(Batch { counts, ..found })))
}

fn unavailable(error: impl std::fmt::Display) -> BatchError {
    BatchError::Unavailable(error.to_string())
}

impl Batches for ElzevirStore {
    fn batches(&self, actor: StaffId, asked: &str, offset: usize) -> Result<BatchPage, BatchError> {
        self.readers()
            .read(|connection| page(connection, actor, asked, offset))
            .map_err(unavailable)
    }

    fn batch(&self, actor: StaffId, batch: BatchId) -> Result<Option<Batch>, BatchError> {
        self.readers()
            .read(|connection| one(connection, actor, batch))
            .map_err(unavailable)?
            .transpose()
    }

    fn change_batch(&self, actor: StaffId, command: BatchCommand) -> Result<BatchId, BatchError> {
        let command = WriteCommand::Interlibrary(InterlibraryCommand::Batch(command));
        let pending = self
            .submit_as(actor.0, command)
            .map_err(|error| match error {
                SubmitError::Busy => BatchError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Interlibrary(InterlibraryOutput::Batch(batch, _))) => Ok(batch),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Interlibrary(
                InterlibraryRefusal::Batch(refusal),
            ))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(BatchError::Denied),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}

/// Writes a batch of Koha at the first of its branches that is here; whether it was written
/// (item 109).
pub(super) fn bring(
    connection: &Connection,
    koha: &elzevir_app::koha_migration::KohaRequestBatch,
) -> Result<bool, Failed> {
    for code in &koha.branches {
        let Ok(branch) = crate::koha_circulation::branch(connection, code)? else {
            continue;
        };
        let taken = named(connection, None, &koha.name).map_err(storage)?;
        let number = koha.number;
        let name = if koha.name.is_empty() {
            format!("Koha {number}")
        } else if taken.is_some() {
            // Cut before it, for the number to fit.
            let short: String = koha.name.chars().take(75).collect();
            format!("{short} (Koha {number})")
        } else {
            koha.name.clone()
        };
        connection
            .execute_cached(
                "INSERT INTO interlibrary_batches (id, name, branch_id, note)
                 VALUES (?1, ?2, ?3, ?4)",
                params![number, name, branch, koha.note],
            )
            .map_err(storage)?;
        return Ok(true);
    }
    Ok(false)
}
