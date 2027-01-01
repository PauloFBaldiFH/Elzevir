// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once, on SQLite (docs/specs/circulation/patron-batches.md).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, BatchPage, BatchRow, BatchSlice, CategoryValue, ChangedPatron, Choice,
    ChoiceRefusal, Decision, HeldValue, MAX_PATRONS, Obstacle, PatronBatchCommand, PatronBatches,
    PatronChange, PatronFilter, Preview, SAMPLE, SLICE, checked_new_value,
};
use elzevir_app::patron_fields::PatronFieldLine;
use elzevir_app::patrons::{PatronDeskError, PatronOutput, PatronRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::{AgeRange, AgeSide};
use elzevir_domain::enrolment_fee::EnrolmentCharge;
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId, PatronId};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};

use crate::outside_ages::{OVER, UNDER, rest, year};
use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// A row of `patron_batch_rows` the batch changed, given back, or left at the undoing.
const CHANGED: i64 = 0;
pub(crate) const GIVEN_BACK: i64 = 1;
const LEFT: i64 = 2;

/// The value a change touches in patron `p`, as its rows keep it and as
/// [`PatronChange::decide`] reads it. The notices are found by the index of their table.
const CURRENT: &str = "CASE :what
    WHEN 'expires' THEN p.expires
    WHEN 'branch' THEN CAST(p.branch_id AS TEXT)
    WHEN 'category' THEN json_object(
        'category', p.category_id,
        'expires', iif(:ends, p.expires, NULL),
        'notices', json(iif(:notices, (
            SELECT json_group_array(json_array(d.kind, d.days, d.digest, d.email, d.sms))
            FROM (SELECT * FROM due_notice_preferences
                  WHERE coalesce(patron_id, 0) = p.id AND coalesce(category_id, 0) = 0
                  ORDER BY kind) d), NULL)))
    WHEN 'field' THEN (
        SELECT json_group_array(coalesce(v.option_id, v.text))
        FROM (SELECT option_id, text FROM patron_field_values
              WHERE patron_id = p.id AND field_id = :field ORDER BY id) v)
    END";

/// What stands in the way of a change in patron `p`: a number of [`obstacle`], or `NULL`.
const OBSTACLE: &str = "CASE :what
    WHEN 'field' THEN iif(EXISTS (
        SELECT 1 FROM patron_field_categories c WHERE c.field_id = :field)
        AND NOT EXISTS (SELECT 1 FROM patron_field_categories c
                        WHERE c.field_id = :field AND c.category_id = p.category_id), 1, NULL)
    WHEN 'category' THEN CASE
        WHEN p.category_id = :waiting THEN 2
        WHEN EXISTS (SELECT 1 FROM patron_categories c
                     WHERE c.id = :category AND c.guarantee = 0)
             AND EXISTS (SELECT 1 FROM patron_guarantors g WHERE g.guarantee_id = p.id)
        THEN 3 END
    END";

const fn obstacle(number: i64) -> Option<Obstacle> {
    match number {
        1 => Some(Obstacle::OtherCategory),
        2 => Some(Obstacle::Waiting),
        3 => Some(Obstacle::Guarantor),
        _ => None,
    }
}

type Named<'a> = Vec<(&'static str, &'a dyn ToSql)>;

/// What [`CURRENT`] and [`OBSTACLE`] ask of a change.
struct Asked {
    what: &'static str,
    ends: bool,
    notices: bool,
    field: Option<i64>,
    category: Option<i64>,
    waiting: Option<i64>,
}

impl Asked {
    fn of(change: &PatronChange) -> Self {
        let plain = |what| Self {
            what,
            ends: false,
            notices: false,
            field: None,
            category: None,
            waiting: None,
        };
        match change {
            PatronChange::Expires(_) => plain("expires"),
            PatronChange::Branch(_) => plain("branch"),
            PatronChange::Category(new) => Self {
                ends: new.expires.is_some(),
                notices: new.notices,
                category: Some(new.category.0),
                waiting: new.waiting.map(|id| id.0),
                ..plain("category")
            },
            PatronChange::Field(new) => Self {
                field: Some(new.field.0),
                ..plain("field")
            },
        }
    }

