// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates on SQLite (docs/specs/catalog/record-templates.md, items 13 to 15),
//! and what was chosen for the form of a record (item 1c).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::form_templates::{
    FormChoice, FormTemplateCommand, FormTemplateError, FormTemplateId, FormTemplateRefusal,
    FormTemplates, KeptList, KeptTemplate, MAX_TEMPLATES, TemplateEffect,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, SubjectKind};
use elzevir_domain::form_template::{
    Demand, FieldName, FormTemplate, StartingValue, TemplateField, TemplateSection, TemplateUse,
    ValueSource, offered,
};
use elzevir_domain::statement::EntityKind;
use elzevir_domain::value_list::ValueListId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::quality_rules::{counted, demands_changed, own_place, reread};
use crate::statements::{kind_number, kind_of};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// The entities a template has fields of.
const ENTITIES: [EntityKind; 3] = [EntityKind::Work, EntityKind::Instance, EntityKind::Item];

pub(crate) type Outcome<T> = Result<T, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: FormTemplateRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::FormTemplates(refusal))
}

/// Whether the template `id` is on, and its demands count.
fn is_on(connection: &Connection, id: FormTemplateId) -> Result<bool, StoreError> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM form_templates WHERE id = ?1 AND is_on)",
        [id.0],
        |row| row.get(0),
    )?)
}

/// Applies a change to the templates.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &FormTemplateCommand) -> Outcome<WriteOutput> {
    let connection = tx.connection();
    let id = match command {
        FormTemplateCommand::Add(template) => add(connection, template)?,
        FormTemplateCommand::Save {
            id,
            template,
            row_version,
        } => {
            let template = checked(connection, template, Some(*id))?;
            let changed = connection.execute(
                "UPDATE form_templates
                 SET name = ?3, description = ?4, row_version = row_version + 1
                 WHERE id = ?1 AND row_version = ?2",
                params![id.0, row_version, template.name, template.description],
            );
            one(changed)?;
            write(connection, *id, &template)?;
            if is_on(connection, *id)? {
                demands_changed(connection)?;
            }
            *id
        }
        FormTemplateCommand::Move { id, up, .. } => {
            trade_places(connection, *id, *up)?;
            *id
        }
        FormTemplateCommand::Switch {
            id,
            on,
            row_version,
            ..
        } => {
            one(connection.execute(
                "UPDATE form_templates SET is_on = ?3, row_version = row_version + 1
                 WHERE id = ?1 AND row_version = ?2",
                params![id.0, row_version, on],
            ))?;
            demands_changed(connection)?;
            *id
        }
        FormTemplateCommand::Delete {
            id, row_version, ..
        } => {
            let counted = is_on(connection, *id)?;
            one(connection.execute(
                "DELETE FROM form_templates WHERE id = ?1 AND row_version = ?2",
                params![id.0, row_version],
            ))?;
            if counted {
                demands_changed(connection)?;
            }
            *id
        }
        FormTemplateCommand::AddList(_)
        | FormTemplateCommand::SaveList { .. }
        | FormTemplateCommand::DeleteList { .. } => {
            crate::value_lists::apply(connection, command)?;
            return Ok(WriteOutput::FormTemplates(None));
        }
        FormTemplateCommand::Choose { instance, choice } => {
            let chosen = choose(connection, *instance, *choice)?;
            reread(connection, instance.0)?;
            return Ok(WriteOutput::FormTemplates(chosen));
        }
    };
    Ok(WriteOutput::FormTemplates(Some(id)))
}

