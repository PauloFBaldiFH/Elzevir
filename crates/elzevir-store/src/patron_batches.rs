// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once, on SQLite (docs/specs/circulation/patron-batches.md).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, BatchPage, BatchRow, BatchSlice, ChangedPatron, Choice, ChoiceRefusal,
    Decision, MAX_PATRONS, PatronBatchCommand, PatronBatches, PatronChange, PatronFilter, Preview,
    SAMPLE, SLICE,
};
use elzevir_app::patrons::{PatronDeskError, PatronOutput, PatronRefusal};
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// A row of `patron_batch_rows` the batch changed, given back, or left at the undoing.
const CHANGED: i64 = 0;
const GIVEN_BACK: i64 = 1;
const LEFT: i64 = 2;

/// Runs one slice inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    actor: Option<i64>,
    command: &PatronBatchCommand,
) -> Result<PatronOutput, Failed> {
    let slice = match command {
        PatronBatchCommand::Open { asked, change, at } => BatchSlice {
            batch: open(connection, actor, *asked, *change, *at)?,
            changed: Vec::new(),
            left: 0,
            finished: false,
        },
        PatronBatchCommand::Change {
            batch,
            patrons,
            last,
            at,
        } => {
            if patrons.is_empty() || patrons.len() > SLICE {
                return Err(refused(PatronRefusal::BatchSize));
            }
            let change = going_on(connection, *batch)?;
            let changed = change_slice(connection, *batch, patrons, change)?;
            ended(connection, *batch, changed.len(), last.then_some(*at))?;
            BatchSlice {
                batch: *batch,
                left: patrons.len() - changed.len(),
                changed,
                finished: *last,
            }
        }
        PatronBatchCommand::Undo { batch, at } => undo_slice(connection, actor, *batch, *at)?,
    };
    Ok(PatronOutput::Batch(slice))
}

/// The register's row of a new batch (item 1).
fn open(
    connection: &Connection,
    actor: Option<i64>,
    asked: u32,
    change: PatronChange,
    at: Timestamp,
) -> Result<BatchId, StoreError> {
    let change =
        serde_json::to_string(&change).map_err(|error| StoreError::Serialize(error.to_string()))?;
    connection.execute(
        "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
         VALUES ('patrons', ?1, ?2, ?3, ?4)",
        params![change, actor, at.as_second(), asked],
    )?;
    Ok(BatchId(connection.last_insert_rowid()))
}

