// SPDX-License-Identifier: GPL-3.0-or-later
//! What the migrations compute from the records already stored, where SQL alone cannot: keys,
//! notes, and the statements that the source records hold.

use elzevir_app::description::concept;
use elzevir_app::listing::sort_key;
use elzevir_app::marc_mapping::{
    source_admin, source_audience, source_contributions, source_description, source_extent,
    source_leader_conventions, source_notes, source_opac_hidden, source_physical,
    source_publication, source_subjects,
};
use elzevir_app::matching::{identifier_key, koha_biblionumber_key};
use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::catalog::SubjectKind;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{
    insert_contribution_identifiers, insert_notes, insert_subject_identifiers, set_name_parts,
    subject_id,
};
use crate::statements::{read_description, store_description};
use crate::{CommandFailed, StoreError};

/// Hides from the OPAC every stored Instance whose source record hides it.
pub(super) fn backfill_opac_hidden(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection.prepare(
        "SELECT i.id, s.record FROM instances i JOIN source_records s ON s.instance_id = i.id",
    )?;
    let mut rows = rows.query([])?;
    let mut hide = connection.prepare("UPDATE instances SET opac_hidden = 1 WHERE id = ?1")?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        if source_opac_hidden(&source) {
            hide.execute(params![id])?;
        }
    }
    Ok(())
}

/// Computes the match keys of every record already stored when `match_keys` is created.
pub(super) fn backfill_match_keys(connection: &Connection) -> Result<(), StoreError> {
    let mut insert = connection
        .prepare("INSERT OR IGNORE INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)")?;
    let mut identifiers =
        connection.prepare("SELECT instance_id, kind, value FROM instance_identifiers")?;
    let mut rows = identifiers.query([])?;
    while let Some(row) = rows.next()? {
        let kind: u8 = row.get(1)?;
        let value: String = row.get(2)?;
        let key = IdentifierKind::from_code(kind).and_then(|kind| identifier_key(kind, &value));
        if let Some(key) = key {
            insert.execute(params![key.rule.code(), key.key, row.get::<_, i64>(0)?])?;
        }
    }
    let mut sources = connection.prepare("SELECT instance_id, record FROM source_records")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let record: Vec<u8> = row.get(1)?;
        if let Some(key) = koha_biblionumber_key(&record) {
            insert.execute(params![key.rule.code(), key.key, row.get::<_, i64>(0)?])?;
        }
    }
    Ok(())
}

/// Reads the notes of every record already stored when `instance_notes` is created. Without
/// them, the export would see the notes of the original as removed and drop them.
pub(super) fn backfill_notes(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare("SELECT instance_id, record FROM source_records")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let record: Vec<u8> = row.get(1)?;
        insert_notes(connection, row.get(0)?, &source_notes(&record))?;
    }
    Ok(())
}

/// Reads the target audience of every Work already stored when `works.audience` is
/// added, from the source record of its first Instance, for the same reason as the notes.
pub(super) fn backfill_audience(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT instances.work_id, source_records.record FROM source_records
         JOIN instances ON instances.id = source_records.instance_id
         ORDER BY instances.id",
    )?;
    let mut update =
        connection.prepare("UPDATE works SET audience = ?2 WHERE id = ?1 AND audience IS NULL")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let record: Vec<u8> = row.get(1)?;
        if let Some(audience) = source_audience(&record) {
            update.execute(params![row.get::<_, i64>(0)?, audience])?;
        }
    }
    Ok(())
}

/// After a rebuild with foreign keys off, every reference must still hold.
pub(super) fn check_foreign_keys(connection: &Connection, version: i64) -> Result<(), StoreError> {
    let broken: i64 =
        connection.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if broken > 0 {
        return Err(StoreError::Sqlite(format!(
            "{broken} rows reference missing rows after migration {version}"
        )));
    }
    Ok(())
}