/// Keeps what the form of `instance` is drawn by, over what was chosen before.
fn choose(
    connection: &Connection,
    instance: InstanceId,
    choice: Option<FormChoice>,
) -> Outcome<Option<FormTemplateId>> {
    let is_there = |table: &str, id: i64| -> Outcome<bool> {
        let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)");
        let there = connection.query_row(&sql, [id], |row| row.get(0));
        Ok(there.map_err(StoreError::from)?)
    };
    if !is_there("instances", instance.0)? {
        return Err(refused(FormTemplateRefusal::NoRecord));
    }
    let template = match choice {
        None => {
            connection
                .execute(
                    "DELETE FROM instance_form_templates WHERE instance_id = ?1",
                    [instance.0],
                )
                .map_err(StoreError::from)?;
            return Ok(None);
        }
        Some(FormChoice::Complete) => None,
        Some(FormChoice::Template(id)) => Some(id),
    };
    if let Some(id) = template
        && !is_there("form_templates", id.0)?
    {
        return Err(refused(FormTemplateRefusal::Stale));
    }
    connection
        .execute(
            "INSERT INTO instance_form_templates (instance_id, template_id) VALUES (?1, ?2)
             ON CONFLICT (instance_id) DO UPDATE SET template_id = excluded.template_id",
            params![instance.0, template.map(|id| id.0)],
        )
        .map_err(StoreError::from)?;
    Ok(template)
}

/// What was chosen for the form of `instance`.
fn chosen(connection: &Connection, instance: InstanceId) -> Result<Option<FormChoice>, StoreError> {
    let template: Option<Option<i64>> = connection
        .prepare_cached("SELECT template_id FROM instance_form_templates WHERE instance_id = ?1")?
        .query_row([instance.0], |row| row.get(0))
        .optional()?;
    Ok(template.map(|template| {
        template.map_or(FormChoice::Complete, |id| {
            FormChoice::Template(FormTemplateId(id))
        })
    }))
}

/// Refuses a change that found no row of the version read.
fn one(changed: rusqlite::Result<usize>) -> Outcome<()> {
    match changed.map_err(StoreError::from)? {
        0 => Err(refused(FormTemplateRefusal::Stale)),
        _ => Ok(()),
    }
}

/// `template` as it is kept, when no other one but `own` has its name.
fn checked(
    connection: &Connection,
    template: &FormTemplate,
    own: Option<FormTemplateId>,
) -> Outcome<FormTemplate> {
    let template = template
        .clone()
        .checked()
        .map_err(|problem| refused(problem.into()))?;
    // Compared here: SQLite's `lower` leaves accented letters as they are.
    let name = template.name.to_lowercase();
    let taken = connection
        .prepare_cached("SELECT id, name FROM form_templates")
        .and_then(|mut statement| {
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<Vec<(i64, String)>, _>>()
        })
        .map_err(StoreError::from)?
        .into_iter()
        .any(|(id, other)| own != Some(FormTemplateId(id)) && other.to_lowercase() == name);
    if taken {
        return Err(refused(FormTemplateRefusal::NameTaken(template.name)));
    }
    for field in template.fields() {
        if let Some(ValueSource::List(list)) = field.source
            && !crate::value_lists::is_there(connection, list)?
        {
            return Err(refused(FormTemplateRefusal::StaleList));
        }
    }
    Ok(template)
}

