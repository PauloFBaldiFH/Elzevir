// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial frequencies and numbering patterns written by the switch
//! (docs/specs/serials/frequencies-and-patterns.md, items 21 to 25). Koha's `id` stays in
//! `koha_keys`, kind 9 for a frequency and 10 for a pattern, never in the rows.

use std::collections::BTreeMap;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{
    FrequencyTarget, KohaSerialsBatch, KohaSerialsMigrated, PatternTarget,
};
use elzevir_domain::serial::MAX_NAME_CHARS;
use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule, TimeUnit};
use elzevir_domain::serial::numbering::{FactoryPattern, NumberingPattern, Slot};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a frequency.
const FREQUENCY_KEY: i64 = 9;
/// `koha_keys.kind` of a numbering pattern.
const PATTERN_KEY: i64 = 10;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The rows an earlier switch brought, by Koha number.
fn earlier(connection: &Connection, kind: i64) -> rusqlite::Result<BTreeMap<String, i64>> {
    connection
        .prepare("SELECT koha_key, local_id FROM koha_keys WHERE kind = ?1")?
        .query_map([kind], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

/// The library row (not a factory one) an earlier switch brought for `koha_id`, if it
/// is still there.
fn previous_row(
    connection: &Connection,
    table: Table,
    before: &BTreeMap<String, i64>,
    koha_id: u64,
) -> Written<Option<i64>> {
    let Some(id) = before.get(&koha_id.to_string()).copied() else {
        return Ok(None);
    };
    // The table name is one of two constants below, never outside text.
    let sql = format!(
        "SELECT id FROM {} WHERE id = ?1 AND factory IS NULL",
        table.name()
    );
    connection
        .query_row(&sql, [id], |row| row.get(0))
        .optional()
        .map_err(storage)
}

/// The two lists the switch writes.
#[derive(Clone, Copy)]
enum Table {
    Frequencies,
    Patterns,
}

impl Table {
    const fn name(self) -> &'static str {
        match self {
            Self::Frequencies => "serial_frequencies",
            Self::Patterns => "serial_patterns",
        }
    }
}

/// `name`, or `name (2)`, `name (3)`… when another row than `except` has it, ignoring
/// case in any script as the screens do.
fn free_name(
    connection: &Connection,
    table: Table,
    name: &str,
    except: Option<i64>,
) -> rusqlite::Result<String> {
    // The table name is one of two constants above, never outside text.
    let sql = format!(
        "SELECT name FROM {} WHERE name IS NOT NULL AND id IS NOT ?1",
        table.name()
    );
    let taken: Vec<String> = connection
        .prepare(&sql)?
        .query_map([except], |row| row.get::<_, String>(0))?
        .map(|name| name.map(|name| name.to_lowercase()))
        .collect::<rusqlite::Result<_>>()?;
    let mut chosen = name.to_owned();
    let mut again = 2_u32;
    while taken.contains(&chosen.to_lowercase()) {
        let suffix = format!(" ({again})");
        let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        chosen = format!("{}{suffix}", name.chars().take(room).collect::<String>());
        again += 1;
    }
    Ok(chosen)
}

/// The id of the factory row `key`.
fn factory_row(connection: &Connection, table: Table, key: &str) -> Written<i64> {
    // The table name is one of two constants above, never outside text.
    let sql = format!("SELECT id FROM {} WHERE factory = ?1", table.name());
    connection
        .query_row(&sql, [key], |row| row.get(0))
        .optional()
        .map_err(storage)?
        // The factory rows come with migration 117 and cannot be deleted while a
        // subscription uses them; one deleted before the switch comes back at the end.
        .map_or_else(|| restore_factory(connection, table, key), Ok)
}

/// Writes again a factory row the library deleted, at the end of its list.
fn restore_factory(connection: &Connection, table: Table, key: &str) -> Written<i64> {
    match table {
        Table::Frequencies => {
            let rule = FactoryFrequency::from_key(key)
                .map_or(FrequencyRule::Irregular, FactoryFrequency::rule);
            let (unit, issues, units) = rule.to_koha();
            connection
                .execute(
                    "INSERT INTO serial_frequencies
                         (factory, position, unit, issues_per_unit, units_per_issue)
                     VALUES (?1, (SELECT coalesce(max(position), 0) + 1
                                  FROM serial_frequencies), ?2, ?3, ?4)",
                    params![key, unit.map(TimeUnit::as_str), issues, units],
                )
                .map_err(storage)?;
        }
        Table::Patterns => {
            connection
                .execute(
                    "INSERT INTO serial_patterns (factory, position)
                     VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM serial_patterns))",
                    [key],
                )
                .map_err(storage)?;
            let id = connection.last_insert_rowid();
            if let Some(factory) = FactoryPattern::from_key(key) {
                write_counters(connection, id, &factory.pattern()).map_err(storage)?;
            }
            return Ok(id);
        }
    }
    Ok(connection.last_insert_rowid())
}

