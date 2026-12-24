// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of the tasks the server runs by itself, on SQLite
//! (docs/specs/operations/tasks.md, items 5 to 13).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::tasks::{
    Cadence, KEPT_DAYS, Task, TaskCommand, TaskEnd, TaskOutput, TaskRefusal, TaskRunId,
};
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan as _};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: TaskRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Tasks(refusal))
}

/// Applies a change to the history.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &TaskCommand) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let output = match command {
        TaskCommand::Begin { task, day, at } => {
            if task.cadence() == Cadence::Daily
                && done_on(connection, *task, *day).map_err(StoreError::from)?
            {
                return Err(refused(TaskRefusal::DoneToday));
            }
            interrupt(connection, Some(*task), *at).map_err(StoreError::from)?;
            connection
                .execute(
                    "INSERT INTO task_runs (task, day, started_at, staff_id)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![task.as_str(), day.to_string(), at.to_string(), tx.actor()],
                )
                .map_err(StoreError::from)?;
            TaskOutput::Begun(TaskRunId(connection.last_insert_rowid()))
        }
        TaskCommand::Finish { run, at, end } => {
            if !finish(connection, *run, *at, *end).map_err(StoreError::from)? {
                return Err(refused(TaskRefusal::NotOpen));
            }
            forget_old(connection, *run).map_err(StoreError::from)?;
            TaskOutput::Finished
        }
        TaskCommand::Interrupted { at } => {
            match interrupt(connection, None, *at).map_err(StoreError::from)? {
                // Refused, so that an ordinary start leaves nothing in the audit log.
                0 => return Err(refused(TaskRefusal::NothingOpen)),
                closed => TaskOutput::Interrupted(closed),
            }
        }
    };
    Ok(WriteOutput::Tasks(output))
}

/// Whether the task was done on `day`: it claimed the day with its work, or a run of the day
/// ended well (item 8).
fn done_on(connection: &Connection, task: Task, day: Date) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM daily_runs WHERE name = ?1 AND day = ?2)
                 OR EXISTS (SELECT 1 FROM task_runs
                             WHERE task = ?1 AND day = ?2 AND outcome = 'done')",
        )?
        .query_row(params![task.as_str(), day.to_string()], |row| row.get(0))
}

/// Closes the open runs, of one task or of all, as interrupted; how many.
fn interrupt(
    connection: &Connection,
    task: Option<Task>,
    at: Timestamp,
) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE task_runs SET outcome = 'interrupted', ended_at = ?2
         WHERE ended_at IS NULL AND (?1 IS NULL OR task = ?1)",
        params![task.map(Task::as_str), at.to_string()],
    )
}

/// Records the end of an open run; `false` when it is not open.
fn finish(
    connection: &Connection,
    run: TaskRunId,
    at: Timestamp,
    end: TaskEnd,
) -> rusqlite::Result<bool> {
    let count = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    let changed = connection.execute(
        "UPDATE task_runs SET outcome = ?2, ended_at = ?3, handled = ?4, left_out = ?5
         WHERE id = ?1 AND ended_at IS NULL",
        params![
            run.0,
            if end.done { "done" } else { "failed" },
            at.to_string(),
            count(end.handled),
            count(end.left_out)
        ],
    )?;
    Ok(changed > 0)
}

/// Deletes the runs of the same task from more than [`KEPT_DAYS`] days before the day of
/// `run`, which stays (item 12).
///
/// Koha: `misc/cronjobs/cleanup_database.pl --jobs-days`.
fn forget_old(connection: &Connection, run: TaskRunId) -> rusqlite::Result<()> {
    let (task, day): (String, String) = connection
        .prepare_cached("SELECT task, day FROM task_runs WHERE id = ?1")?
        .query_row([run.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let oldest = day
        .parse::<Date>()
        .ok()
        .and_then(|day| day.checked_sub(KEPT_DAYS.days()).ok());
    // A day before the calendar begins has no older run to delete.
    if let Some(oldest) = oldest {
        connection.execute(
            "DELETE FROM task_runs WHERE task = ?1 AND day < ?2 AND id <> ?3",
            params![task, oldest.to_string(), run.0],
        )?;
    }
    Ok(())
}

/// The last day the task went through: the day it claimed, or that of its last run that
/// ended well (item 13).
pub(crate) fn last_day(connection: &Connection, task: Task) -> rusqlite::Result<Option<Date>> {
    let claimed: Option<String> = connection
        .prepare_cached("SELECT day FROM daily_runs WHERE name = ?1")?
        .query_row([task.as_str()], |row| row.get(0))
        .optional()?;
    let done: Option<String> = connection
        .prepare_cached(
            "SELECT day FROM task_runs WHERE task = ?1 AND outcome = 'done'
             ORDER BY id DESC LIMIT 1",
        )?
        .query_row([task.as_str()], |row| row.get(0))
        .optional()?;
    let day = |text: Option<String>| text.and_then(|text| text.parse::<Date>().ok());
    Ok(day(claimed).or_else(|| day(done)))
}