fn add(connection: &Connection, template: &FormTemplate) -> Outcome<FormTemplateId> {
    let template = checked(connection, template, None)?;
    let (kept, last): (i64, i64) = connection
        .query_row(
            "SELECT count(*), coalesce(max(position), 0) FROM form_templates",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(StoreError::from)?;
    if usize::try_from(kept).unwrap_or(usize::MAX) >= MAX_TEMPLATES {
        return Err(refused(FormTemplateRefusal::Full));
    }
    connection
        .execute(
            "INSERT INTO form_templates (position, name, description) VALUES (?1, ?2, ?3)",
            params![last + 1, template.name, template.description],
        )
        .map_err(StoreError::from)?;
    let id = FormTemplateId(connection.last_insert_rowid());
    write(connection, id, &template)?;
    Ok(id)
}

/// Writes what `template` has, over what `id` had.
fn write(
    connection: &Connection,
    id: FormTemplateId,
    template: &FormTemplate,
) -> Result<(), StoreError> {
    // The fields go with their sections.
    connection.execute(
        "DELETE FROM form_template_sections WHERE template_id = ?1",
        [id.0],
    )?;
    connection.execute(
        "DELETE FROM form_template_uses WHERE template_id = ?1",
        [id.0],
    )?;
    for kind in &template.uses {
        let (kind, code) = match kind {
            TemplateUse::Class(name) => (1, name),
            TemplateUse::Content(code) => (2, code),
            TemplateUse::Issuance(code) => (3, code),
        };
        connection.execute(
            "INSERT INTO form_template_uses (template_id, kind, code) VALUES (?1, ?2, ?3)",
            params![id.0, kind, code],
        )?;
    }
    for (section, place) in template.sections.iter().zip(1_i64..) {
        connection.execute(
            "INSERT INTO form_template_sections (template_id, position, name, is_folded)
             VALUES (?1, ?2, ?3, ?4)",
            params![id.0, place, section.name, section.folded],
        )?;
        for (field, position) in section.fields.iter().zip(1_i64..) {
            connection.execute(
                "INSERT INTO form_template_fields (template_id, section, position, entity,
                     property, demand, is_single, label, help, starting, source, list_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id.0,
                    place,
                    position,
                    kind_number(field.field.entity()),
                    field.field.property(),
                    field.demand.code(),
                    field.single,
                    field.label,
                    field.help,
                    starting_code(field.starting.as_ref()),
                    source_code(field.source.as_ref()),
                    list_of(field.source.as_ref()),
                ],
            )?;
        }
    }
    Ok(())
}

/// The columns of migration 510: the starting value of a field, and whether a rule is for
/// every record, as those before the templates were.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "form_template_fields",
        &[(
            "starting",
            "ALTER TABLE form_template_fields ADD COLUMN starting TEXT CHECK (starting <> '')",
        )],
    )?;
    crate::circulation_columns::add_missing_to(
        connection,
        "quality_rules",
        &[(
            "for_all",
            "ALTER TABLE quality_rules ADD COLUMN for_all INTEGER NOT NULL DEFAULT 1
                 CHECK (for_all IN (0, 1))",
        )],
    )
}

/// The columns of migration 517: where the value of a field comes from.
pub(crate) fn add_source_columns(connection: &Connection) -> rusqlite::Result<()> {
    crate::circulation_columns::add_missing_to(
        connection,
        "form_template_fields",
        &[
            (
                "source",
                "ALTER TABLE form_template_fields ADD COLUMN source TEXT CHECK (source <> '')",
            ),
            (
                "list_id",
                "ALTER TABLE form_template_fields ADD COLUMN list_id INTEGER
                     REFERENCES value_lists (id)",
            ),
        ],
    )
}

/// How a source that is no list is kept: `official`, or the numbers of the kinds of
/// authority after `kinds:`.
fn source_code(source: Option<&ValueSource>) -> Option<String> {
    match source? {
        ValueSource::Official => Some("official".to_owned()),
        ValueSource::List(_) => None,
        ValueSource::Authorities(kinds) => {
            let codes: Vec<_> = kinds.iter().map(|kind| kind.code().to_string()).collect();
            Some(format!("kinds:{}", codes.join(",")))
        }
    }
}

const fn list_of(source: Option<&ValueSource>) -> Option<i64> {
    match source {
        Some(ValueSource::List(id)) => Some(id.0),
        _ => None,
    }
}

/// The source kept; none for one this build does not know, which limits nothing.
fn source_of(code: Option<&str>, list: Option<i64>) -> Option<ValueSource> {
    if let Some(id) = list {
        return Some(ValueSource::List(ValueListId(id)));
    }
    let code = code?;
    if code == "official" {
        return Some(ValueSource::Official);
    }
    let kinds = code.strip_prefix("kinds:")?.split(',');
    let kinds: Option<Vec<_>> = kinds
        .map(|code| code.parse().ok().and_then(SubjectKind::from_code))
        .collect();
    kinds.map(ValueSource::Authorities)
}

/// How a starting value is kept: a text after `=`, which no code begins with.
fn starting_code(starting: Option<&StartingValue>) -> Option<String> {
    starting.map(|starting| match starting {
        StartingValue::Text(text) => format!("={text}"),
        StartingValue::Year => "year".to_owned(),
        StartingValue::Today => "today".to_owned(),
    })
}