/// The change of a batch that has not ended nor begun to be undone.
fn going_on(connection: &Connection, batch: BatchId) -> Result<PatronChange, Failed> {
    let found: Option<(bool, PatronChange)> = connection
        .query_row(
            "SELECT finished_at IS NULL AND undone_at IS NULL AND NOT EXISTS (
                 SELECT 1 FROM patron_batch_rows WHERE batch_id = ?1 AND state <> 0), change
             FROM operation_batches WHERE id = ?1 AND domain = 'patrons'",
            [batch.0],
            |row| Ok((row.get(0)?, stored_change(row, 1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refused(PatronRefusal::UnknownBatch)),
        Some((false, _)) => Err(refused(PatronRefusal::BatchEnded)),
        Some((true, change)) => Ok(change),
    }
}

/// Changes the patrons of one slice who do not have the value yet, keeping what was before.
/// A patron gone or anonymized meanwhile is left out (edge case 3).
fn change_slice(
    connection: &Connection,
    batch: BatchId,
    patrons: &[PatronId],
    change: PatronChange,
) -> Result<Vec<PatronId>, StoreError> {
    let mut read = connection
        .prepare_cached("SELECT expires FROM patrons WHERE id = ?1 AND anonymized_at IS NULL")?;
    let mut keep = connection.prepare_cached(
        "INSERT INTO patron_batch_rows (batch_id, patron_id, before, after)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut changed = Vec::with_capacity(patrons.len());
    for patron in patrons {
        let current: Option<String> = read.query_row([patron.0], |row| row.get(0)).optional()?;
        let Some(Decision::Changes(before, after)) = current.map(|value| change.decide(&value))
        else {
            continue;
        };
        write_value(connection, *patron, &after)?;
        keep.execute(params![batch.0, patron.0, before, after])?;
        changed.push(*patron);
    }
    Ok(changed)
}

/// Writes the field; the version moves, so an edit begun before does not undo the batch.
fn write_value(connection: &Connection, patron: PatronId, value: &str) -> rusqlite::Result<usize> {
    connection
        .prepare_cached(
            "UPDATE patrons SET expires = ?2, row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute(params![patron.0, value])
}

fn ended(
    connection: &Connection,
    batch: BatchId,
    changed: usize,
    finished: Option<Timestamp>,
) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE operation_batches SET changed = changed + ?2, finished_at = ?3 WHERE id = ?1",
        params![
            batch.0,
            i64::try_from(changed).unwrap_or(i64::MAX),
            finished.map(Timestamp::as_second)
        ],
    )?;
    Ok(())
}

/// Items 18 to 20: the next rows not touched yet get their value back, unless the patron's
/// value is no longer the batch's. When none is left, the batch is undone.
fn undo_slice(
    connection: &Connection,
    actor: Option<i64>,
    batch: BatchId,
    at: Timestamp,
) -> Result<BatchSlice, Failed> {
    let undone: Option<bool> = connection
        .query_row(
            "SELECT undone_at IS NOT NULL FROM operation_batches
             WHERE id = ?1 AND domain = 'patrons'",
            [batch.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    match undone {
        None => return Err(refused(PatronRefusal::UnknownBatch)),
        Some(true) => return Err(refused(PatronRefusal::BatchUndone)),
        Some(false) => {}
    }
    Ok(give_back(connection, actor, batch, at)?)
}

fn give_back(
    connection: &Connection,
    actor: Option<i64>,
    batch: BatchId,
    at: Timestamp,
) -> Result<BatchSlice, StoreError> {
    let limit = i64::try_from(SLICE).unwrap_or(i64::MAX);
    let rows: Vec<(PatronId, String, bool)> = connection
        .prepare_cached(
            "SELECT r.patron_id, r.before, p.expires = r.after
             FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
             WHERE r.batch_id = ?1 AND r.state = 0 ORDER BY r.patron_id LIMIT ?2",
        )?
        .query_map(params![batch.0, limit], |row| {
            Ok((PatronId(row.get(0)?), row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut mark = connection.prepare_cached(
        "UPDATE patron_batch_rows SET state = ?3 WHERE batch_id = ?1 AND patron_id = ?2",
    )?;
    let touched = rows.len();
    let mut changed = Vec::with_capacity(touched);
    for (patron, before, holds) in rows {
        if holds {
            write_value(connection, patron, &before)?;
            changed.push(patron);
        }
        mark.execute(params![
            batch.0,
            patron.0,
            if holds { GIVEN_BACK } else { LEFT }
        ])?;
    }
    let finished = !connection
        .prepare_cached("SELECT 1 FROM patron_batch_rows WHERE batch_id = ?1 AND state = ?2")?
        .exists(params![batch.0, CHANGED])?;
    if finished {
        connection.execute(
            "UPDATE operation_batches SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
            params![batch.0, at.as_second(), actor],
        )?;
    }
    Ok(BatchSlice {
        batch,
        left: touched - changed.len(),
        changed,
        finished,
    })
}

/// A patron with the value of the field, before the change decides.
struct Candidate {
    patron: PatronId,
    cardnumber: String,
    surname: String,
    first_name: Option<String>,
    current: String,
}

const CANDIDATE: &str =
    "SELECT id, cardnumber, surname, coalesce(preferred_name, first_name), expires
     FROM patrons WHERE anonymized_at IS NULL";

fn candidate(row: &Row<'_>) -> rusqlite::Result<Candidate> {
    Ok(Candidate {
        patron: PatronId(row.get(0)?),
        cardnumber: row.get(1)?,
        surname: row.get(2)?,
        first_name: row.get(3)?,
        current: row.get(4)?,
    })
}

/// The patrons of a filter, by surname and first name, or how many when they are too many.
fn filtered(
    connection: &Connection,
    filter: &PatronFilter,
) -> rusqlite::Result<Result<Vec<Candidate>, usize>> {
    const MATCHES: &str = " AND (?1 IS NULL OR category_id = ?1)
         AND (?2 IS NULL OR branch_id = ?2)
         AND (?3 IS NULL OR expires >= ?3) AND (?4 IS NULL OR expires <= ?4)
         AND (?5 IS NULL OR category_id IS ?1 OR category_id <> ?5)";
    let values = params![
        filter.category.map(|id| id.0),
        filter.branch.map(|id| id.0),
        filter.expires_from.map(|day| day.to_string()),
        filter.expires_to.map(|day| day.to_string()),
        filter.waiting.map(|id| id.0),
    ];
    let total: i64 = connection.query_row(
        &format!("SELECT count(*) FROM patrons WHERE anonymized_at IS NULL{MATCHES}"),
        values,
        |row| row.get(0),
    )?;
    let total = usize::try_from(total).unwrap_or(usize::MAX);
    if total > MAX_PATRONS {
        return Ok(Err(total));
    }
    connection
        .prepare(&format!(
            "{CANDIDATE}{MATCHES} ORDER BY surname, coalesce(preferred_name, first_name), id"
        ))?
        .query_map(values, candidate)?
        .collect::<rusqlite::Result<_>>()
        .map(Ok)
}

/// The patrons of a list of card numbers, a replaced card included, each once and by
/// surname and first name, and the numbers that are nobody's (item 5).
fn listed(
    connection: &Connection,
    cards: &[String],
) -> rusqlite::Result<(Vec<Candidate>, Vec<String>)> {
    let found = crate::card_batch_reads::read_by_card(connection, cards)?;
    let mut one = connection.prepare(&format!("{CANDIDATE} AND id = ?1"))?;
    let mut patrons = Vec::with_capacity(cards.len());
    let mut not_found = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (card, id) in cards.iter().zip(found) {
        match id {
            None => not_found.push(card.clone()),
            Some(id) if seen.insert(id) => patrons.push(one.query_row([id.0], candidate)?),
            Some(_) => {}
        }
    }
    patrons.sort_by(|left, right| {
        (&left.surname, &left.first_name, left.patron).cmp(&(
            &right.surname,
            &right.first_name,
            right.patron,
        ))
    });
    Ok((patrons, not_found))
}

fn preview(
    connection: &Connection,
    choice: &Choice,
    change: PatronChange,
) -> rusqlite::Result<Result<Preview, ChoiceRefusal>> {
    let (patrons, not_found) = match choice {
        Choice::Cards(cards) => listed(connection, cards)?,
        Choice::Filter(filter) => match filtered(connection, filter)? {
            Ok(patrons) => (patrons, Vec::new()),
            Err(total) => return Ok(Err(ChoiceRefusal::TooMany(total))),
        },
    };
    let mut shown = Preview {
        not_found,
        ..Preview::default()
    };
    for patron in patrons {
        match change.decide(&patron.current) {
            Decision::AlreadyRight => shown.right += 1,
            Decision::Changes(before, after) => {
                shown.changing.push(patron.patron);
                if shown.sample.len() < SAMPLE {
                    shown.sample.push(ChangedPatron {
                        patron: patron.patron,
                        cardnumber: patron.cardnumber,
                        surname: patron.surname,
                        first_name: patron.first_name,
                        before,
                        after,
                        since: None,
                    });
                }
            }
        }
    }
    Ok(Ok(shown))
}

/// A batch with the logins it names; the callers add `WHERE` and the order.
const BATCHES: &str = "SELECT b.id, b.change, a.login, b.started_at, b.finished_at IS NOT NULL,
            b.asked, b.changed, b.undone_at, u.login
     FROM operation_batches b
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by
     WHERE b.domain = 'patrons'";

fn batch_row(row: &Row<'_>) -> rusqlite::Result<BatchRow> {
    let moment = |column: usize, seconds: i64| {
        Timestamp::from_second(seconds).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, Box::new(error))
        })
    };
    let undone: Option<i64> = row.get(7)?;
    Ok(BatchRow {
        id: BatchId(row.get(0)?),
        change: stored_change(row, 1)?,
        author: row.get(2)?,
        started_at: moment(3, row.get(3)?)?,
        finished: row.get(4)?,
        asked: count(row.get(5)?),
        changed: count(row.get(6)?),
        undone: match undone {
            None => None,
            Some(seconds) => Some((moment(7, seconds)?, row.get(8)?)),
        },
    })
}

/// The change as the register keeps it.
fn stored_change(row: &Row<'_>, column: usize) -> rusqlite::Result<PatronChange> {
    serde_json::from_str(&row.get::<_, String>(column)?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn page_limits(page: usize) -> (i64, i64) {
    let skipped = page.saturating_sub(1).saturating_mul(BATCH_PAGE);
    (
        i64::try_from(BATCH_PAGE).unwrap_or(i64::MAX),
        i64::try_from(skipped).unwrap_or(i64::MAX),
    )
}

fn one_batch(
    connection: &Connection,
    id: BatchId,
    page: usize,
) -> rusqlite::Result<Option<BatchPage>> {
    let Some(batch) = connection
        .query_row(&format!("{BATCHES} AND b.id = ?1"), [id.0], batch_row)
        .optional()?
    else {
        return Ok(None);
    };
    let (total, to_undo, changed_since): (i64, i64, i64) = connection.query_row(
        "SELECT count(*),
                coalesce(sum(r.state = 0 AND p.expires = r.after), 0),
                coalesce(sum(r.state = 2 OR (r.state = 0 AND p.expires <> r.after)), 0)
         FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id WHERE r.batch_id = ?1",
        [id.0],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (limit, offset) = page_limits(page);
    let patrons = connection
        .prepare_cached(
            "SELECT p.id, p.cardnumber, p.surname, coalesce(p.preferred_name, p.first_name),
                    r.before, r.after,
                    iif(r.state = 2 OR (r.state = 0 AND p.expires <> r.after), p.expires, NULL)
             FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
             WHERE r.batch_id = ?1
             ORDER BY p.surname, coalesce(p.preferred_name, p.first_name), p.id
             LIMIT ?2 OFFSET ?3",
        )?
        .query_map(params![id.0, limit, offset], |row| {
            Ok(ChangedPatron {
                patron: PatronId(row.get(0)?),
                cardnumber: row.get(1)?,
                surname: row.get(2)?,
                first_name: row.get(3)?,
                before: row.get(4)?,
                after: row.get(5)?,
                since: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let size = |value: i64| usize::try_from(value).unwrap_or(0);
    Ok(Some(BatchPage {
        batch,
        patrons,
        total: size(total),
        to_undo: size(to_undo),
        changed_since: size(changed_since),
    }))
}

fn unavailable(error: impl std::fmt::Display) -> PatronDeskError {
    PatronDeskError::Unavailable(error.to_string())
}

impl PatronBatches for ElzevirStore {
    fn preview(
        &self,
        choice: &Choice,
        change: &PatronChange,
    ) -> Result<Result<Preview, ChoiceRefusal>, PatronDeskError> {
        self.readers()
            .read(|c| preview(c, choice, *change))
            .map_err(unavailable)
    }

    fn batches(&self, page: usize) -> Result<(Vec<BatchRow>, usize), PatronDeskError> {
        let (limit, offset) = page_limits(page);
        self.readers()
            .read(|c| {
                let rows = c
                    .prepare_cached(&format!("{BATCHES} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2"))?
                    .query_map([limit, offset], batch_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let total: i64 = c.query_row(
                    "SELECT count(*) FROM operation_batches WHERE domain = 'patrons'",
                    [],
                    |row| row.get(0),
                )?;
                Ok::<_, rusqlite::Error>((rows, usize::try_from(total).unwrap_or(0)))
            })
            .map_err(unavailable)
    }

    fn changes_of(
        &self,
        patron: PatronId,
    ) -> Result<Vec<(BatchId, PatronChange, String, String)>, PatronDeskError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT r.batch_id, b.change, r.before, r.after
                     FROM patron_batch_rows r JOIN operation_batches b ON b.id = r.batch_id
                     WHERE r.patron_id = ?1 ORDER BY r.batch_id",
                )?
                .query_map([patron.0], |row| {
                    Ok((
                        BatchId(row.get(0)?),
                        stored_change(row, 1)?,
                        row.get(2)?,
                        row.get(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn batch(&self, id: BatchId, page: usize) -> Result<Option<BatchPage>, PatronDeskError> {
        self.readers()
            .read(|c| one_batch(c, id, page))
            .map_err(unavailable)
    }
}