    /// The parameters of a statement with [`CURRENT`], and `others`.
    fn with<'a>(&'a self, others: &[(&'static str, &'a dyn ToSql)]) -> Named<'a> {
        let mut named: Named<'a> = vec![
            (":what", &self.what),
            (":ends", &self.ends),
            (":notices", &self.notices),
            (":field", &self.field),
        ];
        named.extend_from_slice(others);
        named
    }

    /// The parameters of a statement with [`CURRENT`] and [`OBSTACLE`], and `others`.
    fn deciding<'a>(&'a self, others: &[(&'static str, &'a dyn ToSql)]) -> Named<'a> {
        let mut named = self.with(others);
        named.push((":category", &self.category));
        named.push((":waiting", &self.waiting));
        named
    }
}

/// Runs one slice inside the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &PatronBatchCommand,
) -> Result<PatronOutput, Failed> {
    let (connection, actor) = (tx.connection(), tx.actor());
    let slice = match command {
        PatronBatchCommand::Open { asked, change, at } => BatchSlice {
            batch: open(connection, actor, *asked, change, *at)?,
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
            check(connection, &change)?;
            let changed = change_slice(tx, *batch, patrons, &change)?;
            ended(connection, *batch, changed.len(), last.then_some(*at))?;
            BatchSlice {
                batch: *batch,
                left: patrons.len() - changed.len(),
                changed,
                finished: *last,
            }
        }
        PatronBatchCommand::Undo { batch, at } => undo_slice(tx, *batch, *at)?,
    };
    Ok(PatronOutput::Batch(slice))
}

/// Refuses a change to what does not exist, or to a field that takes no such value (item
/// 24, edge case 8).
fn check(connection: &Connection, change: &PatronChange) -> Result<(), Failed> {
    let exists = |sql: &str, id: i64| -> Result<bool, StoreError> {
        Ok(connection.prepare_cached(sql)?.exists([id])?)
    };
    match change {
        PatronChange::Expires(_) => Ok(()),
        PatronChange::Category(new) => {
            if exists(CATEGORY_EXISTS, new.category.0)? {
                Ok(())
            } else {
                Err(refused(PatronRefusal::UnknownCategory))
            }
        }
        PatronChange::Branch(branch) => {
            if exists(BRANCH_EXISTS, branch.0)? {
                Ok(())
            } else {
                Err(refused(PatronRefusal::UnknownBranch))
            }
        }
        PatronChange::Field(new) => {
            let fields = crate::patron_fields::fields(connection)?;
            // A batch shows what it changes, and sensitive data stays covered
            // (patron-attributes.md, item 30).
            let open = |field: &&PatronFieldLine| field.id == new.field && !field.spec.sensitive();
            let Some(field) = fields.iter().find(open) else {
                return Err(refused(PatronRefusal::UnknownField));
            };
            checked_new_value(field, new.value.clone()).map_err(refused)?;
            Ok(())
        }
    }
}

/// Whether the patron paid any of the fee the batch posted, or had it reduced, for a row `r`:
/// the undoing leaves them as they are (enrolment-fee.md, item 9).
const PAID: &str = "EXISTS (SELECT 1 FROM account_lines l
                             WHERE l.id = r.fee_id AND l.outstanding <> l.amount)";
const CATEGORY_EXISTS: &str = "SELECT 1 FROM patron_categories WHERE id = ?1";
const BRANCH_EXISTS: &str = "SELECT 1 FROM branches WHERE id = ?1";

