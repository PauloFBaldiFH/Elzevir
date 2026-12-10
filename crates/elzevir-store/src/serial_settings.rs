// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial frequencies and numbering patterns on SQLite
//! (docs/specs/serials/frequencies-and-patterns.md).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::serials::{
    Frequency, FrequencyDraft, FrequencyId, Pattern, PatternDraft, PatternId, SerialCommand,
    SerialOutput, SerialRefusal, SerialRow, SerialSettings, SerialSettingsError, SerialUses,
    checked_description, checked_name,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::serial::RowState;
use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule, TimeUnit};
use elzevir_domain::serial::numbering::{
    Counter, CounterDisplay, FactoryPattern, NumberingPattern, Slot,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: SerialRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Serials(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The table and the place of each row's list.
const fn table(row: SerialRow) -> (&'static str, i64) {
    match row {
        SerialRow::Frequency(FrequencyId(id)) => ("serial_frequencies", id),
        SerialRow::Pattern(PatternId(id)) => ("serial_patterns", id),
    }
}

/// Applies a serials command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &SerialCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        SerialCommand::SaveFrequency { id, draft } => SerialOutput::Saved(SerialRow::Frequency(
            save_frequency(connection, *id, draft)?,
        )),
        SerialCommand::SavePattern { id, draft } => {
            SerialOutput::Saved(SerialRow::Pattern(save_pattern(connection, *id, draft)?))
        }
        SerialCommand::Move { row, up } => {
            move_row(connection, *row, *up)?;
            SerialOutput::Done
        }
        SerialCommand::SetState { row, state } => {
            let (table, id) = table(*row);
            // The table name is one of two constants above, never outside text.
            let sql = format!(
                "UPDATE {table} SET state = ?2, row_version = row_version + 1 WHERE id = ?1"
            );
            if connection
                .execute(&sql, params![id, state.as_str()])
                .map_err(storage)?
                == 0
            {
                return Err(refused(SerialRefusal::Unknown));
            }
            SerialOutput::Done
        }
        SerialCommand::MigrateKoha { batch } => {
            SerialOutput::KohaMigrated(crate::koha_serials::migrate(connection, batch)?)
        }
        SerialCommand::Delete { row } => {
            refuse_in_use(connection, *row)?;
            let (table, id) = table(*row);
            // The table name is one of two constants above, never outside text.
            let sql = format!("DELETE FROM {table} WHERE id = ?1");
            if connection.execute(&sql, [id]).map_err(storage)? == 0 {
                return Err(refused(SerialRefusal::Unknown));
            }
            SerialOutput::Done
        }
    };
    Ok(WriteOutput::Serials(output))
}

/// Refuses to delete a frequency or pattern that subscriptions use.
fn refuse_in_use(
    connection: &Connection,
    row: SerialRow,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let (sql, id) = match row {
        SerialRow::Frequency(id) => (
            "SELECT count(*) FROM subscriptions WHERE frequency_id = ?1",
            id.0,
        ),
        SerialRow::Pattern(id) => (
            "SELECT count(*) FROM subscriptions WHERE pattern_id = ?1",
            id.0,
        ),
    };
    let count: i64 = connection
        .query_row(sql, [id], |row| row.get(0))
        .map_err(storage)?;
    // A negative count cannot come from `count(*)`; it reads as none.
    match usize::try_from(count).unwrap_or(0) {
        0 => Ok(()),
        subscriptions => Err(refused(SerialRefusal::InUse { subscriptions })),
    }
}

/// The factory key of a frequency, or none; refuses an unknown id.
fn frequency_factory(
    connection: &Connection,
    id: FrequencyId,
) -> Result<Option<String>, CommandFailed<WriteRefusal>> {
    connection
        .query_row(
            "SELECT factory FROM serial_frequencies WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(SerialRefusal::Unknown))
}

/// The name kept for a row: the typed one, or none on a factory row.
fn kept_name(
    name: Option<&str>,
    factory: Option<&str>,
) -> Result<Option<String>, CommandFailed<WriteRefusal>> {
    let name = checked_name(name).map_err(refused)?;
    if name.is_none() && factory.is_none() {
        return Err(refused(SerialRefusal::BadName));
    }
    Ok(name)
}

/// Refuses `name` when another row of `table` than `except` has it, ignoring case in any
/// script (SQLite's `NOCASE` folds only ASCII, so "Verão" and "VERÃO" are compared here).
fn check_free(
    connection: &Connection,
    table: &str,
    name: Option<&str>,
    except: Option<i64>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(name) = name else { return Ok(()) };
    let wanted = name.to_lowercase();
    // The table name is one of two constants of this module, never outside text.
    let sql = format!("SELECT name FROM {table} WHERE name IS NOT NULL AND id IS NOT ?1");
    let names: Vec<String> = connection
        .prepare(&sql)
        .and_then(|mut statement| statement.query_map([except], |row| row.get(0))?.collect())
        .map_err(storage)?;
    if names.iter().any(|other| other.to_lowercase() == wanted) {
        return Err(refused(SerialRefusal::NameTaken));
    }
    Ok(())
}

fn name_taken(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, Some(message))
            if failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                && message.contains(".name")
    )
}