/// No version of Elzevir wrote `extra`, so a value in it came from outside: the migration
/// stops rather than lose it.
pub(super) fn check_extra_is_empty(connection: &Connection) -> Result<(), StoreError> {
    for table in ["hubs", "works", "instances", "items"] {
        // Table names come from the constant list above, never from data.
        let filled: i64 = connection.query_row(
            &format!("SELECT count(*) FROM {table} WHERE extra <> '{{}}'"),
            [],
            |row| row.get(0),
        )?;
        if filled > 0 {
            return Err(StoreError::Sqlite(format!(
                "{filled} rows of {table} hold data in `extra`; move it to statements first"
            )));
        }
    }
    Ok(())
}

/// Describes every Work and Instance already stored (bibframe-completo.md, item 31): from
/// the source record as the import now reads it, or else from the category of material.
pub(super) fn backfill_descriptions(connection: &Connection) -> Result<(), StoreError> {
    let mut works = connection.prepare(
        "SELECT w.id, w.material_type, i.id, i.material_type, s.record
         FROM works w
         LEFT JOIN instances i ON i.work_id = w.id
         LEFT JOIN source_records s ON s.instance_id = i.id
         ORDER BY w.id, s.record IS NULL, i.id",
    )?;
    let mut rows = works.query([])?;
    let mut described_work = None;
    while let Some(row) = rows.next()? {
        let work: i64 = row.get(0)?;
        let instance: Option<i64> = row.get(2)?;
        let source: Option<Vec<u8>> = row.get(4)?;
        let from_source = source.as_deref().and_then(source_description);
        let (work_description, instance_description) = match from_source {
            Some(both) => both,
            None => legacy_description(row.get(1)?, row.get(3)?)?,
        };
        // The first row of a Work is the one with a source record, when it has one.
        if described_work != Some(work) {
            described_work = Some(work);
            describe(connection, EntityKind::Work, work, &work_description)?;
        }
        if let Some(instance) = instance {
            describe(
                connection,
                EntityKind::Instance,
                instance,
                &instance_description,
            )?;
        }
    }
    Ok(())
}

/// Gives every stored record all the places and publishers of its source record. A value
/// changed since the import (not the first `$a` or `$b` any more) is left as it is.
pub(super) fn backfill_publication(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection.prepare(
        "SELECT i.id, s.record FROM instances i JOIN source_records s ON s.instance_id = i.id",
    )?;
    let mut rows = rows.query([])?;
    let mut place =
        connection.prepare("UPDATE instances SET place = ?2 WHERE id = ?1 AND place IS ?3")?;
    let mut publisher = connection
        .prepare("UPDATE instances SET publisher = ?2 WHERE id = ?1 AND publisher IS ?3")?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let Some([(old_place, new_place), (old_publisher, new_publisher)]) =
            source_publication(&source)
        else {
            continue;
        };
        place.execute(params![id, new_place, old_place])?;
        publisher.execute(params![id, new_publisher, old_publisher])?;
    }
    Ok(())
}

/// Moves the physical details, dimensions and accompanying material of every stored record
/// out of the extent into statements. An extent edited since the import is left as the
/// cataloguer wrote it, and its record gets no statements that would repeat it.
pub(super) fn backfill_physical(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection.prepare(
        "SELECT i.id, s.record FROM instances i JOIN source_records s ON s.instance_id = i.id",
    )?;
    let mut rows = rows.query([])?;
    let mut extent =
        connection.prepare("UPDATE instances SET extent = ?2 WHERE id = ?1 AND extent IS ?3")?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let Some((old, new)) = source_extent(&source) else {
            continue;
        };
        let unedited = old == new || extent.execute(params![id, new, old])? == 1;
        if unedited && let Some((_, of_instance)) = source_physical(&source) {
            add_missing(connection, EntityKind::Instance, id, of_instance)?;
        }
    }
    Ok(())
}

