// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.change_template`: changes of many records kept under a name
//! (docs/specs/catalog/record-batches.md, items 42 to 46).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::listing::sort_key;
use elzevir_app::record_batches::{
    ChangeTemplate, RecordChange, SeenTemplate, TemplateEdit, TemplateId, TemplateRefusal,
};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::record_batches::Failed;
use crate::{StoreError, WriteTx};

fn refuse(refusal: TemplateRefusal) -> Failed {
    refused(CatalogRefusal::Template(refusal))
}

/// When a batch of records was emptied (item 48); added when missing.
pub(crate) fn add_column(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('record_batches')
                        WHERE name = 'emptied_at')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch("ALTER TABLE record_batches ADD COLUMN emptied_at INTEGER;")?;
    }
    Ok(())
}

/// Runs one write of a template inside the writer's transaction.
pub(crate) fn change_template(
    tx: &WriteTx<'_>,
    edit: &TemplateEdit,
) -> Result<CatalogOutput, Failed> {
    let connection = tx.connection();
    let edit = edit.clone().checked().map_err(refuse)?;
    if let Some(template) = edit.template() {
        as_read(connection, template)?;
    }
    let id = match edit {
        TemplateEdit::Create { name, change, at } => {
            free(connection, &name, None)?;
            create(tx, &name, &change, at)?
        }
        TemplateEdit::Replace {
            template,
            change,
            at,
        } => {
            replace(tx, template.id, &change, at)?;
            template.id
        }
        TemplateEdit::Rename { template, name } => {
            free(connection, &name, Some(template.id))?;
            connection
                .execute(
                    "UPDATE change_templates SET name = ?2, row_version = row_version + 1
                     WHERE id = ?1",
                    params![template.id.0, name],
                )
                .map_err(StoreError::from)?;
            template.id
        }
        TemplateEdit::Delete { template } => {
            connection
                .execute(
                    "DELETE FROM change_templates WHERE id = ?1",
                    [template.id.0],
                )
                .map_err(StoreError::from)?;
            template.id
        }
    };
    Ok(CatalogOutput::TemplateChanged(id))
}

fn create(
    tx: &WriteTx<'_>,
    name: &str,
    change: &RecordChange,
    at: Timestamp,
) -> Result<TemplateId, StoreError> {
    let connection = tx.connection();
    connection.execute(
        "INSERT INTO change_templates (name, change, author_id, saved_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            name,
            serde_json::to_string(change)?,
            tx.actor(),
            at.as_second()
        ],
    )?;
    Ok(TemplateId(connection.last_insert_rowid()))
}

fn replace(
    tx: &WriteTx<'_>,
    template: TemplateId,
    change: &RecordChange,
    at: Timestamp,
) -> Result<(), StoreError> {
    tx.connection().execute(
        "UPDATE change_templates SET change = ?2, author_id = ?3, saved_at = ?4,
                row_version = row_version + 1
         WHERE id = ?1",
        params![
            template.0,
            serde_json::to_string(change)?,
            tx.actor(),
            at.as_second()
        ],
    )?;
    Ok(())
}

/// Refuses a template that is gone, or that someone wrote since it was read (item 46).
fn as_read(connection: &Connection, template: SeenTemplate) -> Result<(), Failed> {
    let version: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM change_templates WHERE id = ?1",
            [template.id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    match version {
        None => Err(refuse(TemplateRefusal::Unknown(template.id))),
        Some(version) if version != template.row_version => {
            Err(refuse(TemplateRefusal::Moved(template.id)))
        }
        Some(_) => Ok(()),
    }
}

/// Refuses the name of a template other than `own` (item 42; names.md, item 3).
fn free(connection: &Connection, name: &str, own: Option<TemplateId>) -> Result<(), Failed> {
    let names: Vec<(i64, String)> = connection
        .prepare_cached("SELECT id, name FROM change_templates")
        .and_then(|mut statement| {
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(StoreError::from)?;
    let stored = (names.iter())
        .find(|(id, _)| Some(TemplateId(*id)) == own)
        .map(|(_, name)| name.clone());
    let other = names
        .into_iter()
        .map(|(id, name)| (TemplateId(id), name))
        .find(|(id, other)| {
            Some(*id) != own && elzevir_domain::names::taken(name, stored.as_deref(), [other])
        });
    match other {
        Some((id, _)) => Err(refuse(TemplateRefusal::NameTaken(id))),
        None => Ok(()),
    }
}

/// Every template, by name with case and accents aside.
pub(crate) fn change_templates(connection: &Connection) -> Result<Vec<ChangeTemplate>, StoreError> {
    let rows: Vec<(i64, String, String, String, i64, i64)> = connection
        .prepare_cached(
            "SELECT t.id, t.name, t.change, coalesce(a.login, ''), t.saved_at, t.row_version
             FROM change_templates t LEFT JOIN staff_accounts a ON a.id = t.author_id",
        )?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut templates = rows
        .into_iter()
        .map(|(id, name, change, author, saved, row_version)| {
            Ok(ChangeTemplate {
                id: TemplateId(id),
                name,
                change: serde_json::from_str(&change)?,
                author,
                saved: crate::record_batches_read::moment(saved)?,
                row_version,
            })
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    templates.sort_by_cached_key(|template| (sort_key(&template.name), template.id));
    Ok(templates)
}
