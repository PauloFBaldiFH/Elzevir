// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles received on an order, as a gift or in an exchange that wait for cataloging,
//! on SQLite (docs/specs/catalog/quality-rules.md, items 24 to 28). Whoever receives writes
//! a fact in the effect queue and this module, the catalog's, reacts to it in the same
//! transaction. The table calls `order` the origin of all of them, to tell them from the
//! records created at the desk.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::quality_rules::{
    FIRST_COPY_RECEIVED, FIRST_COPY_RETURNED, FirstCopy, QualityRulesError, TITLES_PER_PAGE,
    TitleToCatalog, TitlesToCatalog,
};
use elzevir_domain::catalog::{InstanceId, WorkId};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

/// The condition that the title `q` still waits (item 26): nothing is expected of it, so
/// only a person says when it is done, or the record misses something expected.
fn waits() -> String {
    format!(
        "q.origin = 'order' AND (
             EXISTS (SELECT 1 FROM quality_misses m WHERE m.instance_id = q.instance_id)
             OR ({}))",
        crate::quality_rules::expects_nothing()
    )
}

/// What brought copies of a record into the library.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Arrival {
    /// This order line, received now.
    Line(i64),
    /// This title of a gift or an exchange, accepted now.
    GiftTitle(i64),
}

/// Says that `arrival` brought the first copy the library has of `instance`, when nothing
/// else brought one: no other line received, no other title accepted, and no Item that came
/// another way (items 24 and 27).
///
/// # Errors
///
/// Fails if the database cannot be read or the effect cannot be written.
pub(crate) fn announce_first_copy(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    arrival: Arrival,
    day: Date,
) -> Result<(), StoreError> {
    let (line, title) = match arrival {
        Arrival::Line(line) => (Some(line), None),
        Arrival::GiftTitle(title) => (None, Some(title)),
    };
    // `IS NOT` also compares with the one of the two that is null.
    let first: bool = tx
        .connection()
        .prepare_cached(
            "SELECT NOT EXISTS (
                 SELECT 1 FROM order_lines l JOIN order_line_receipts r ON r.line_id = l.id
                 WHERE l.instance_id = ?1 AND l.id IS NOT ?2 AND r.received_on IS NOT NULL)
             AND NOT EXISTS (
                 SELECT 1 FROM gift_titles t WHERE t.instance_id = ?1 AND t.id IS NOT ?3)
             AND NOT EXISTS (
                 SELECT 1 FROM items i LEFT JOIN item_sources s ON s.item_id = i.id
                 WHERE i.instance_id = ?1
                     AND i.id NOT IN (SELECT item_id FROM order_line_items)
                     AND (?3 IS NULL OR s.title_id IS NOT ?3))",
        )?
        .query_row(params![instance.0, line, title], |row| row.get(0))?;
    if first {
        tx.emit_effect(
            FIRST_COPY_RECEIVED,
            &FirstCopy {
                instance,
                received_on: Some(day),
            },
        )?;
    }
    Ok(())
}

/// Says that nothing received or accepted of `instance` is left (items 26 and 27).
///
/// # Errors
///
/// Fails if the database cannot be read or the effect cannot be written.
pub(crate) fn announce_no_copy(tx: &WriteTx<'_>, instance: InstanceId) -> Result<(), StoreError> {
    let left: bool = tx
        .connection()
        .prepare_cached(
            "SELECT EXISTS (
                 SELECT 1 FROM order_lines l JOIN order_line_receipts r ON r.line_id = l.id
                 WHERE l.instance_id = ?1 AND r.received_on IS NOT NULL)
             OR EXISTS (SELECT 1 FROM gift_titles WHERE instance_id = ?1)",
        )?
        .query_row([instance.0], |row| row.get(0))?;
    if !left {
        tx.emit_effect(
            FIRST_COPY_RETURNED,
            &FirstCopy {
                instance,
                received_on: None,
            },
        )?;
    }
    Ok(())
}

