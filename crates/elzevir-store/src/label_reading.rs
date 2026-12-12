// SPDX-License-Identifier: GPL-3.0-or-later
//! What labels print, read from SQLite (docs/specs/catalog/labels.md, item 60): each
//! Item's columns with the names of its branch, type, place and collection, and once per
//! Instance its identifiers, its Work's main entry and first subject and its statements.

use std::collections::HashMap;

use elzevir_app::label_reading::{LabelReadError, LabelReader, LabelSource};
use elzevir_domain::catalog::{IdentifierKind, InstanceId, ItemId};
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

/// The sources of `items`, in order, reading each Instance once.
fn sources(connection: &Connection, items: &[ItemId]) -> Result<Vec<LabelSource>, LabelReadError> {
    let mut shared: HashMap<InstanceId, InstanceParts> = HashMap::new();
    let mut statement = connection.prepare_cached(ITEM).map_err(failed)?;
    let mut sources = Vec::with_capacity(items.len());
    for item in items {
        let row = statement
            .query_row([item.0], |row| {
                Ok((
                    (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?),
                    LabelSource {
                        item: *item,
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
            .map_err(failed)?;
        // An Item deleted since it was chosen prints nothing.
        let Some(((instance, work), source)) = row else {
            continue;
        };
        let parts = if let Some(parts) = shared.get(&InstanceId(instance)) {
            parts.clone()
        } else {
            let parts = instance_parts(connection, instance, work)?;
            shared.insert(InstanceId(instance), parts.clone());
            parts
        };
        sources.push(LabelSource {
            isbn: parts.isbn,
            issn: parts.issn,
            contributor: parts.contributor,
            subject: parts.subject,
            instance: parts.instance,
            ..source
        });
    }
    Ok(sources)
}

impl LabelReader for ElzevirStore {
    fn label_sources(&self, items: &[ItemId]) -> Result<Vec<LabelSource>, LabelReadError> {
        self.readers().read(|connection| sources(connection, items))
    }
}