/// The register's row of a new batch (item 1).
fn open(
    connection: &Connection,
    actor: Option<i64>,
    asked: u32,
    change: &PatronChange,
    at: Timestamp,
) -> Result<BatchId, Failed> {
    check(connection, change)?;
    let change =
        serde_json::to_string(change).map_err(|error| StoreError::Serialize(error.to_string()))?;
    connection
        .execute(
            "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
             VALUES ('patrons', ?1, ?2, ?3, ?4)",
            params![change, actor, at.as_second(), asked],
        )
        .map_err(StoreError::from)?;
    Ok(BatchId(connection.last_insert_rowid()))
}

/// The change of a batch that has not ended nor begun to be undone.
fn going_on(connection: &Connection, batch: BatchId) -> Result<PatronChange, Failed> {
    let found: Option<(bool, PatronChange)> = connection
        .query_row(
            "SELECT finished_at IS NULL AND undone_at IS NULL AND NOT EXISTS (
                 SELECT 1 FROM patron_batch_rows WHERE batch_id = ?1 AND state <> 0), change
             FROM operation_batches WHERE id = ?1 AND domain = 'patrons'
               AND change ->> '$.discharge' IS NULL",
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
    tx: &WriteTx<'_>,
    batch: BatchId,
    patrons: &[PatronId],
    change: &PatronChange,
) -> Result<Vec<PatronId>, StoreError> {
    let connection = tx.connection();
    let asked = Asked::of(change);
    let mut read = connection.prepare_cached(&format!(
        "SELECT {CURRENT}, {OBSTACLE} FROM patrons p
         WHERE p.id = :patron AND p.anonymized_at IS NULL"
    ))?;
    let mut keep = connection.prepare_cached(
        "INSERT INTO patron_batch_rows (batch_id, patron_id, before, after, fee_id)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut changed = Vec::with_capacity(patrons.len());
    for patron in patrons {
        let named = asked.deciding(&[(":patron", &patron.0)]);
        let decided = read
            .query_row(named.as_slice(), |row| decided(row, change, 0))
            .optional()?;
        let Some(Decision::Changes(before, _)) = decided else {
            continue;
        };
        write_new(connection, *patron, change)?;
        // Read again, so that the undoing compares the value as the store writes it.
        let after: String = read.query_row(
            asked.deciding(&[(":patron", &patron.0)]).as_slice(),
            |row| row.get(0),
        )?;
        let fee = category_fee(tx, *patron, change)?;
        keep.execute(params![batch.0, patron.0, before, after, fee])?;
        changed.push(*patron);
    }
    Ok(changed)
}

/// Posts what the change to a category costs the patron, and gives the debit, which the
/// undoing takes back (enrolment-fee.md, items 6 and 9).
fn category_fee(
    tx: &WriteTx<'_>,
    patron: PatronId,
    change: &PatronChange,
) -> Result<Option<i64>, StoreError> {
    let PatronChange::Category(new) = change else {
        return Ok(None);
    };
    let branch: i64 = tx
        .connection()
        .prepare_cached("SELECT branch_id FROM patrons WHERE id = ?1")?
        .query_row([patron.0], |row| row.get(0))?;
    let of = (new.category, BranchId(branch));
    let posted = crate::enrolment_fees::charge(tx, patron, of, EnrolmentCharge::CategoryChange)?;
    Ok(posted.map(|fee| fee.line))
}

/// Migration 322: the debit each row of a change of category posted, when the column is
/// missing.
pub(crate) fn add_fee_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_batch_rows')
                         WHERE name = 'fee_id')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch("ALTER TABLE patron_batch_rows ADD COLUMN fee_id INTEGER;")
}

/// What `change` does with a patron, from [`CURRENT`] in `column` and [`OBSTACLE`] after it.
fn decided(row: &Row<'_>, change: &PatronChange, column: usize) -> rusqlite::Result<Decision> {
    let current: String = row.get(column)?;
    let in_the_way: Option<i64> = row.get(column + 1)?;
    Ok(change.decide(&current, in_the_way.and_then(obstacle)))
}

