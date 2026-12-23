// SPDX-License-Identifier: GPL-3.0-or-later
//! What labels print, read from SQLite (docs/specs/catalog/labels.md, item 60): each
//! Item's columns with the names of its branch, type, place and collection, and once per
//! Instance its identifiers, its Work's main entry and first subject and its statements.

use std::collections::HashMap;

use elzevir_app::label_reading::{LabelReadError, LabelReader, LabelSource, label_values};
use elzevir_domain::catalog::{IdentifierKind, InstanceId, ItemId};
use elzevir_domain::label_design::LabelValues;
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension};

use elzevir_app::catalog::NamePart;

use crate::ElzevirStore;
use crate::catalog::name_parts_of_column;

/// What every Item of one Instance shares.
#[derive(Clone)]
struct InstanceParts {
    isbn: Option<String>,
    issn: Option<String>,
    contributor: Option<(String, Vec<NamePart>)>,
    subject: Option<String>,
    instance: elzevir_domain::statement::Description,
}

fn failed(error: impl std::fmt::Display) -> LabelReadError {
    LabelReadError(error.to_string())
}

const ITEM: &str = "SELECT i.instance_id, n.work_id, b.name, i.call_number, i.copy_number,
        i.inventory_number, i.barcode, p.name, s.name, c.name, n.title, n.series, n.place,
        n.publisher, n.date, n.extent
    FROM items i JOIN instances n ON n.id = i.instance_id
    LEFT JOIN branches b ON b.id = i.home_branch
    LEFT JOIN circulation_policies p ON p.id = i.policy_id
    LEFT JOIN sublocations s ON s.id = i.sublocation_id
    LEFT JOIN collections c ON c.id = i.collection_id
    WHERE i.id = ?1";

/// The first identifier of `kind` of the Instance.
fn identifier(
    connection: &Connection,
    instance: i64,
    kind: IdentifierKind,
) -> Result<Option<String>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
             ORDER BY position LIMIT 1",
        )?
        .query_row(rusqlite::params![instance, kind.code()], |row| row.get(0))
        .optional()
}

fn instance_parts(
    connection: &Connection,
    instance: i64,
    work: i64,
) -> Result<InstanceParts, LabelReadError> {
    let contributor: Option<(String, String)> = connection
        .prepare_cached(
            "SELECT a.heading, a.name_parts FROM contributions c JOIN agents a ON a.id = c.agent_id
             WHERE c.work_id = ?1 AND c.is_primary = 1 ORDER BY c.position LIMIT 1",
        )
        .and_then(|mut statement| {
            statement
                .query_row([work], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()
        })
        .map_err(failed)?;
    let contributor = contributor
        .map(|(heading, parts)| name_parts_of_column(&parts).map(|parts| (heading, parts)))
        .transpose()
        .map_err(failed)?;
    let subject = connection
        .prepare_cached(
            "SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
             WHERE w.work_id = ?1 ORDER BY w.position LIMIT 1",
        )
        .and_then(|mut statement| statement.query_row([work], |row| row.get(0)).optional())
        .map_err(failed)?;
    Ok(InstanceParts {
        isbn: identifier(connection, instance, IdentifierKind::Isbn).map_err(failed)?,
        issn: identifier(connection, instance, IdentifierKind::Issn).map_err(failed)?,
        contributor,
        subject,
        instance: crate::statements::read_description(
            connection,
            EntityRef {
                entity: EntityKind::Instance,
                id: instance,
            },
        )
        .map_err(failed)?,
    })
}

/// What [`ITEM`] reads, for an Item of the Instance that is not saved yet.
const NEW_ITEM: &str = "SELECT n.id, n.work_id, NULL, NULL, NULL, NULL, NULL, NULL, NULL,
        NULL, n.title, n.series, n.place, n.publisher, n.date, n.extent
    FROM instances n WHERE n.id = ?1";

/// The Instance and the Work of a row, and its source before [`completed`].
type RowSource = ((InstanceId, i64), LabelSource);

/// The row `id` of `sql`, which is [`ITEM`] or [`NEW_ITEM`], as the source of `item`, with
/// its Instance and its Work.
fn row_source(
    connection: &Connection,
    sql: &str,
    id: i64,
    item: ItemId,
) -> Result<Option<RowSource>, LabelReadError> {
    connection
        .prepare_cached(sql)
        .map_err(failed)?
        .query_row([id], |row| {
            Ok((
                (InstanceId(row.get(0)?), row.get(1)?),
                LabelSource {
                    item,
                    branch: row.get(2)?,
                    call_number: row.get(3)?,
                    copy_number: row.get(4)?,
                    accession_number: row.get(5)?,
                    barcode: row.get(6)?,
                    item_type: row.get(7)?,
                    location: row.get(8)?,
                    collection: row.get(9)?,
                    title: row.get(10)?,
                    series: row.get(11)?,
                    place: row.get(12)?,
                    publisher: row.get(13)?,
                    date: row.get(14)?,
                    extent: row.get(15)?,
                    isbn: None,
                    issn: None,
                    contributor: None,
                    subject: None,
                    instance: elzevir_domain::statement::Description::default(),
                },
            ))
        })
        .optional()
        .map_err(failed)
}

/// `source` with what every Item of its Instance shares.
fn completed(source: LabelSource, parts: InstanceParts) -> LabelSource {
    LabelSource {
        isbn: parts.isbn,
        issn: parts.issn,
        contributor: parts.contributor,
        subject: parts.subject,
        instance: parts.instance,
        ..source
    }
}

/// The sources of `items`, in order, reading each Instance once.
fn sources(connection: &Connection, items: &[ItemId]) -> Result<Vec<LabelSource>, LabelReadError> {
    let mut shared: HashMap<InstanceId, InstanceParts> = HashMap::new();
    let mut sources = Vec::with_capacity(items.len());
    for item in items {
        // An Item deleted since it was chosen prints nothing.
        let Some(((instance, work), source)) = row_source(connection, ITEM, item.0, *item)? else {
            continue;
        };
        let parts = if let Some(parts) = shared.get(&instance) {
            parts.clone()
        } else {
            let parts = instance_parts(connection, instance.0, work)?;
            shared.insert(instance, parts.clone());
            parts
        };
        sources.push(completed(source, parts));
    }
    Ok(sources)
}

/// What a label of an Item of `instance` that is not saved yet can print.
fn new_item(
    connection: &Connection,
    instance: InstanceId,
) -> Result<Option<LabelValues>, LabelReadError> {
    // The number of an Item is not one of the values.
    let unsaved = ItemId(0);
    let Some(((instance, work), source)) = row_source(connection, NEW_ITEM, instance.0, unsaved)?
    else {
        return Ok(None);
    };
    let parts = instance_parts(connection, instance.0, work)?;
    Ok(Some(label_values(&completed(source, parts))))
}

impl LabelReader for ElzevirStore {
    fn label_sources(&self, items: &[ItemId]) -> Result<Vec<LabelSource>, LabelReadError> {
        self.readers().read(|connection| sources(connection, items))
    }

    fn instance_label(&self, instance: InstanceId) -> Result<Option<LabelValues>, LabelReadError> {
        self.readers()
            .read(|connection| new_item(connection, instance))
    }
}