/// Puts on the list, or takes off it, the records this command's effects name (item 27).
///
/// # Errors
///
/// Fails if the list cannot be written.
pub(crate) fn react(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    for (received, first) in announced(tx)? {
        match first.received_on.filter(|_| received) {
            Some(day) => connection.execute_cached(
                "INSERT INTO instances_to_catalog (instance_id, origin, since)
                 VALUES (?1, 'order', ?2) ON CONFLICT (instance_id) DO NOTHING",
                params![first.instance.0, day.to_string()],
            )?,
            None => connection.execute_cached(
                "DELETE FROM instances_to_catalog WHERE instance_id = ?1 AND origin = 'order'",
                [first.instance.0],
            )?,
        };
    }
    Ok(())
}

/// The first copies this command received (`true`) or gave back: the last effects of the
/// outbox.
fn announced(tx: &WriteTx<'_>) -> Result<Vec<(bool, FirstCopy)>, StoreError> {
    let mut effects = tx
        .connection()
        .prepare_cached("SELECT audit_seq, kind, payload FROM effect_outbox ORDER BY id DESC")?;
    let mut rows = effects.query([])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>(0)? != tx.audit_seq() {
            break;
        }
        let kind = row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?;
        if kind == FIRST_COPY_RECEIVED || kind == FIRST_COPY_RETURNED {
            let payload = row.get_ref(2)?.as_str().map_err(rusqlite::Error::from)?;
            found.push((kind == FIRST_COPY_RECEIVED, serde_json::from_str(payload)?));
        }
    }
    Ok(found)
}

/// Takes `instance` off the list because a person says it is cataloged (items 26 and 28).
pub(crate) fn finish(
    tx: &WriteTx<'_>,
    instance: InstanceId,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let left = tx
        .connection()
        .execute_cached(
            &format!(
                "DELETE FROM instances_to_catalog AS q WHERE q.instance_id = ?1 AND {}",
                waits()
            ),
            [instance.0],
        )
        .map_err(StoreError::from)?;
    if left == 0 {
        return Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::NotWaitingForCataloging(instance),
        )));
    }
    Ok(CatalogOutput::CatalogingFinished(instance))
}

fn page(connection: &Connection, asked: usize) -> Result<TitlesToCatalog, StoreError> {
    let total: i64 = connection
        .prepare_cached(&format!(
            "SELECT count(*) FROM instances_to_catalog q WHERE {}",
            waits()
        ))?
        .query_row([], |row| row.get(0))?;
    let total = u64::try_from(total).unwrap_or(0);
    let last = usize::try_from(total)
        .unwrap_or(usize::MAX)
        .div_ceil(TITLES_PER_PAGE)
        .max(1);
    let page = asked.clamp(1, last);
    let mut titles = connection
        .prepare_cached(&format!(
            "SELECT q.instance_id, i.work_id, i.title, q.since
             FROM instances_to_catalog q JOIN instances i ON i.id = q.instance_id
             WHERE {} ORDER BY q.since, q.instance_id LIMIT ?1 OFFSET ?2",
            waits()
        ))?
        .query_map(
            params![
                i64::try_from(TITLES_PER_PAGE).unwrap_or(i64::MAX),
                i64::try_from((page - 1).saturating_mul(TITLES_PER_PAGE)).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(TitleToCatalog {
                    instance: InstanceId(row.get(0)?),
                    work: WorkId(row.get(1)?),
                    title: row.get(2)?,
                    received_on: row.get::<_, String>(3)?.parse().map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(3, Type::Text, Box::new(error))
                    })?,
                    missing: Vec::new(),
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let instances: Vec<_> = titles.iter().map(|title| title.instance).collect();
    let mut missing = crate::quality_rules::missing_of(connection, &instances)?;
    for title in &mut titles {
        title.missing = missing.remove(&title.instance).unwrap_or_default();
    }
    Ok(TitlesToCatalog {
        titles,
        total,
        page,
    })
}

/// The page `asked` of the list, for the port of the rules.
pub(crate) fn read(
    store: &ElzevirStore,
    asked: usize,
) -> Result<TitlesToCatalog, QualityRulesError> {
    store
        .readers()
        .read(|connection| page(connection, asked))
        .map_err(|error| QualityRulesError::Unavailable(error.to_string()))
}