/// Writes the change on a patron; the version moves, so an edit begun before does not undo
/// the batch.
fn write_new(
    connection: &Connection,
    patron: PatronId,
    change: &PatronChange,
) -> rusqlite::Result<()> {
    match change {
        PatronChange::Expires(day) => set_expires(connection, patron, &day.to_string()),
        PatronChange::Branch(branch) => set_branch(connection, patron, branch.0),
        PatronChange::Category(new) => {
            set_category(connection, patron, new.category, new.expires)?;
            if new.notices {
                clear_notices(connection, patron)?;
                connection
                    .prepare_cached(
                        "INSERT INTO due_notice_preferences
                             (patron_id, kind, days, digest, email, sms)
                         SELECT ?1, kind, days, digest, email, sms FROM due_notice_preferences
                         WHERE coalesce(patron_id, 0) = 0 AND coalesce(category_id, 0) = ?2",
                    )?
                    .execute([patron.0, new.category.0])?;
            }
            Ok(())
        }
        PatronChange::Field(new) => {
            let held: Vec<HeldValue> = new.value.iter().map(HeldValue::from).collect();
            set_values(connection, patron, new.field, &held)
        }
    }
}

fn set_expires(connection: &Connection, patron: PatronId, day: &str) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE patrons SET expires = ?2, row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute(params![patron.0, day])
        .map(drop)
}

fn set_branch(connection: &Connection, patron: PatronId, branch: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE patrons SET branch_id = ?2, row_version = row_version + 1 WHERE id = ?1",
        )?
        .execute([patron.0, branch])
        .map(drop)
}

/// The category, and the end of the enrolment when one is given.
fn set_category(
    connection: &Connection,
    patron: PatronId,
    category: PatronCategoryId,
    expires: Option<Date>,
) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE patrons SET category_id = ?2, expires = coalesce(?3, expires),
                    row_version = row_version + 1
             WHERE id = ?1",
        )?
        .execute(params![
            patron.0,
            category.0,
            expires.map(|day| day.to_string())
        ])
        .map(drop)
}

fn clear_notices(connection: &Connection, patron: PatronId) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "DELETE FROM due_notice_preferences
             WHERE coalesce(patron_id, 0) = ?1 AND coalesce(category_id, 0) = 0",
        )?
        .execute([patron.0])
        .map(drop)
}

/// Replaces every value the patron has in a field.
fn set_values(
    connection: &Connection,
    patron: PatronId,
    field: PatronFieldId,
    values: &[HeldValue],
) -> rusqlite::Result<()> {
    connection
        .prepare_cached("DELETE FROM patron_field_values WHERE patron_id = ?1 AND field_id = ?2")?
        .execute([patron.0, field.0])?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO patron_field_values (patron_id, field_id, option_id, text)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for value in values {
        let (option, text) = match value {
            HeldValue::Option(option) => (Some(option.0), None),
            HeldValue::Text(text) => (None, Some(text)),
        };
        insert.execute(params![patron.0, field.0, option, text])?;
    }
    connection
        .prepare_cached("UPDATE patrons SET row_version = row_version + 1 WHERE id = ?1")?
        .execute([patron.0])
        .map(drop)
}