/// Gives every stored agent without name parts the parts the source records of its Works
/// give it, for the same kind and heading.
pub(super) fn backfill_name_parts(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare("SELECT record FROM source_records")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let source: Vec<u8> = row.get(0)?;
        for contribution in source_contributions(&source).unwrap_or_default() {
            set_name_parts(connection, &contribution)?;
        }
    }
    Ok(())
}

/// Gives every stored contribution the identifiers and the relator term its source record
/// writes, where the Work still has the contribution as the record gives it.
pub(super) fn backfill_agent_identifiers(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT i.work_id, s.record FROM instances i
         JOIN source_records s ON s.instance_id = i.id
         WHERE i.id = (SELECT min(id) FROM instances WHERE work_id = i.work_id
                       AND id IN (SELECT instance_id FROM source_records))",
    )?;
    let mut same = connection.prepare(
        "SELECT count(*) FROM contributions c JOIN agents a ON a.id = c.agent_id
         WHERE c.work_id = ?1 AND c.position = ?2 AND a.kind = ?3 AND a.heading = ?4",
    )?;
    let mut term = connection
        .prepare("UPDATE contributions SET role_term = ?3 WHERE work_id = ?1 AND position = ?2")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let work: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let contributions = source_contributions(&source).unwrap_or_default();
        for (contribution, position) in contributions.iter().zip(0_i64..) {
            let kept: i64 = same.query_row(
                params![
                    work,
                    position,
                    contribution.kind.code(),
                    contribution.heading
                ],
                |row| row.get(0),
            )?;
            if kept == 0 {
                continue;
            }
            insert_contribution_identifiers(connection, work, position, contribution)?;
            if let Some(role_term) = &contribution.role_term {
                term.execute(params![work, position, role_term])?;
            }
        }
    }
    Ok(())
}

/// Gives the subjects of every stored Work what the source record of its first Instance
/// says of them: the kind of agent a name heading is, the parts of the name and the links.
/// A subject is changed only where the Work still has it at the place and with the heading
/// the record gives it, and with its kind or, for a name stored before the kinds were told
/// apart, as a person.
pub(super) fn backfill_subject_agents(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT i.work_id, s.record FROM instances i
         JOIN source_records s ON s.instance_id = i.id
         WHERE i.id = (SELECT min(id) FROM instances WHERE work_id = i.work_id
                       AND id IN (SELECT instance_id FROM source_records))",
    )?;
    let mut stored = connection.prepare(
        "SELECT s.kind, s.thesaurus FROM work_subjects ws JOIN subjects s ON s.id = ws.subject_id
         WHERE ws.work_id = ?1 AND ws.position = ?2 AND s.heading = ?3",
    )?;
    let mut repoint = connection
        .prepare("UPDATE work_subjects SET subject_id = ?3 WHERE work_id = ?1 AND position = ?2")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let work: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let subjects = source_subjects(&source).unwrap_or_default();
        for (subject, position) in subjects.iter().zip(0_i64..) {
            let present: Option<(u8, Option<i64>)> = stored
                .query_row(params![work, position, subject.heading], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?;
            let Some((kind, thesaurus)) = present else {
                continue;
            };
            let person = SubjectKind::Person.code();
            if kind != subject.kind.code() && !(kind == person && subject.kind.agent().is_some()) {
                continue;
            }
            let id = subject_id(connection, subject, thesaurus)?;
            repoint.execute(params![work, position, id])?;
            insert_subject_identifiers(connection, work, position, subject)?;
        }
    }
    Ok(())
}

/// A subject of a Work as stored: position, kind, heading, thesaurus id and its code.
pub(super) type StoredSubject = (i64, u8, String, Option<i64>, Option<String>);