/// Writes a library frequency, new or brought by an earlier switch, and its id. A row
/// already as Koha has it is left untouched, so a second switch changes nothing.
fn library_frequency(
    connection: &Connection,
    previous: Option<i64>,
    name: &str,
    rule: FrequencyRule,
) -> Written<i64> {
    let (unit, issues, units) = rule.to_koha();
    let unit = unit.map(TimeUnit::as_str);
    let name = free_name(connection, Table::Frequencies, name, previous).map_err(storage)?;
    if let Some(id) = previous {
        connection
            .execute(
                "UPDATE serial_frequencies
                 SET name = ?2, unit = ?3, issues_per_unit = ?4, units_per_issue = ?5,
                     row_version = row_version + 1
                 WHERE id = ?1 AND (name IS NOT ?2 OR unit IS NOT ?3
                     OR issues_per_unit IS NOT ?4 OR units_per_issue IS NOT ?5)",
                params![id, name, unit, issues, units],
            )
            .map_err(storage)?;
        return Ok(id);
    }
    connection
        .execute(
            "INSERT INTO serial_frequencies (name, position, unit, issues_per_unit, units_per_issue)
             VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM serial_frequencies),
                     ?2, ?3, ?4)",
            params![name, unit, issues, units],
        )
        .map_err(storage)?;
    Ok(connection.last_insert_rowid())
}

