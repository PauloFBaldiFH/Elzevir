// SPDX-License-Identifier: GPL-3.0-or-later
//! The same name on the other side of an authority (docs/specs/catalog/authorities.md, item
//! 46a). A person who wrote books and is the subject of others is one name for whoever
//! searches, but, without an authority record that joins them, an agent and a subject here.
//! So a correction finds the other side and changes it too, when the cataloger asks.
//!
//! In Koha one authority serves `100`, `700` and `600`, so the correction reaches all of them.

use std::collections::BTreeSet;

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use rusqlite::{Connection, OptionalExtension, params};

use crate::authorities::{AGENTS, SUBJECTS, rename, renamed};
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// What stands between a heading and its subdivisions.
const SUBDIVISION: &str = " -- ";

/// `?1` a kind of subject, `?2` a name: the subjects of the name, alone and with
/// subdivisions, but for those a record joins to an agent, which are of that agent. The
/// subjects that begin with the name are those between it with ` -- ` and with ` --!`, the
/// sign after the space.
const NAMED_SUBJECTS: &str = "SELECT id, heading FROM subjects s
     WHERE kind = ?1 AND uncontrolled = 0
       AND (heading = ?2 OR (heading >= ?2 || ' -- ' AND heading < ?2 || ' --!'))
       AND NOT EXISTS (SELECT 1 FROM authority_nodes n
                       WHERE n.subject_id = s.id AND n.agent_id IS NOT NULL)
     ORDER BY id";

/// `?1` a kind of agent, `?2` a name: the agents of the name that no record joins to a
/// subject.
const NAMED_AGENTS: &str = "SELECT id, heading FROM agents a
     WHERE kind = ?1 AND heading = ?2
       AND NOT EXISTS (SELECT 1 FROM authority_nodes n
                       WHERE n.agent_id = a.id AND n.subject_id IS NOT NULL)
     ORDER BY id";

/// The kinds of a name on each side; nothing for a topic, a place and whatever else no
/// agent is.
const fn sides(kind: SubjectKind) -> Option<AgentKind> {
    match kind {
        SubjectKind::Person => Some(AgentKind::Person),
        SubjectKind::Family => Some(AgentKind::Family),
        SubjectKind::Organization => Some(AgentKind::Organization),
        SubjectKind::Meeting => Some(AgentKind::Meeting),
        _ => None,
    }
}

/// The kind of `authority` on each side, when it is a name.
fn kinds(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<(AgentKind, SubjectKind)>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => ("SELECT kind FROM agents WHERE id = ?1", id.0),
        LinkedAuthority::Subject(id) => ("SELECT kind FROM subjects WHERE id = ?1", id.0),
    };
    let code: Option<u8> = connection
        .prepare_cached(sql)?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let subject = match authority {
        LinkedAuthority::Subject(_) => code.and_then(SubjectKind::from_code),
        LinkedAuthority::Agent(_) => code.and_then(AgentKind::from_code).and_then(|agent| {
            SubjectKind::ALL
                .iter()
                .copied()
                .find(|kind| sides(*kind) == Some(agent))
        }),
    };
    Ok(subject.and_then(|subject| sides(subject).map(|agent| (agent, subject))))
}

/// The authorities of `name` other than `authority`: the subjects, and, when it is a
/// subject, the agent. Two agents of one name are two people, told apart by their
/// identifiers, so the name does not say which.
fn others(
    connection: &Connection,
    authority: LinkedAuthority,
    name: &str,
) -> rusqlite::Result<Vec<(LinkedAuthority, String)>> {
    let Some((agent, subject)) = kinds(connection, authority)? else {
        return Ok(Vec::new());
    };
    let read = |sql: &'static str, kind: u8| -> rusqlite::Result<Vec<(i64, String)>> {
        connection
            .prepare_cached(sql)?
            .query_map(params![kind, name], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    };
    let mut found: Vec<(LinkedAuthority, String)> = read(NAMED_SUBJECTS, subject.code())?
        .into_iter()
        .map(|(id, heading)| (LinkedAuthority::Subject(SubjectId(id)), heading))
        .filter(|(subject, _)| *subject != authority)
        .collect();
    if matches!(authority, LinkedAuthority::Subject(_)) {
        let mut agents = read(NAMED_AGENTS, agent.code())?;
        if let (Some((id, heading)), true) = (agents.pop(), agents.is_empty()) {
            found.push((LinkedAuthority::Agent(AgentId(id)), heading));
        }
    }
    Ok(found)
}