/// Gives a patron back the value `before`; `false`, with nothing written, when it no longer
/// exists or no longer fits (item 26).
fn write_back(
    connection: &Connection,
    patron: PatronId,
    change: &PatronChange,
    before: &str,
) -> Result<bool, StoreError> {
    let read_back = |error: serde_json::Error| StoreError::Serialize(error.to_string());
    match change {
        PatronChange::Expires(_) => set_expires(connection, patron, before)?,
        PatronChange::Branch(_) => {
            let branch: i64 = serde_json::from_str(before).map_err(read_back)?;
            if !connection.prepare_cached(BRANCH_EXISTS)?.exists([branch])? {
                return Ok(false);
            }
            set_branch(connection, patron, branch)?;
        }
        PatronChange::Category(_) => {
            let value: CategoryValue = serde_json::from_str(before).map_err(read_back)?;
            let fits = connection
                .prepare_cached(
                    "SELECT 1 FROM patron_categories c WHERE c.id = ?1 AND (c.guarantee <> 0
                     OR NOT EXISTS (SELECT 1 FROM patron_guarantors WHERE guarantee_id = ?2))",
                )?
                .exists([value.category.0, patron.0])?;
            if !fits {
                return Ok(false);
            }
            set_category(connection, patron, value.category, value.expires)?;
            if let Some(notices) = value.notices {
                clear_notices(connection, patron)?;
                connection
                    .prepare_cached(
                        "INSERT INTO due_notice_preferences
                             (patron_id, kind, days, digest, email, sms)
                         SELECT ?1, value ->> 0, value ->> 1, value ->> 2, value ->> 3,
                                value ->> 4
                         FROM json_each(?2)",
                    )?
                    .execute(params![patron.0, notices.to_string()])?;
            }
        }
        PatronChange::Field(new) => {
            let values: Vec<HeldValue> = serde_json::from_str(before).map_err(read_back)?;
            if !still_fit(connection, patron, new.field, &values)? {
                return Ok(false);
            }
            set_values(connection, patron, new.field, &values)?;
        }
    }
    Ok(true)
}