fn written(result: rusqlite::Result<usize>) -> Result<usize, CommandFailed<WriteRefusal>> {
    result.map_err(|error| {
        if name_taken(&error) {
            refused(SerialRefusal::NameTaken)
        } else {
            storage(error)
        }
    })
}

fn save_frequency(
    connection: &Connection,
    id: Option<(FrequencyId, i64)>,
    draft: &FrequencyDraft,
) -> Result<FrequencyId, CommandFailed<WriteRefusal>> {
    let (unit, issues, units) = draft.rule.to_koha();
    let unit = unit.map(TimeUnit::as_str);
    match id {
        None => {
            let name = kept_name(draft.name.as_deref(), None)?;
            check_free(connection, "serial_frequencies", name.as_deref(), None)?;
            written(connection.execute(
                "INSERT INTO serial_frequencies
                     (name, position, unit, issues_per_unit, units_per_issue)
                 VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM serial_frequencies),
                         ?2, ?3, ?4)",
                params![name, unit, issues, units],
            ))?;
            Ok(FrequencyId(connection.last_insert_rowid()))
        }
        Some((id, row_version)) => {
            let factory = frequency_factory(connection, id)?;
            let name = kept_name(draft.name.as_deref(), factory.as_deref())?;
            check_free(
                connection,
                "serial_frequencies",
                name.as_deref(),
                Some(id.0),
            )?;
            let changed = written(connection.execute(
                "UPDATE serial_frequencies
                 SET name = ?2, unit = ?3, issues_per_unit = ?4, units_per_issue = ?5,
                     row_version = row_version + 1
                 WHERE id = ?1 AND row_version = ?6",
                params![id.0, name, unit, issues, units, row_version],
            ))?;
            if changed == 0 {
                return Err(refused(SerialRefusal::Stale));
            }
            Ok(id)
        }
    }
}

fn save_pattern(
    connection: &Connection,
    id: Option<(PatternId, i64)>,
    draft: &PatternDraft,
) -> Result<PatternId, CommandFailed<WriteRefusal>> {
    let description = checked_description(draft.description.as_deref()).map_err(refused)?;
    let id = match id {
        None => {
            let name = kept_name(draft.name.as_deref(), None)?;
            check_free(connection, "serial_patterns", name.as_deref(), None)?;
            written(connection.execute(
                "INSERT INTO serial_patterns (name, description, position, formula)
                 VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM serial_patterns),
                         ?3)",
                params![name, description, draft.pattern.formula()],
            ))?;
            PatternId(connection.last_insert_rowid())
        }
        Some((id, row_version)) => {
            let factory: Option<String> = connection
                .query_row(
                    "SELECT factory FROM serial_patterns WHERE id = ?1",
                    [id.0],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage)?
                .ok_or_else(|| refused(SerialRefusal::Unknown))?;
            let name = kept_name(draft.name.as_deref(), factory.as_deref())?;
            check_free(connection, "serial_patterns", name.as_deref(), Some(id.0))?;
            let formula = (draft.own_formula || factory.is_none()).then(|| draft.pattern.formula());
            let changed = written(connection.execute(
                "UPDATE serial_patterns
                 SET name = ?2, description = ?3, formula = ?4, row_version = row_version + 1
                 WHERE id = ?1 AND row_version = ?5",
                params![id.0, name, description, formula, row_version],
            ))?;
            if changed == 0 {
                return Err(refused(SerialRefusal::Stale));
            }
            connection
                .execute(
                    "DELETE FROM serial_pattern_counters WHERE pattern_id = ?1",
                    [id.0],
                )
                .map_err(storage)?;
            id
        }
    };
    write_counters(connection, id, &draft.pattern).map_err(storage)?;
    Ok(id)
}

fn slot_name(slot: Slot) -> &'static str {
    match slot {
        Slot::X => "x",
        Slot::Y => "y",
        Slot::Z => "z",
    }
}