fn starting_of(code: String) -> StartingValue {
    match code.as_str() {
        "year" => StartingValue::Year,
        "today" => StartingValue::Today,
        _ => StartingValue::Text(code.strip_prefix('=').map(str::to_owned).unwrap_or(code)),
    }
}

/// Trades the places of `id` and the one above or below it. The first stays the first, and
/// the last stays the last.
fn trade_places(connection: &Connection, id: FormTemplateId, up: bool) -> Outcome<()> {
    let place: Option<i64> = connection
        .query_row(
            "SELECT position FROM form_templates WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(place) = place else {
        return Err(refused(FormTemplateRefusal::Stale));
    };
    let sql = if up {
        "SELECT id, position FROM form_templates WHERE position < ?1
         ORDER BY position DESC LIMIT 1"
    } else {
        "SELECT id, position FROM form_templates WHERE position > ?1
         ORDER BY position LIMIT 1"
    };
    let other: Option<(i64, i64)> = connection
        .query_row(sql, [place], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .map_err(StoreError::from)?;
    if let Some((other, theirs)) = other {
        for (id, position) in [(id.0, theirs), (other, place)] {
            connection
                .execute(
                    "UPDATE form_templates SET position = ?2 WHERE id = ?1",
                    params![id, position],
                )
                .map_err(StoreError::from)?;
        }
    }
    Ok(())
}

/// Every template, in the library's order.
fn read(connection: &Connection) -> Result<Vec<KeptTemplate>, StoreError> {
    let mut templates = connection
        .prepare_cached(
            "SELECT id, name, description, is_on, row_version FROM form_templates
             ORDER BY position",
        )?
        .query_map([], |row| {
            Ok(KeptTemplate {
                id: FormTemplateId(row.get(0)?),
                template: FormTemplate {
                    name: row.get(1)?,
                    description: row.get(2)?,
                    uses: Vec::new(),
                    sections: Vec::new(),
                },
                on: row.get(3)?,
                row_version: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for kept in &mut templates {
        kept.template.uses = uses(connection, kept.id)?;
        kept.template.sections = sections(connection, kept.id)?;
    }
    Ok(templates)
}

fn uses(connection: &Connection, id: FormTemplateId) -> Result<Vec<TemplateUse>, StoreError> {
    let uses = connection
        .prepare_cached(
            "SELECT kind, code FROM form_template_uses WHERE template_id = ?1 ORDER BY kind, code",
        )?
        .query_map([id.0], |row| {
            let code = row.get(1)?;
            Ok(match row.get(0)? {
                1_i64 => TemplateUse::Class(code),
                2 => TemplateUse::Content(code),
                _ => TemplateUse::Issuance(code),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(uses)
}

fn sections(
    connection: &Connection,
    id: FormTemplateId,
) -> Result<Vec<TemplateSection>, StoreError> {
    let mut sections = connection
        .prepare_cached(
            "SELECT position, name, is_folded FROM form_template_sections
             WHERE template_id = ?1 ORDER BY position",
        )?
        .query_map([id.0], |row| {
            let section = TemplateSection {
                name: row.get(1)?,
                folded: row.get(2)?,
                fields: Vec::new(),
            };
            Ok((row.get::<_, i64>(0)?, section))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut fields = connection.prepare_cached(
        "SELECT entity, property, demand, is_single, label, help, starting, source, list_id
         FROM form_template_fields
         WHERE template_id = ?1 AND section = ?2 ORDER BY position",
    )?;
    for (place, section) in &mut sections {
        let mut rows = fields.query(params![id.0, *place])?;
        while let Some(row) = rows.next()? {
            let property: String = row.get(1)?;
            let demand: String = row.get(2)?;
            section.fields.push(TemplateField {
                field: FieldName::new(kind_of(row.get(0)?)?, &property)
                    .map_err(|unknown| StoreError::Sqlite(unknown.to_string()))?,
                demand: Demand::from_code(&demand).unwrap_or_default(),
                single: row.get(3)?,
                label: row.get(4)?,
                help: row.get(5)?,
                starting: row.get::<_, Option<String>>(6)?.map(starting_of),
                source: source_of(row.get::<_, Option<String>>(7)?.as_deref(), row.get(8)?),
            });
        }
    }
    Ok(sections.into_iter().map(|(_, section)| section).collect())
}

/// How a value of an entity is found: its row's name in the query, its number in
/// `statements` and the row of `statements` its values are under.
const fn row_of(entity: EntityKind) -> (&'static str, i64) {
    match entity {
        EntityKind::Work => ("w.id", 2),
        EntityKind::Item => ("t.id", 4),
        EntityKind::Hub | EntityKind::Instance => ("i.id", 3),
    }
}

/// The condition that `entity` has a value in a field of its own place among `fields`, or a
/// statement of one of the properties that the JSON list in parameter `names` has.
fn has_value(entity: EntityKind, fields: &[FieldName], names: usize) -> String {
    let (row, number) = row_of(entity);
    let mut conditions: Vec<String> = fields
        .iter()
        .filter_map(|field| own_place(entity, field.property()))
        .map(str::to_owned)
        .collect();
    conditions.push(format!(
        "EXISTS (SELECT 1 FROM statements s
                 WHERE s.subject_kind = {number} AND s.subject_id = {row}
                     AND s.parent IS NULL AND trim(coalesce(s.literal, 'value')) <> ''
                     AND s.property IN (SELECT n.id FROM ontology_names n
                                        JOIN json_each(?{names}) j ON j.value = n.name))"
    ));
    format!("({})", conditions.join(" OR "))
}

/// `condition` over a record: of any of its copies, for one about an Item.
fn of_record(entity: EntityKind, condition: &str) -> String {
    if entity == EntityKind::Item {
        format!("EXISTS (SELECT 1 FROM items t WHERE t.instance_id = i.id AND {condition})")
    } else {
        condition.to_owned()
    }
}

/// What no copy is without: its branch, its status and its circulation type.
fn always_there(field: FieldName) -> bool {
    field.is_fixed()
        || (field.entity() == EntityKind::Item
            && matches!(
                field.property(),
                "heldBy" | "status" | "usageAndAccessPolicy"
            ))
}

/// What `template` would find in the records of its kinds (item 14). Every text of the
/// query is this program's own; what the library chose goes in as parameters.
fn effect(connection: &Connection, template: &FormTemplate) -> Result<TemplateEffect, StoreError> {
    if template.uses.is_empty() {
        return Ok(TemplateEffect::default());
    }
    let uses_as_json =
        |pick: &dyn Fn(&TemplateUse) -> Option<&String>| -> Result<String, StoreError> {
            let codes: Vec<_> = template.uses.iter().filter_map(pick).collect();
            Ok(serde_json::to_string(&codes)?)
        };
    let mut values = vec![
        uses_as_json(&|kind| match kind {
            TemplateUse::Class(name) => Some(name),
            _ => None,
        })?,
        uses_as_json(&|kind| match kind {
            TemplateUse::Content(code) => Some(code),
            _ => None,
        })?,
        uses_as_json(&|kind| match kind {
            TemplateUse::Issuance(code) => Some(code),
            _ => None,
        })?,
    ];
    let mut list = |fields: &[FieldName]| -> Result<usize, StoreError> {
        // A part of the publication is no name of the ontology: it has its own place only.
        let names: Vec<_> = fields.iter().map(|field| field.property()).collect();
        values.push(serde_json::to_string(&names)?);
        Ok(values.len())
    };
    let (mut hidden, mut missing) = (Vec::new(), Vec::new());
    for entity in ENTITIES {
        let shown = |field: &FieldName| template.fields().any(|kept| kept.field == *field);
        let fields: Vec<_> = offered(entity)
            .into_iter()
            .filter(|field| !shown(field) && !always_there(*field))
            .collect();
        hidden.push(of_record(
            entity,
            &has_value(entity, &fields, list(&fields)?),
        ));
        for required in template
            .fields()
            .filter(|kept| kept.demand == Demand::Required && !always_there(kept.field))
            .filter(|kept| kept.field.entity() == entity)
        {
            let field = [required.field];
            let filled = has_value(entity, &field, list(&field)?);
            missing.push(of_record(entity, &format!("NOT {filled}")));
        }
    }
    if missing.is_empty() {
        missing.push("0".to_owned());
    }
    let sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE hides), count(*) FILTER (WHERE misses) FROM (
             SELECT ({}) AS hides, ({}) AS misses
             FROM instances i JOIN works w ON w.id = i.work_id
             WHERE NOT EXISTS (SELECT 1 FROM interlibrary_arrivals a WHERE a.instance_id = i.id)
                 AND (EXISTS (SELECT 1 FROM entity_classes c JOIN ontology_names n ON n.id = c.class
                              JOIN json_each(?1) j ON j.value = n.name
                              WHERE c.subject_kind = 2 AND c.subject_id = w.id)
                      OR {} OR {}))",
        hidden.join(" OR "),
        missing.join(" OR "),
        coded(EntityKind::Work, "content", "contentTypes", 2),
        coded(EntityKind::Instance, "issuance", "issuance", 3),
    );
    Ok(
        connection.query_row(&sql, rusqlite::params_from_iter(values), |row| {
            Ok(TemplateEffect {
                records: counted(row.get(0)?),
                with_hidden: counted(row.get(1)?),
                missing: counted(row.get(2)?),
            })
        })?,
    )
}

/// The condition that `property` of `entity` is one of the codes of `scheme` that the JSON
/// list in parameter `codes` has.
fn coded(entity: EntityKind, property: &str, scheme: &str, codes: usize) -> String {
    let (row, number) = row_of(entity);
    format!(
        "EXISTS (SELECT 1 FROM statements s JOIN lc_concepts k ON k.id = s.concept
                 JOIN json_each(?{codes}) j ON j.value = k.code
                 WHERE s.subject_kind = {number} AND s.subject_id = {row} AND s.parent IS NULL
                     AND k.scheme = '{scheme}'
                     AND s.property = (SELECT id FROM ontology_names WHERE name = '{property}'))"
    )
}

impl FormTemplates for ElzevirStore {
    fn form_templates(&self) -> Result<Vec<KeptTemplate>, FormTemplateError> {
        self.readers()
            .read(read)
            .map_err(|error| FormTemplateError::Unavailable(error.to_string()))
    }

    fn value_lists(&self) -> Result<Vec<KeptList>, FormTemplateError> {
        self.readers()
            .read(crate::value_lists::read)
            .map_err(|error| FormTemplateError::Unavailable(error.to_string()))
    }

    fn form_choice(&self, instance: InstanceId) -> Result<Option<FormChoice>, FormTemplateError> {
        self.readers()
            .read(|connection| chosen(connection, instance))
            .map_err(|error| FormTemplateError::Unavailable(error.to_string()))
    }

    fn template_effect(
        &self,
        template: &FormTemplate,
    ) -> Result<TemplateEffect, FormTemplateError> {
        self.readers()
            .read(|connection| effect(connection, template))
            .map_err(|error| FormTemplateError::Unavailable(error.to_string()))
    }

    fn change_form_templates(
        &self,
        actor: StaffId,
        command: FormTemplateCommand,
    ) -> Result<Option<FormTemplateId>, FormTemplateError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::FormTemplates(command))
            .map_err(|error| match error {
                SubmitError::Busy => FormTemplateError::Busy,
                SubmitError::Closed => FormTemplateError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(WriteOutput::FormTemplates(id)) => Ok(id),
            Ok(other) => Err(FormTemplateError::Unavailable(format!(
                "unexpected answer of the writer: {other:?}"
            ))),
            Err(CommandFailed::Rejected(WriteRefusal::FormTemplates(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(FormTemplateError::Denied)
            }
            Err(failure) => Err(FormTemplateError::Unavailable(failure.to_string())),
        }
    }
}