/// Whether a field still takes the values a patron had: it exists, for their category, of
/// the same kind and shared between patrons, and still has the options.
fn still_fit(
    connection: &Connection,
    patron: PatronId,
    field: PatronFieldId,
    values: &[HeldValue],
) -> rusqlite::Result<bool> {
    let kind: Option<i64> = connection
        .prepare_cached(
            "SELECT f.kind FROM patron_fields f JOIN patrons p ON p.id = ?2
             WHERE f.id = ?1 AND f.is_unique = 0 AND (f.repeatable = 1 OR ?3 < 2)
               AND (NOT EXISTS (SELECT 1 FROM patron_field_categories c WHERE c.field_id = f.id)
                    OR EXISTS (SELECT 1 FROM patron_field_categories c
                               WHERE c.field_id = f.id AND c.category_id = p.category_id))",
        )?
        .query_row(
            params![
                field.0,
                patron.0,
                i64::try_from(values.len()).unwrap_or(i64::MAX)
            ],
            |row| row.get(0),
        )
        .optional()?;
    let Some(kind) = kind else {
        return Ok(false);
    };
    let mut option = connection
        .prepare_cached("SELECT 1 FROM patron_field_options WHERE id = ?1 AND field_id = ?2")?;
    for value in values {
        let fits = match value {
            HeldValue::Option(id) => option.exists([id.0, field.0])?,
            HeldValue::Text(text) => crate::patron_fields::holds_text(kind, text),
        };
        if !fits {
            return Ok(false);
        }
    }
    Ok(true)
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
fn undo_slice(tx: &WriteTx<'_>, batch: BatchId, at: Timestamp) -> Result<BatchSlice, Failed> {
    let connection = tx.connection();
    let found: Option<(bool, PatronChange)> = connection
        .query_row(
            "SELECT undone_at IS NOT NULL, change FROM operation_batches
             WHERE id = ?1 AND domain = 'patrons' AND change ->> '$.discharge' IS NULL",
            [batch.0],
            |row| Ok((row.get(0)?, stored_change(row, 1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refused(PatronRefusal::UnknownBatch)),
        Some((true, _)) => Err(refused(PatronRefusal::BatchUndone)),
        Some((false, change)) => Ok(give_back(tx, batch, &change, at)?),
    }
}

fn give_back(
    tx: &WriteTx<'_>,
    batch: BatchId,
    change: &PatronChange,
    at: Timestamp,
) -> Result<BatchSlice, StoreError> {
    let (connection, actor) = (tx.connection(), tx.actor());
    let asked = Asked::of(change);
    let limit = i64::try_from(SLICE).unwrap_or(i64::MAX);
    let rows: Vec<(PatronId, String, bool, Option<i64>)> = connection
        .prepare_cached(&format!(
            "SELECT r.patron_id, r.before, {CURRENT} = r.after AND NOT {PAID}, r.fee_id
             FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
             WHERE r.batch_id = :batch AND r.state = 0 ORDER BY r.patron_id LIMIT :limit"
        ))?
        .query_map(
            asked
                .with(&[(":batch", &batch.0), (":limit", &limit)])
                .as_slice(),
            |row| Ok((PatronId(row.get(0)?), row.get(1)?, row.get(2)?, row.get(3)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut mark = connection.prepare_cached(
        "UPDATE patron_batch_rows SET state = ?3 WHERE batch_id = ?1 AND patron_id = ?2",
    )?;
    let touched = rows.len();
    let mut changed = Vec::with_capacity(touched);
    for (patron, before, holds, fee) in rows {
        let given = holds && write_back(connection, patron, change, &before)?;
        if given {
            if let Some(fee) = fee {
                crate::enrolment_fees::cancel(tx, fee)?;
            }
            changed.push(patron);
        }
        mark.execute(params![
            batch.0,
            patron.0,
            if given { GIVEN_BACK } else { LEFT }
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

/// A patron with what the change does to them.
struct Candidate {
    patron: PatronId,
    cardnumber: String,
    surname: String,
    first_name: Option<String>,
    born: Option<Date>,
    decision: Decision,
}

/// The columns [`candidate`] reads, with [`CURRENT`] and [`OBSTACLE`] last.
fn candidates() -> String {
    format!(
        "SELECT p.id, p.cardnumber, p.surname, coalesce(p.preferred_name, p.first_name),
                p.date_of_birth, {CURRENT}, {OBSTACLE}
         FROM patrons p WHERE p.anonymized_at IS NULL"
    )
}

fn candidate(row: &Row<'_>, change: &PatronChange) -> rusqlite::Result<Candidate> {
    let born: Option<String> = row.get(4)?;
    Ok(Candidate {
        patron: PatronId(row.get(0)?),
        cardnumber: row.get(1)?,
        surname: row.get(2)?,
        first_name: row.get(3)?,
        born: born
            .map(|day| crate::pending::civil(&day, 4))
            .transpose()?
            .map(DateTime::date),
        decision: decided(row, change, 5)?,
    })
}

/// The patrons of a filter, by surname and first name, or how many when they are too many.
fn filtered(
    connection: &Connection,
    sight: Option<&str>,
    filter: &PatronFilter,
    (change, day): (&PatronChange, Date),
) -> rusqlite::Result<Result<Vec<Candidate>, usize>> {
    let matches = format!(
        " AND (:sight IS NULL OR p.branch_id IN (SELECT value FROM json_each(:sight)))
         AND (:of IS NULL OR p.category_id = :of)
         AND (:at IS NULL OR p.branch_id = :at)
         AND (:from IS NULL OR p.expires >= :from) AND (:to IS NULL OR p.expires <= :to)
         AND (:not IS NULL OR p.category_id IS :of OR p.category_id <> :not)
         AND (:ages = 0 OR EXISTS (SELECT 1 FROM patron_categories c WHERE c.id = p.category_id
              AND iif(:ages = 1, {OVER}, {UNDER})))"
    );
    let of = filter.category.map(|id| id.0);
    let branch = filter.branch.map(|id| id.0);
    let from = filter.expires_from.map(|day| day.to_string());
    let to = filter.expires_to.map(|day| day.to_string());
    let not = filter.waiting.map(|id| id.0);
    let ages = match filter.ages {
        None => 0,
        Some(AgeSide::Over) => 1,
        Some(AgeSide::Under) => 2,
    };
    let (year, rest) = (year(day), rest(day));
    let values: [(&'static str, &dyn ToSql); 9] = [
        (":sight", &sight),
        (":of", &of),
        (":at", &branch),
        (":from", &from),
        (":to", &to),
        (":not", &not),
        (":ages", &ages),
        (":year", &year),
        (":rest", &rest),
    ];
    let total: i64 = connection.query_row(
        &format!("SELECT count(*) FROM patrons p WHERE p.anonymized_at IS NULL{matches}"),
        &values,
        |row| row.get(0),
    )?;
    let total = usize::try_from(total).unwrap_or(usize::MAX);
    if total > MAX_PATRONS {
        return Ok(Err(total));
    }
    let asked = Asked::of(change);
    connection
        .prepare(&format!(
            "{}{matches} ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id",
            candidates()
        ))?
        .query_map(asked.deciding(&values).as_slice(), |row| {
            candidate(row, change)
        })?
        .collect::<rusqlite::Result<_>>()
        .map(Ok)
}

/// The patrons of a list of card numbers, a replaced card included, each once and by
/// surname and first name, and the numbers that are nobody's (item 5).
fn listed(
    connection: &Connection,
    actor: StaffId,
    cards: &[String],
    change: &PatronChange,
) -> Result<(Vec<Candidate>, Vec<String>), StoreError> {
    let found = crate::card_batch_reads::read_by_card(connection, cards)?;
    let found = crate::patron_sight::only_seen(connection, actor, found)?;
    let mut not_found = Vec::new();
    let mut numbers = Vec::with_capacity(cards.len());
    for (card, id) in cards.iter().zip(found) {
        match id {
            None => not_found.push(card.clone()),
            Some(id) => numbers.push(id),
        }
    }
    Ok((sent(connection, &numbers, change)?.0, not_found))
}

/// The patrons with these numbers, each once and by surname and first name, and how many
/// were anonymized or deleted (item 5).
fn sent(
    connection: &Connection,
    numbers: &[PatronId],
    change: &PatronChange,
) -> rusqlite::Result<(Vec<Candidate>, usize)> {
    let asked = Asked::of(change);
    let mut one = connection.prepare(&format!("{} AND p.id = :patron", candidates()))?;
    let numbers: std::collections::BTreeSet<_> = numbers.iter().copied().collect();
    let mut patrons = Vec::with_capacity(numbers.len());
    for id in &numbers {
        let named = asked.deciding(&[(":patron", &id.0)]);
        let found = one.query_row(named.as_slice(), |row| candidate(row, change));
        patrons.extend(found.optional()?);
    }
    let gone = numbers.len() - patrons.len();
    patrons.sort_by(|left, right| {
        (&left.surname, &left.first_name, left.patron).cmp(&(
            &right.surname,
            &right.first_name,
            right.patron,
        ))
    });
    Ok((patrons, gone))
}

fn preview(
    connection: &Connection,
    actor: StaffId,
    choice: &Choice,
    (change, day): (&PatronChange, Date),
) -> Result<Result<Preview, ChoiceRefusal>, StoreError> {
    let sight = crate::patron_sight::seen_by(connection, actor)?;
    let mut shown = Preview::default();
    let patrons = match choice {
        Choice::Cards(cards) => {
            let (patrons, not_found) = listed(connection, actor, cards, change)?;
            shown.not_found = not_found;
            patrons
        }
        Choice::Patrons(numbers) => {
            let asked = numbers.iter().copied().map(Some).collect();
            let seen = crate::patron_sight::only_seen(connection, actor, asked)?;
            let hidden = seen.iter().filter(|patron| patron.is_none()).count();
            let seen: Vec<_> = seen.into_iter().flatten().collect();
            let (patrons, gone) = sent(connection, &seen, change)?;
            shown.gone = gone + hidden;
            patrons
        }
        Choice::Filter(filter) => {
            match filtered(connection, sight.as_deref(), filter, (change, day))? {
                Ok(patrons) => patrons,
                Err(total) => return Ok(Err(ChoiceRefusal::TooMany(total))),
            }
        }
    };
    // Koha: the job that changes the category reads no age of the new one.
    let ages = match change {
        PatronChange::Category(new) => crate::category_ages::range_of(connection, new.category)?,
        _ => AgeRange::default(),
    };
    for patron in patrons {
        match patron.decision {
            Decision::AlreadyRight => shown.right += 1,
            Decision::LeftOut(obstacle) => *shown.left_out.entry(obstacle).or_default() += 1,
            Decision::Changes(before, after) => {
                shown.changing.push(patron.patron);
                shown.outside_ages += usize::from(ages.outside(patron.born, day).is_some());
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

/// A batch with the logins it names; the callers add a condition and the order. The
/// discharges of a class have pages of their own (discharge.md, item 24c).
const BATCHES: &str = "SELECT b.id, b.change, a.login, b.started_at, b.finished_at IS NOT NULL,
            b.asked, b.changed, b.undone_at, u.login
     FROM operation_batches b
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by
     WHERE b.domain = 'patrons' AND b.change ->> '$.discharge' IS NULL";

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
    let asked = Asked::of(&batch.change);
    let (total, to_undo, changed_since): (i64, i64, i64) = connection.query_row(
        &format!(
            "SELECT count(*), coalesce(sum(state = 0 AND held = after AND NOT paid), 0),
                    coalesce(sum(state = 2 OR (state = 0 AND (held <> after OR paid))), 0)
             FROM (SELECT r.state, r.after, iif(r.state = 0, {CURRENT}, NULL) AS held,
                          {PAID} AS paid
                   FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
                   WHERE r.batch_id = :batch)"
        ),
        asked.with(&[(":batch", &id.0)]).as_slice(),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let (limit, offset) = page_limits(page);
    let named = asked.with(&[(":batch", &id.0), (":limit", &limit), (":offset", &offset)]);
    let patrons = connection
        .prepare_cached(&format!(
            "SELECT p.id, p.cardnumber, p.surname, coalesce(p.preferred_name, p.first_name),
                    r.before, r.after, {CURRENT}, r.state, {PAID}
             FROM patron_batch_rows r JOIN patrons p ON p.id = r.patron_id
             WHERE r.batch_id = :batch
             ORDER BY p.surname COLLATE NAMES, coalesce(p.preferred_name, p.first_name) COLLATE NAMES, p.id
             LIMIT :limit OFFSET :offset"
        ))?
        .query_map(named.as_slice(), |row| {
            let after: String = row.get(5)?;
            let held: String = row.get(6)?;
            let state: i64 = row.get(7)?;
            let paid: bool = row.get(8)?;
            let since = state == LEFT || (state == CHANGED && (held != after || paid));
            Ok(ChangedPatron {
                patron: PatronId(row.get(0)?),
                cardnumber: row.get(1)?,
                surname: row.get(2)?,
                first_name: row.get(3)?,
                before: row.get(4)?,
                after,
                since: since.then_some(held),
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
        actor: StaffId,
        choice: &Choice,
        change: &PatronChange,
        day: Date,
    ) -> Result<Result<Preview, ChoiceRefusal>, PatronDeskError> {
        self.readers()
            .read(|c| preview(c, actor, choice, (change, day)))
            .map_err(unavailable)
    }

    fn would_be_anonymized(
        &self,
        patrons: &[PatronId],
        cutoff: Date,
    ) -> Result<usize, PatronDeskError> {
        self.readers()
            .read(|c| crate::patron_retention::would_anonymize(c, patrons, cutoff))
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
                    "SELECT count(*) FROM operation_batches
                     WHERE domain = 'patrons' AND change ->> '$.discharge' IS NULL",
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
                     WHERE r.patron_id = ?1 AND b.change ->> '$.discharge' IS NULL
                     ORDER BY r.batch_id",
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