fn write_counters(
    connection: &Connection,
    id: PatternId,
    pattern: &NumberingPattern,
) -> rusqlite::Result<()> {
    let mut insert = connection.prepare_cached(
        "INSERT INTO serial_pattern_counters
             (pattern_id, slot, label, add_value, every, ceiling, reset_to, display)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for slot in Slot::ALL {
        if let Some(counter) = pattern.counter(slot) {
            insert.execute(params![
                id.0,
                slot_name(slot),
                counter.label,
                counter.add,
                counter.every,
                counter.ceiling,
                counter.reset_to,
                counter.display.as_str(),
            ])?;
        }
    }
    Ok(())
}

/// Swaps the row with its neighbour above or below, by position then id.
fn move_row(
    connection: &Connection,
    row: SerialRow,
    up: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let (table, id) = table(row);
    // The table name is one of two constants, never outside text.
    let ordered: Vec<(i64, i64)> = connection
        .prepare(&format!(
            "SELECT id, position FROM {table} ORDER BY position, id"
        ))
        .and_then(|mut statement| {
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(storage)?;
    let at = ordered
        .iter()
        .position(|(row_id, _)| *row_id == id)
        .ok_or_else(|| refused(SerialRefusal::Unknown))?;
    let other = if up {
        at.checked_sub(1)
    } else {
        at.checked_add(1)
    };
    let Some(other) = other.and_then(|other| ordered.get(other)) else {
        // Already first or last: nothing moves.
        return Ok(());
    };
    // Renumber the whole list 1, 2, 3... with the two rows swapped, so ties left by the
    // switch never stop a move.
    let mut ids: Vec<i64> = ordered.iter().map(|(row_id, _)| *row_id).collect();
    let other_at = ids
        .iter()
        .position(|row_id| *row_id == other.0)
        .unwrap_or(at);
    ids.swap(at, other_at);
    let sql = format!(
        "UPDATE {table} SET position = ?2, row_version = row_version + 1
         WHERE id = ?1 AND position IS NOT ?2"
    );
    let mut update = connection.prepare(&sql).map_err(storage)?;
    for (position, row_id) in (1_i64..).zip(ids) {
        update.execute(params![row_id, position]).map_err(storage)?;
    }
    Ok(())
}

fn invalid(column: usize, table: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, table.to_owned(), Type::Text)
}

fn state(text: &str, column: usize, table: &str) -> rusqlite::Result<RowState> {
    RowState::from_name(text).ok_or_else(|| invalid(column, table))
}

fn frequency(row: &Row<'_>) -> rusqlite::Result<Frequency> {
    let factory: Option<String> = row.get(1)?;
    let unit: Option<String> = row.get(4)?;
    let rule = FrequencyRule::from_koha(unit.as_deref(), row.get(5)?, row.get(6)?)
        .map_err(|_| invalid(4, "serial_frequencies"))?;
    Ok(Frequency {
        id: FrequencyId(row.get(0)?),
        factory: factory.as_deref().and_then(FactoryFrequency::from_key),
        name: row.get(2)?,
        rule,
        state: state(&row.get::<_, String>(3)?, 3, "serial_frequencies")?,
        row_version: row.get(7)?,
    })
}

fn read_frequencies(connection: &Connection) -> rusqlite::Result<Vec<Frequency>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, factory, name, state, unit, issues_per_unit, units_per_issue, row_version
         FROM serial_frequencies ORDER BY position, id",
    )?;
    statement.query_map([], frequency)?.collect()
}

fn counters(connection: &Connection, id: i64) -> rusqlite::Result<[Option<Counter>; 3]> {
    let mut statement = connection.prepare_cached(
        "SELECT slot, label, add_value, every, ceiling, reset_to, display
         FROM serial_pattern_counters WHERE pattern_id = ?1",
    )?;
    let mut counters = [None, None, None];
    let rows = statement.query_map([id], |row| {
        let slot = match row.get::<_, String>(0)?.as_str() {
            "x" => Slot::X,
            "y" => Slot::Y,
            "z" => Slot::Z,
            _ => return Err(invalid(0, "serial_pattern_counters")),
        };
        let counter = Counter {
            label: row.get(1)?,
            add: row.get(2)?,
            every: row.get(3)?,
            ceiling: row.get(4)?,
            reset_to: row.get(5)?,
            display: CounterDisplay::from_name(&row.get::<_, String>(6)?),
        };
        Ok((slot, counter))
    })?;
    for row in rows {
        let (slot, counter) = row?;
        if let Some(place) = counters.get_mut(slot.index()) {
            *place = Some(counter);
        }
    }
    Ok(counters)
}

