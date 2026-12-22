// SPDX-License-Identifier: GPL-3.0-or-later
//! The linking entries (`760` to `787`) of the records stored before the model read them
//! (docs/specs/catalog/linking-entries.md, item 11).

use elzevir_app::marc_mapping::source_links;
use elzevir_app::unimarc::with_links;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, Row, params};

use crate::StoreError;
use crate::statements::read_description;

/// Gives every stored Work and Instance the relations its kept source records say and it
/// does not hold yet, after the statements it has: nothing already described changes. A
/// Work of several records gets the relations of them all, since each record goes out with
/// what the Work says. The records of a changed Work get a new version and are indexed
/// again, for the titles they are now found by. The MARC21 projection kept with a UNIMARC
/// record first gains the entries its original has.
pub(crate) fn backfill(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(&format!("{SOURCES} ORDER BY i.work_id, i.id"))?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        read_entries(connection, row)?;
    }
    Ok(())
}

/// The same for the one Instance `id`, back from the bin with an image made before the
/// model read these entries (docs/specs/catalog/record-bin.md, item 13a).
pub(crate) fn of_restored(connection: &Connection, id: i64) -> Result<(), StoreError> {
    let mut sources = connection.prepare(&format!("{SOURCES} WHERE i.id = ?1"))?;
    let mut rows = sources.query([id])?;
    if let Some(row) = rows.next()? {
        read_entries(connection, row)?;
    }
    Ok(())
}

/// Each stored Instance with its Work, its source record and, when it was read from
/// UNIMARC, the original record.
const SOURCES: &str = "SELECT i.work_id, i.id, s.record, o.original FROM instances i
     JOIN source_records s ON s.instance_id = i.id
     LEFT JOIN original_records o ON o.instance_id = i.id AND o.family = 'UNIMARC'";

/// Reads the entries of one row of [`SOURCES`].
fn read_entries(connection: &Connection, row: &Row<'_>) -> Result<(), StoreError> {
    let (work, instance): (i64, i64) = (row.get(0)?, row.get(1)?);
    let source: Vec<u8> = row.get(2)?;
    let original: Option<Vec<u8>> = row.get(3)?;
    let projected = original.and_then(|original| with_links(&source, &original));
    if let Some(projected) = &projected {
        connection.execute(
            "UPDATE source_records SET record = ?2 WHERE instance_id = ?1",
            params![instance, projected],
        )?;
    }
    let Some((of_work, of_instance)) = source_links(projected.as_ref().unwrap_or(&source)) else {
        return Ok(());
    };
    let work_changed = add(connection, EntityKind::Work, work, of_work)?;
    let instance_changed = add(connection, EntityKind::Instance, instance, of_instance)?;
    if work_changed || instance_changed {
        changed(connection, work)?;
    }
    Ok(())
}

/// Adds the statements the entity lacks; whether there was one.
fn add(
    connection: &Connection,
    entity: EntityKind,
    id: i64,
    statements: Vec<Statement>,
) -> Result<bool, StoreError> {
    if statements.is_empty() {
        return Ok(false);
    }
    let mut description = read_description(connection, EntityRef { entity, id })?;
    let before = description.statements.len();
    for statement in statements {
        if !description.statements.contains(&statement) {
            description.statements.push(statement);
        }
    }
    if description.statements.len() == before {
        return Ok(false);
    }
    crate::schema::describe(connection, entity, id, &description)?;
    Ok(true)
}

/// A new version of the Work and its Instances, so the OPAC's cache and the OAI-PMH
/// datestamp follow, and the Instances queued for the index, as a command would queue them.
fn changed(connection: &Connection, work: i64) -> Result<(), StoreError> {
    connection.execute(
        "UPDATE works SET row_version = row_version + 1 WHERE id = ?1",
        params![work],
    )?;
    connection.execute(
        "UPDATE instances SET row_version = row_version + 1 WHERE work_id = ?1",
        params![work],
    )?;
    connection.execute(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT (SELECT max(seq) FROM audit_log), 'catalog.reindex_instance',
                json_object('instance', id)
         FROM instances WHERE work_id = ?1 AND EXISTS (SELECT 1 FROM audit_log)",
        params![work],
    )?;
    Ok(())
}
