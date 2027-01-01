// SPDX-License-Identifier: GPL-3.0-or-later
//! The templates of the desk form of a patron: the Standard one, and those of the
//! categories that have their own (docs/specs/circulation/patron-form.md, items 15 to 30).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_template::{
    KeptPatronTemplate, PatronTemplateChange, checked_template, extras,
};
use elzevir_app::patrons::{PatronOutput, PatronRefusal};
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId};
use elzevir_domain::patron_form::{FieldDemand, FormField, PatronForm};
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

/// The id and version of the template of `category`, or of the Standard one; none before
/// the first change.
fn stored(
    connection: &Connection,
    category: Option<PatronCategoryId>,
) -> rusqlite::Result<Option<(i64, i64)>> {
    connection
        .query_row(
            "SELECT id, row_version FROM patron_templates WHERE category_id IS ?1",
            [category.map(|category| category.0)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// The categories with a template of their own; one that went back to the Standard keeps
/// only its version.
pub(crate) fn categories(connection: &Connection) -> Result<Vec<PatronCategoryId>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT category_id FROM patron_templates template
         WHERE category_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM patron_template_sections WHERE template_id = template.id)
         ORDER BY category_id",
    )?;
    let ids = statement.query_map([], |row| row.get(0).map(PatronCategoryId))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// The form of the patrons of `category`: what its template asks over the library's choices
/// (item 26).
pub(crate) fn form_of(
    connection: &Connection,
    category: PatronCategoryId,
) -> Result<PatronForm, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT field, demand FROM patron_template_fields
         WHERE template_id = (SELECT id FROM patron_templates WHERE category_id = ?1)
           AND field IS NOT NULL AND demand IS NOT NULL",
    )?;
    let asked = statement
        .query_map([category.0], |row| {
            Ok((row.get(0)?, demand_of(row.get(1)?)))
        })?
        .collect::<rusqlite::Result<Vec<(String, Option<FieldDemand>)>>>()?;
    let of = |field: FormField| {
        let (_, demand) = asked.iter().find(|(name, _)| name == field.name())?;
        *demand
    };
    Ok(crate::policy::patron_form(connection)?.with(of))
}

/// A demand read back; the column's CHECK keeps its names.
fn demand_of(name: Option<String>) -> Option<FieldDemand> {
    FieldDemand::from_name(&name?)
}

/// The template in force for `category`, with every field of its form (items 19 and 25).
pub(crate) fn kept(
    connection: &Connection,
    category: Option<PatronCategoryId>,
) -> Result<KeptPatronTemplate, StoreError> {
    let now = stored(connection, category)?;
    let row_version = now.map_or(0, |(_, version)| version);
    let mut template = now.map_or(Ok(PatronTemplate::default()), |(id, _)| {
        written(connection, id)
    })?;
    let own = !template.sections.is_empty();
    if !own
        && category.is_some()
        && let Some((standard, _)) = stored(connection, None)?
    {
        template = written(connection, standard)?;
    }
    // The Standard form has every additional field, also those of other categories: a patron
    // may hold one (item 29).
    let registry = crate::patron_fields::fields(connection)?;
    let fields = extras(&registry, category.filter(|_| own));
    Ok(KeptPatronTemplate {
        template: template.completed(&fields),
        row_version,
        own,
    })
}

/// The template `id` as it was saved; without a section after going back.
fn written(connection: &Connection, id: i64) -> rusqlite::Result<PatronTemplate> {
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
    Ok(template)
}

/// The fields of a section, in order.
fn rows(
    connection: &Connection,
    template: i64,
    section: i64,
) -> rusqlite::Result<Vec<TemplateRow>> {
    let mut statement = connection.prepare_cached(
        "SELECT field, extra_id, label, help, starting, demand FROM patron_template_fields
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
            demand: demand_of(row.get(5)?),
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
    let category = change.category();
    if let Some(category) = category
        && !exists(connection, category).map_err(StoreError::from)?
    {
        return Err(refused(PatronRefusal::UnknownCategory));
    }
    let now = stored(connection, category).map_err(StoreError::from)?;
    if now.map_or(0, |(_, version)| version) != change.row_version() {
        return Err(refused(PatronRefusal::FormStale));
    }
    let template = match change {
        PatronTemplateChange::Save { template, .. } => {
            let fields = crate::patron_fields::fields(connection)?;
            let template = checked_template(template.clone(), category, &fields)
                .map_err(|problem| refused(PatronRefusal::Template(problem)))?;
            Some(template)
        }
        PatronTemplateChange::Reset { .. } => None,
    };
    write(connection, category, now, template.as_ref()).map_err(StoreError::from)?;
    Ok(PatronOutput::TemplateChanged)
}

fn exists(connection: &Connection, category: PatronCategoryId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patron_categories WHERE id = ?1)",
        [category.0],
        |row| row.get(0),
    )
}

/// Writes `template` in place of the one kept, or only takes that one away. The version
/// goes on either way, so a page opened before never matches it again.
fn write(
    connection: &Connection,
    category: Option<PatronCategoryId>,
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
            "INSERT INTO patron_templates (category_id) VALUES (?1)",
            [category.map(|category| category.0)],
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
                     extra_id, label, help, starting, demand)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    place,
                    position,
                    field,
                    extra,
                    row.label,
                    row.help,
                    row.starting.as_ref().map(starting_code),
                    row.demand.map(FieldDemand::name)
                ],
            )?;
        }
    }
    Ok(())
}