fn write_counters(
    connection: &Connection,
    id: i64,
    pattern: &NumberingPattern,
) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM serial_pattern_counters WHERE pattern_id = ?1",
        [id],
    )?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO serial_pattern_counters
             (pattern_id, slot, label, add_value, every, ceiling, reset_to, display)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for (slot, name) in Slot::ALL.into_iter().zip(["x", "y", "z"]) {
        if let Some(counter) = pattern.counter(slot) {
            insert.execute(params![
                id,
                name,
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

/// The counters of pattern `id`, as written, to compare with Koha's.
fn stored_counters(connection: &Connection, id: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare(
            "SELECT slot || '|' || coalesce(label, '') || '|' || add_value || '|' || every
                    || '|' || ceiling || '|' || reset_to || '|' || display
             FROM serial_pattern_counters WHERE pattern_id = ?1 ORDER BY slot",
        )?
        .query_map([id], |row| row.get(0))?
        .collect()
}

/// Writes a library pattern, new or brought by an earlier switch, and its id. A row
/// already as Koha has it is left untouched, so a second switch changes nothing.
fn library_pattern(
    connection: &Connection,
    previous: Option<i64>,
    name: &str,
    description: Option<&str>,
    pattern: &NumberingPattern,
) -> Written<i64> {
    let name = free_name(connection, Table::Patterns, name, previous).map_err(storage)?;
    let Some(id) = previous else {
        connection
            .execute(
                "INSERT INTO serial_patterns (name, description, position, formula)
                 VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM serial_patterns),
                         ?3)",
                params![name, description, pattern.formula()],
            )
            .map_err(storage)?;
        let id = connection.last_insert_rowid();
        write_counters(connection, id, pattern).map_err(storage)?;
        return Ok(id);
    };
    let before = stored_counters(connection, id).map_err(storage)?;
    write_counters(connection, id, pattern).map_err(storage)?;
    let counters_changed = before != stored_counters(connection, id).map_err(storage)?;
    connection
        .execute(
            "UPDATE serial_patterns
             SET name = ?2, description = ?3, formula = ?4, row_version = row_version + 1
             WHERE id = ?1 AND (?5 OR name IS NOT ?2 OR description IS NOT ?3
                 OR formula IS NOT ?4)",
            params![id, name, description, pattern.formula(), counters_changed],
        )
        .map_err(storage)?;
    Ok(id)
}

/// Puts the rows of `first`, in that order, at the head of the list, the others after
/// them in their order; a row whose place does not change keeps its version.
fn reorder(connection: &Connection, table: Table, first: &[i64]) -> rusqlite::Result<()> {
    // The table name is one of two constants above, never outside text.
    let ids: Vec<i64> = connection
        .prepare(&format!(
            "SELECT id FROM {} ORDER BY position, id",
            table.name()
        ))?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let rest = ids.into_iter().filter(|id| !first.contains(id));
    let mut update = connection.prepare(&format!(
        "UPDATE {} SET position = ?2, row_version = row_version + 1
         WHERE id = ?1 AND position IS NOT ?2",
        table.name()
    ))?;
    for (position, id) in (1_i64..).zip(first.iter().copied().chain(rest)) {
        update.execute(params![id, position])?;
    }
    Ok(())
}

/// Replaces the keys of `kind` with `keys`.
fn keep_keys(connection: &Connection, kind: i64, keys: &[(u64, i64)]) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM koha_keys WHERE kind = ?1", [kind])?;
    let mut insert = connection
        .prepare_cached("INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)")?;
    for (koha_id, local_id) in keys {
        insert.execute(params![kind, koha_id.to_string(), local_id])?;
    }
    Ok(())
}

/// Writes the batch in the one transaction of the command (items 21 to 25).
pub(crate) fn migrate(
    connection: &Connection,
    batch: &KohaSerialsBatch,
) -> Written<KohaSerialsMigrated> {
    let mut done = KohaSerialsMigrated::default();
    let before = earlier(connection, FREQUENCY_KEY).map_err(storage)?;
    let mut keys = Vec::with_capacity(batch.frequencies.len());
    let mut order: Vec<i64> = Vec::with_capacity(batch.frequencies.len());
    for frequency in &batch.frequencies {
        let previous = previous_row(connection, Table::Frequencies, &before, frequency.koha_id)?;
        let id = match &frequency.target {
            FrequencyTarget::Factory(factory) => {
                done.factory_frequencies += 1;
                factory_row(connection, Table::Frequencies, factory.key())?
            }
            FrequencyTarget::Library { name, rule } => {
                done.library_frequencies += 1;
                done.again += usize::from(previous.is_some());
                library_frequency(connection, previous, name, *rule)?
            }
        };
        keys.push((frequency.koha_id, id));
        if !order.contains(&id) {
            order.push(id);
        }
    }
    keep_keys(connection, FREQUENCY_KEY, &keys).map_err(storage)?;
    reorder(connection, Table::Frequencies, &order).map_err(storage)?;
    let before = earlier(connection, PATTERN_KEY).map_err(storage)?;
    let mut keys = Vec::with_capacity(batch.patterns.len());
    let mut order: Vec<i64> = Vec::with_capacity(batch.patterns.len());
    for pattern in &batch.patterns {
        let previous = previous_row(connection, Table::Patterns, &before, pattern.koha_id)?;
        let id = match &pattern.target {
            PatternTarget::Factory(factory) => {
                done.factory_patterns += 1;
                factory_row(connection, Table::Patterns, factory.key())?
            }
            PatternTarget::Library {
                name,
                description,
                pattern,
            } => {
                done.library_patterns += 1;
                done.again += usize::from(previous.is_some());
                library_pattern(connection, previous, name, description.as_deref(), pattern)?
            }
        };
        keys.push((pattern.koha_id, id));
        if !order.contains(&id) {
            order.push(id);
        }
    }
    keep_keys(connection, PATTERN_KEY, &keys).map_err(storage)?;
    reorder(connection, Table::Patterns, &order).map_err(storage)?;
    Ok(done)
}
