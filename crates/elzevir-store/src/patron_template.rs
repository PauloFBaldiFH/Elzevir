// SPDX-License-Identifier: GPL-3.0-or-later
//! The Standard template of the desk form of a patron
//! (docs/specs/circulation/patron-form.md, items 15 to 24).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_template::{
    KeptPatronTemplate, PatronTemplateChange, checked_template, extras,
};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::patron::PatronFieldId;
use elzevir_domain::patron_template::{
    PatronStart, PatronTemplate, TemplateEntry, TemplatePart, TemplateRow,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, StoreError};

/// The migration: the one category of each additional field goes to the table of several,
/// and its column leaves. Running it again changes nothing.
pub(crate) fn migrate(connection: &Connection) -> rusqlite::Result<()> {
    let old: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_fields')
                        WHERE name = 'category_id')",
        [],
        |row| row.get(0),
    )?;
    if old {
        connection.execute_batch(
            "INSERT OR IGNORE INTO patron_field_categories (field_id, category_id)
                 SELECT id, category_id FROM patron_fields WHERE category_id IS NOT NULL;
             ALTER TABLE patron_fields DROP COLUMN category_id;",
        )?;
    }
    Ok(())
}

/// The template's id and version; none before the first change.
fn stored(connection: &Connection) -> rusqlite::Result<Option<(i64, i64)>> {
    connection
        .query_row(
            "SELECT id, row_version FROM patron_templates WHERE category_id IS NULL",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// The template in force, with every field of the form (item 19).
pub(crate) fn kept(connection: &Connection) -> Result<KeptPatronTemplate, StoreError> {
    let fields = extras(&crate::patron_fields::fields(connection)?);
    let Some((id, row_version)) = stored(connection)? else {
        return Ok(KeptPatronTemplate {
            template: PatronTemplate::original(&fields),
            row_version: 0,
        });
    };
    let mut sections = connection.prepare_cached(
        "SELECT position, name FROM patron_template_sections WHERE template_id = ?1
         ORDER BY position",
    )?;
    let sections = sections
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    let mut template = PatronTemplate::default();
    for (position, name) in sections {
        template.sections.push(TemplatePart {
            name,
            rows: rows(connection, id, position)?,
        });
    }
    Ok(KeptPatronTemplate {
        template: template.completed(&fields),
        row_version,
    })
}

/// The fields of a section, in order.
fn rows(
    connection: &Connection,
    template: i64,
    section: i64,
) -> rusqlite::Result<Vec<TemplateRow>> {
    let mut statement = connection.prepare_cached(
        "SELECT field, extra_id, label, help, starting FROM patron_template_fields
         WHERE template_id = ?1 AND section = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map([template, section], |row| {
        let entry = match row.get::<_, Option<i64>>(1)? {
            Some(id) => Some(TemplateEntry::Extra(PatronFieldId(id))),
            None => TemplateEntry::from_name(&row.get::<_, String>(0)?),
        };
        // A name that a later version wrote is no field here; the form stays whole without it.
        let Some(entry) = entry else {
            return Ok(None);
        };
        Ok(Some(TemplateRow {
            entry,
            label: row.get(2)?,
            help: row.get(3)?,
            starting: row.get::<_, Option<String>>(4)?.map(starting_of),
        }))
    })?;
    rows.filter_map(Result::transpose).collect()
}

/// How a starting value is kept: a text after `=`, which no code begins with.
fn starting_code(starting: &PatronStart) -> String {
    match starting {
        PatronStart::Text(text) => format!("={text}"),
        PatronStart::Today => "today".to_owned(),
    }
}

fn starting_of(code: String) -> PatronStart {
    match code.strip_prefix('=') {
        Some(text) => PatronStart::Text(text.to_owned()),
        None if code == "today" => PatronStart::Today,
        None => PatronStart::Text(code),
    }
}

/// Applies one change inside the writer's transaction.
pub(crate) fn change(
    connection: &Connection,
    change: &PatronTemplateChange,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let (PatronTemplateChange::Save { row_version, .. }
    | PatronTemplateChange::Reset { row_version }) = change;
    let now = stored(connection).map_err(StoreError::from)?;
    if now.map_or(0, |(_, version)| version) != *row_version {
        return Err(refused(PatronRefusal::FormStale));
    }
    let template = match change {
        PatronTemplateChange::Save { template, .. } => {
            let fields = crate::patron_fields::fields(connection)?;
            let template = checked_template(template.clone(), &fields)
                .map_err(|problem| refused(PatronRefusal::Template(problem)))?;
            Some(template)
        }
        PatronTemplateChange::Reset { .. } => None,
    };
    write(connection, now, template.as_ref()).map_err(StoreError::from)?;
    Ok(PatronOutput::TemplateChanged)
}

/// Writes `template` in place of the one kept, or only takes that one away. The version
/// goes on either way, so a page opened before never matches it again.
fn write(
    connection: &Connection,
    now: Option<(i64, i64)>,
    template: Option<&PatronTemplate>,
) -> rusqlite::Result<()> {
    let id = if let Some((id, _)) = now {
        connection.execute(
            "UPDATE patron_templates SET row_version = row_version + 1 WHERE id = ?1",
            [id],
        )?;
        connection.execute(
            "DELETE FROM patron_template_sections WHERE template_id = ?1",
            [id],
        )?;
        id
    } else {
        connection.execute(
            "INSERT INTO patron_templates (category_id) VALUES (NULL)",
            [],
        )?;
        connection.last_insert_rowid()
    };
    let sections = template.map_or(&[][..], |template| &template.sections);
    for (section, place) in sections.iter().zip(0_i64..) {
        connection.execute(
            "INSERT INTO patron_template_sections (template_id, position, name)
             VALUES (?1, ?2, ?3)",
            params![id, place, section.name],
        )?;
        for (row, position) in section.rows.iter().zip(0_i64..) {
            let (field, extra) = match row.entry {
                TemplateEntry::Extra(extra) => (None, Some(extra.0)),
                entry => (Some(entry.name()), None),
            };
            connection.execute(
                "INSERT INTO patron_template_fields (template_id, section, position, field,
                     extra_id, label, help, starting)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    place,
                    position,
                    field,
                    extra,
                    row.label,
                    row.help,
                    row.starting.as_ref().map(starting_code)
                ],
            )?;
        }
    }
    Ok(())
}