/// Gives the subjects of every stored Work what their subdivisions name, from the source
/// record of its first Instance. A subject is changed only where the Work still has it as
/// the source record gives it (kind, heading and thesaurus), so an edited one stays as is.
pub(super) fn backfill_subdivisions(connection: &Connection) -> Result<(), StoreError> {
    let mut sources = connection.prepare(
        "SELECT i.work_id, s.record FROM instances i
         JOIN source_records s ON s.instance_id = i.id
         WHERE i.id = (SELECT min(id) FROM instances WHERE work_id = i.work_id
                       AND id IN (SELECT instance_id FROM source_records))",
    )?;
    let mut current = connection.prepare(
        "SELECT ws.position, s.kind, s.heading, s.thesaurus, t.code FROM work_subjects ws
         JOIN subjects s ON s.id = ws.subject_id
         LEFT JOIN terms t ON t.id = s.thesaurus
         WHERE ws.work_id = ?1 AND s.subdivisions = '' ORDER BY ws.position",
    )?;
    let mut repoint = connection
        .prepare("UPDATE work_subjects SET subject_id = ?3 WHERE work_id = ?1 AND position = ?2")?;
    let mut rows = sources.query([])?;
    while let Some(row) = rows.next()? {
        let work: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let Some(subjects) = source_subjects(&source) else {
            continue;
        };
        let mut present: Vec<StoredSubject> = current
            .query_map(params![work], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        for subject in subjects.iter().filter(|s| !s.subdivisions.is_empty()) {
            let found = present.iter().position(|(_, kind, heading, _, thesaurus)| {
                *kind == subject.kind.code()
                    && *heading == subject.heading
                    && *thesaurus == subject.thesaurus
            });
            let Some(found) = found else {
                continue;
            };
            let (position, _, _, thesaurus, _) = present.remove(found);
            let id = subject_id(connection, subject, thesaurus)?;
            repoint.execute(params![work, position, id])?;
        }
    }
    Ok(())
}

/// The statements of the Work and of the Instance that a stored source record gives.
pub(super) type FromSource = fn(&[u8]) -> Option<(Vec<Statement>, Vec<Statement>)>;

/// Adds to every stored record the statements `read` finds in its source record that its
/// Work and its Instance do not have yet. A Work takes them from its first Instance with a
/// source.
pub(super) fn backfill_from_source(
    connection: &Connection,
    read: FromSource,
) -> Result<(), StoreError> {
    let mut rows = connection.prepare(
        "SELECT i.work_id, i.id, s.record FROM instances i
         JOIN source_records s ON s.instance_id = i.id ORDER BY i.work_id, i.id",
    )?;
    let mut rows = rows.query([])?;
    let mut done_work = None;
    while let Some(row) = rows.next()? {
        let work: i64 = row.get(0)?;
        let instance: i64 = row.get(1)?;
        let source: Vec<u8> = row.get(2)?;
        let Some((of_work, of_instance)) = read(&source) else {
            continue;
        };
        if done_work != Some(work) {
            done_work = Some(work);
            add_missing(connection, EntityKind::Work, work, of_work)?;
        }
        add_missing(connection, EntityKind::Instance, instance, of_instance)?;
    }
    Ok(())
}

/// Gives every Instance with a stored source record the description conventions its
/// Leader/18 names: in its administrative metadata, after the status, or as the
/// administrative metadata the source record gives when the Instance has none.
pub(super) fn backfill_leader_conventions(connection: &Connection) -> Result<(), StoreError> {
    let mut rows = connection.prepare(
        "SELECT i.id, s.record FROM instances i JOIN source_records s ON s.instance_id = i.id",
    )?;
    let mut rows = rows.query([])?;
    while let Some(row) = rows.next()? {
        let instance: i64 = row.get(0)?;
        let source: Vec<u8> = row.get(1)?;
        let Some(conventions) = source_leader_conventions(&source) else {
            continue;
        };
        let subject = EntityRef {
            entity: EntityKind::Instance,
            id: instance,
        };
        let mut description = read_description(connection, subject)?;
        let admin = description
            .statements
            .iter_mut()
            .find_map(|s| match &mut s.value {
                Value::Resource(admin) if s.property == "adminMetadata" => Some(admin),
                _ => None,
            });
        match admin {
            Some(admin) if admin.statements.contains(&conventions) => continue,
            Some(admin) => {
                let after_status = usize::from(
                    admin
                        .statements
                        .first()
                        .is_some_and(|s| s.property == "status"),
                );
                admin.statements.insert(after_status, conventions);
            }
            None => match source_admin(&source) {
                Some((_, admin)) if !admin.is_empty() => description.statements.extend(admin),
                _ => continue,
            },
        }
        describe(connection, EntityKind::Instance, instance, &description)?;
    }
    Ok(())
}

pub(super) fn add_missing(
    connection: &Connection,
    entity: EntityKind,
    id: i64,
    statements: Vec<Statement>,
) -> Result<(), StoreError> {
    let subject = EntityRef { entity, id };
    let mut description = read_description(connection, subject)?;
    let before = description.statements.len();
    for statement in statements {
        if !description.statements.contains(&statement) {
            description.statements.push(statement);
        }
    }
    if description.statements.len() == before {
        return Ok(());
    }
    describe(connection, entity, id, &description)
}

/// What a stored category of material (the codes of migration 4) stood for, as migration
/// 12 described records without a source record (bibframe-completo.md, item 10l). Rows
/// written before categories existed read as books; only a digital Instance under a Work
/// of another category is `Electronic`.
pub(super) fn legacy_description(
    work: Option<u8>,
    instance: Option<u8>,
) -> Result<(Description, Description), StoreError> {
    let work = work.unwrap_or(1);
    let (classes, content): (&[&str], Option<&str>) = match work {
        1 => (&["Text", "Monograph"], Some("txt")),
        2 => (&["Text", "Serial"], Some("txt")),
        3 => (&["Cartography"], Some("cri")),
        4 => (&["NotatedMusic"], Some("ntm")),
        // The category did not tell spoken word from music.
        5 => (&["Audio"], None),
        6 => (&["MovingImage"], Some("tdi")),
        7 => (&["Multimedia"], Some("cop")),
        8 => (&["StillImage"], Some("sti")),
        9 => (&["MixedMaterial"], None),
        code => {
            return Err(StoreError::Sqlite(format!(
                "material type code {code} is unknown"
            )));
        }
    };
    let work_description = Description {
        classes: classes.iter().map(|class| (*class).to_owned()).collect(),
        statements: content
            .map(|code| concept("content", "contentTypes", code))
            .into_iter()
            .collect(),
    };
    let instance_description = Description {
        classes: if instance == Some(7) {
            vec!["Electronic".to_owned()]
        } else {
            Vec::new()
        },
        statements: Vec::new(),
    };
    Ok((work_description, instance_description))
}

pub(crate) fn describe(
    connection: &Connection,
    entity: EntityKind,
    id: i64,
    description: &Description,
) -> Result<(), StoreError> {
    store_description(connection, EntityRef { entity, id }, description).map_err(|failed| {
        match failed {
            CommandFailed::Storage(error) => error,
            other => StoreError::Sqlite(format!("{entity:?} {id} cannot be described: {other}")),
        }
    })
}

/// Computes the listing key of every Work and Hub already stored.
pub(super) fn backfill_sort_keys(connection: &Connection) -> Result<(), StoreError> {
    for (select, update) in [
        (
            "SELECT id, title FROM works",
            "UPDATE works SET sort_key = ?2 WHERE id = ?1",
        ),
        (
            "SELECT id, title FROM hubs",
            "UPDATE hubs SET sort_key = ?2 WHERE id = ?1",
        ),
    ] {
        let mut rows_statement = connection.prepare(select)?;
        let mut update = connection.prepare(update)?;
        let mut rows = rows_statement.query([])?;
        while let Some(row) = rows.next()? {
            let title: String = row.get(1)?;
            update.execute(params![row.get::<_, i64>(0)?, sort_key(&title)])?;
        }
    }
    Ok(())
}
