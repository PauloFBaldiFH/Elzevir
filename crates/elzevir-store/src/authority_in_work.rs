// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.name_in_work` (docs/specs/catalog/authorities.md, items 49 to 54).

use elzevir_app::authority_in_work::NameInWork;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use rusqlite::{Connection, OptionalExtension, params};

use crate::authority_merge::{OF_WORK, merge_contributions, merge_subjects};
use crate::authority_unlink::{changed, named_by};
use crate::catalog::refused;
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError, WriteTx};

/// The statements of one kind of authority: constants, never built from input.
struct Class {
    /// `?1` the authority: its heading and how many subdivisions it has typed.
    row: &'static str,
    /// `?1` the authority, `?2` a heading: the others like it with that heading, two at
    /// most.
    others: &'static str,
    /// `?1` the authority, `?2` a heading: a new one like it with that heading.
    create: &'static str,
    /// `?1` the Work, `?2` the authority: removes the identifiers of its links.
    forget: &'static str,
}

const AGENT: Class = Class {
    row: "SELECT heading, '' FROM agents WHERE id = ?1",
    others: "SELECT other.id FROM agents other JOIN agents this ON this.id = ?1
             WHERE other.kind = this.kind AND other.heading = ?2 AND other.id <> this.id
             LIMIT 2",
    create: concat!(
        "INSERT INTO agents (id, kind, heading) SELECT ",
        next_id!(agents),
        ", kind, ?2 FROM agents WHERE id = ?1
             RETURNING id"
    ),
    forget: "DELETE FROM contribution_identifiers WHERE work_id = ?1 AND contribution IN
             (SELECT position FROM contributions WHERE work_id = ?1 AND agent_id = ?2)",
};

const SUBJECT: Class = Class {
    row: "SELECT heading, subdivisions FROM subjects WHERE id = ?1",
    others: "SELECT other.id FROM subjects other JOIN subjects this ON this.id = ?1
             WHERE other.kind = this.kind AND other.heading = ?2 AND other.id <> this.id
               AND other.thesaurus IS this.thesaurus
               AND other.subdivisions = this.subdivisions
               AND other.uncontrolled = this.uncontrolled
             LIMIT 2",
    create: concat!(
        "INSERT INTO subjects (id, kind, heading, thesaurus, subdivisions, uncontrolled)
             SELECT ",
        next_id!(subjects),
        ", kind, ?2, thesaurus, subdivisions, uncontrolled FROM subjects WHERE id = ?1
             RETURNING id"
    ),
    forget: "DELETE FROM subject_identifiers WHERE work_id = ?1 AND subject IN
             (SELECT position FROM work_subjects WHERE work_id = ?1 AND subject_id = ?2)",
};

/// The links of the Work go, in place, to the authority with the typed name; the one it
/// named, its other Works and their Instances stay as they are.
pub(crate) fn name_in_work(
    tx: &WriteTx<'_>,
    change: &NameInWork,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let work = change.work.work;
    let (class, from, unknown) = match change.authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0, CatalogRefusal::UnknownAgent(id)),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0, CatalogRefusal::UnknownSubject(id)),
    };
    let (heading, subdivisions): (String, String) = connection
        .query_row(class.row, params![from], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
        .map_err(StoreError::from)?
        .ok_or_else(|| refused(unknown))?;
    named_by(connection, change.authority, change.work)?;
    let typed = subdivisions
        .split(',')
        .filter(|code| !code.is_empty())
        .count();
    if typed > 0 && change.heading.split(" -- ").count() != typed + 1 {
        return Err(refused(CatalogRefusal::SubdivisionsChanged(
            change.heading.clone(),
        )));
    }
    let into = match others(connection, class, from, &change.heading)?.as_slice() {
        [] if heading == change.heading => {
            return Err(refused(CatalogRefusal::SameName(heading)));
        }
        [] => {
            let subject = matches!(change.authority, LinkedAuthority::Subject(_));
            crate::cataloging_rules::check_new(tx, subject, &change.heading)?;
            connection
                .query_row(class.create, params![from, change.heading], |row| {
                    row.get(0)
                })
                .map_err(StoreError::from)?
        }
        [other] => *other,
        _ => {
            return Err(refused(CatalogRefusal::SeveralNamed(
                change.heading.clone(),
            )));
        }
    };
    connection
        .execute(class.forget, params![work.0, from])
        .map_err(StoreError::from)?;
    match change.authority {
        LinkedAuthority::Agent(_) => {
            merge_contributions(connection, &OF_WORK, work.0, from, into)?;
        }
        LinkedAuthority::Subject(_) => merge_subjects(connection, work, from, into)?,
    }
    let row_version = changed(tx, work)?;
    Ok(CatalogOutput::WorkUpdated { work, row_version })
}

fn others(
    connection: &Connection,
    class: &Class,
    from: i64,
    heading: &str,
) -> Result<Vec<i64>, StoreError> {
    let mut statement = connection.prepare_cached(class.others)?;
    let ids = statement
        .query_map(params![from, heading], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}