/// The name a heading begins with, before its subdivisions.
fn name_of(heading: &str) -> &str {
    heading
        .split_once(SUBDIVISION)
        .map_or(heading, |(name, _)| name)
}

/// How many Works have the name of `authority` on the other side, or with subdivisions.
pub(crate) fn works(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<usize> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => ("SELECT heading FROM agents WHERE id = ?1", id.0),
        LinkedAuthority::Subject(id) => ("SELECT heading FROM subjects WHERE id = ?1", id.0),
    };
    let heading: Option<String> = connection
        .prepare_cached(sql)?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let Some(heading) = heading else {
        return Ok(0);
    };
    let mut works: BTreeSet<i64> = BTreeSet::new();
    for (other, _) in others(connection, authority, name_of(&heading))? {
        let (sql, id) = match other {
            LinkedAuthority::Agent(id) => (
                "SELECT work_id FROM authority_uses WHERE agent_id = ?1",
                id.0,
            ),
            LinkedAuthority::Subject(id) => (
                "SELECT work_id FROM work_subjects WHERE subject_id = ?1",
                id.0,
            ),
        };
        let mut statement = connection.prepare_cached(sql)?;
        for work in statement.query_map([id], |row| row.get(0))? {
            works.insert(work?);
        }
    }
    Ok(works.len())
}

/// Gives the new name to the others of the old one, once `authority` went from the first
/// heading to the second. A heading that changed only in its subdivisions has the same
/// name, so nobody else changes. One of them whose new heading another authority already
/// has refuses the whole correction, as the first would: the two are to be merged.
pub(crate) fn rename_all(
    tx: &WriteTx<'_>,
    authority: LinkedAuthority,
    (old, new): (&str, &str),
    keep: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (old, new) = (name_of(old), name_of(new));
    if old == new {
        return Ok(());
    }
    for (other, heading) in others(connection, authority, old).map_err(StoreError::from)? {
        let rest = heading.strip_prefix(old).unwrap_or_default();
        let heading = format!("{new}{rest}");
        match other {
            LinkedAuthority::Agent(agent) => {
                let taken: Option<i64> = connection
                    .query_row(
                        "SELECT other.id FROM agents other JOIN agents this ON this.id = ?1
                         WHERE other.kind = this.kind AND other.heading = ?2
                           AND other.id <> this.id",
                        params![agent.0, heading],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(other) = taken {
                    return Err(refused(CatalogRefusal::AgentHeadingTaken {
                        heading,
                        other: AgentId(other),
                    }));
                }
                rename(connection, &AGENTS, agent.0, &heading, keep)?;
                connection
                    .execute(
                        "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1",
                        [agent.0],
                    )
                    .map_err(StoreError::from)?;
            }
            LinkedAuthority::Subject(subject) => {
                let taken: Option<i64> = connection
                    .query_row(
                        "SELECT other.id FROM subjects other JOIN subjects this ON this.id = ?1
                         WHERE other.kind = this.kind AND other.heading = ?2
                           AND coalesce(other.thesaurus, 0) = coalesce(this.thesaurus, 0)
                           AND other.subdivisions = this.subdivisions AND other.id <> this.id",
                        params![subject.0, heading],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(StoreError::from)?;
                if let Some(other) = taken {
                    return Err(refused(CatalogRefusal::SubjectHeadingTaken {
                        heading,
                        other: SubjectId(other),
                    }));
                }
                rename(connection, &SUBJECTS, subject.0, &heading, keep)?;
                connection
                    .execute(
                        "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1",
                        [subject.0],
                    )
                    .map_err(StoreError::from)?;
            }
        }
        crate::authority_search_terms::drop_names(connection, other)?;
        renamed(tx, other)?;
        crate::authority_relatives::heading_changed(tx, other)?;
    }
    Ok(())
}