fn read_patterns(connection: &Connection) -> rusqlite::Result<Vec<Pattern>> {
    type PatternRow = (
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        i64,
    );
    let mut statement = connection.prepare_cached(
        "SELECT id, factory, name, description, state, formula, row_version
         FROM serial_patterns ORDER BY position, id",
    )?;
    let rows: Vec<PatternRow> = statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(
            |(id, factory, name, description, row_state, formula, row_version)| {
                let factory = factory.as_deref().and_then(FactoryPattern::from_key);
                let own_formula = formula.is_some();
                let pattern = pattern_of(connection, id, factory, formula)?;
                Ok(Pattern {
                    id: PatternId(id),
                    factory,
                    name,
                    description,
                    pattern,
                    own_formula,
                    state: state(&row_state, 4, "serial_patterns")?,
                    row_version,
                })
            },
        )
        .collect()
}

/// The numbering pattern of row `id`, from its own formula or its factory's.
fn pattern_of(
    connection: &Connection,
    id: i64,
    factory: Option<FactoryPattern>,
    formula: Option<String>,
) -> rusqlite::Result<NumberingPattern> {
    let formula = formula
        .or_else(|| factory.map(|factory| factory.formula().to_owned()))
        .ok_or_else(|| invalid(5, "serial_patterns"))?;
    // A stored pattern was checked when it was saved, or repaired by the switch; reading
    // it back keeps an unknown word in braces as text (spec, item 24).
    let counters = counters(connection, id)?;
    Ok(NumberingPattern::new(&formula, counters.clone())
        .unwrap_or_else(|_| stored_pattern(&formula, counters)))
}

/// The numbering pattern `id`, if it exists.
pub(crate) fn numbering_pattern(
    connection: &Connection,
    id: PatternId,
) -> rusqlite::Result<Option<NumberingPattern>> {
    let row: Option<(Option<String>, Option<String>)> = connection
        .query_row(
            "SELECT factory, formula FROM serial_patterns WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    row.map(|(factory, formula)| {
        let factory = factory.as_deref().and_then(FactoryPattern::from_key);
        pattern_of(connection, id.0, factory, formula)
    })
    .transpose()
}

/// A stored pattern that item 10 would refuse, kept as the switch repaired it.
fn stored_pattern(formula: &str, counters: [Option<Counter>; 3]) -> NumberingPattern {
    let koha = counters.map(|counter| {
        counter
            .map(|counter| elzevir_domain::serial::numbering::KohaCounter {
                label: counter.label,
                add: Some(counter.add),
                every: Some(counter.every),
                ceiling: Some(counter.ceiling),
                reset_to: Some(counter.reset_to),
                display: Some(counter.display.as_str().to_owned()),
            })
            .unwrap_or_default()
    });
    NumberingPattern::from_koha(formula, koha).0
}

fn unavailable(error: &impl std::fmt::Display) -> SerialSettingsError {
    SerialSettingsError::Unavailable(error.to_string())
}

/// How many subscriptions use each frequency and pattern.
fn read_uses(connection: &Connection) -> rusqlite::Result<SerialUses> {
    let counts = |sql: &str| -> rusqlite::Result<Vec<(i64, usize)>> {
        let mut statement = connection.prepare_cached(sql)?;
        let rows = statement.query_map([], |row| {
            let count: i64 = row.get(1)?;
            // A negative count cannot come from `count(*)`; it reads as none.
            Ok((row.get(0)?, usize::try_from(count).unwrap_or(0)))
        })?;
        rows.collect()
    };
    Ok(SerialUses {
        frequencies: counts(
            "SELECT frequency_id, count(*) FROM subscriptions GROUP BY frequency_id",
        )?
        .into_iter()
        .map(|(id, count)| (FrequencyId(id), count))
        .collect(),
        patterns: counts("SELECT pattern_id, count(*) FROM subscriptions GROUP BY pattern_id")?
            .into_iter()
            .map(|(id, count)| (PatternId(id), count))
            .collect(),
    })
}

impl SerialSettings for ElzevirStore {
    fn frequencies(&self) -> Result<Vec<Frequency>, SerialSettingsError> {
        self.readers()
            .read(read_frequencies)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn patterns(&self) -> Result<Vec<Pattern>, SerialSettingsError> {
        self.readers()
            .read(read_patterns)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn uses(&self) -> Result<SerialUses, SerialSettingsError> {
        self.readers()
            .read(read_uses)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(
        &self,
        actor: StaffId,
        command: SerialCommand,
    ) -> Result<SerialOutput, SerialSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Serials(command))
            .map_err(|error| match error {
                SubmitError::Busy => SerialSettingsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Serials(output)) => Ok(output),
            Ok(_) => Err(SerialSettingsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Serials(refusal))) => {
                Err(SerialSettingsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
