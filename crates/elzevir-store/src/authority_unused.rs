// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities no Work names, and `catalog.delete_authorities`
//! (docs/specs/catalog/authority-merge.md, items 23 to 27).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{AuthorityDeletion, UnusedAuthorities, UnusedAuthority};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::authority_records_aside::{self as records_aside, Record};
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// Its name in `authority_merges` and `authority_distinct`.
    name: &'static str,
    /// The unused ones without an authority record: id, kind, heading, version, source,
    /// variants.
    unused: &'static str,
    /// `?1` the authority: its `row_version` and heading.
    row: &'static str,
    /// `?1` the authority: 1 when a Work or an Instance names it.
    in_use: &'static str,
    /// `?1` the authority: 1 when the library related it to another.
    related: &'static str,
    /// `?1` the authority; its variant forms go by `ON DELETE CASCADE`.
    delete: &'static str,
}

const AGENT: Class = Class {
    name: "agent",
    unused: "SELECT a.id, a.kind, a.heading, a.row_version, NULL,
                    (SELECT count(*) FROM agent_variants v WHERE v.agent_id = a.id)
             FROM agents a
             WHERE NOT EXISTS (SELECT 1 FROM authority_uses u WHERE u.agent_id = a.id)
               AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)
               AND NOT EXISTS (SELECT 1 FROM authority_own_relations r
                               WHERE r.source_agent = a.id OR r.target_agent = a.id)",
    row: "SELECT row_version, heading FROM agents WHERE id = ?1",
    in_use: "SELECT 1 FROM authority_uses WHERE agent_id = ?1 LIMIT 1",
    related: "SELECT 1 FROM authority_own_relations
              WHERE source_agent = ?1 OR target_agent = ?1 LIMIT 1",
    delete: "DELETE FROM agents WHERE id = ?1",
};

const SUBJECT: Class = Class {
    name: "subject",
    unused: "SELECT s.id, s.kind, s.heading, s.row_version, t.code,
                    (SELECT count(*) FROM subject_variants v WHERE v.subject_id = s.id)
             FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
             WHERE NOT EXISTS (SELECT 1 FROM subject_uses w WHERE w.subject_id = s.id)
               AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id)
               AND NOT EXISTS (SELECT 1 FROM authority_own_relations r
                               WHERE r.source_subject = s.id OR r.target_subject = s.id)",
    row: "SELECT row_version, heading FROM subjects WHERE id = ?1",
    in_use: "SELECT 1 FROM subject_uses WHERE subject_id = ?1 LIMIT 1",
    related: "SELECT 1 FROM authority_own_relations
              WHERE source_subject = ?1 OR target_subject = ?1 LIMIT 1",
    delete: "DELETE FROM subjects WHERE id = ?1",
};

/// The records nothing names: agent, subject, agent's kind, subject's, heading, versions,
/// source and variant forms (item 77).
const RECORDED: &str = "SELECT n.agent_id, n.subject_id, a.kind, s.kind,
        coalesce(a.heading, s.heading), a.row_version, s.row_version, t.code,
        (SELECT count(*) FROM authority_variants v WHERE v.node_id = n.id)
      FROM authority_nodes n JOIN subjects s ON s.id = n.subject_id
      LEFT JOIN agents a ON a.id = n.agent_id LEFT JOIN terms t ON t.id = s.thesaurus
      WHERE NOT EXISTS (SELECT 1 FROM authority_uses u WHERE u.agent_id = n.agent_id)
        AND NOT EXISTS (SELECT 1 FROM subject_uses w WHERE w.subject_id = n.subject_id)
        AND NOT EXISTS (SELECT 1 FROM authority_relations r
                        WHERE r.target = n.id AND r.source <> n.id)
        AND NOT EXISTS (SELECT 1 FROM authority_own_relations r
                        WHERE r.source_agent = n.agent_id OR r.target_agent = n.agent_id
                           OR r.source_subject = n.subject_id
                           OR r.target_subject = n.subject_id)";

fn recorded(connection: &Connection) -> Result<Vec<UnusedAuthority>, rusqlite::Error> {
    connection
        .prepare(RECORDED)?
        .query_map([], |row| {
            let agent: Option<i64> = row.get(0)?;
            let (authority, kind, version) = match agent {
                Some(id) => (
                    LinkedAuthority::Agent(AgentId(id)),
                    row.get(2)?,
                    row.get(5)?,
                ),
                None => (
                    LinkedAuthority::Subject(SubjectId(row.get(1)?)),
                    row.get(3)?,
                    row.get(6)?,
                ),
            };
            let variants: i64 = row.get(8)?;
            Ok(UnusedAuthority {
                authority,
                kind,
                heading: row.get(4)?,
                version,
                source: row.get(7)?,
                variants: u64::try_from(variants).unwrap_or_default(),
            })
        })?
        .collect()
}

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// The unused authorities, in no order, and those that have a record (items 23, 24 and 77).
pub(crate) fn unused(connection: &Connection) -> Result<UnusedAuthorities, rusqlite::Error> {
    let mut found = UnusedAuthorities::default();
    for (class, agent) in [(&AGENT, true), (&SUBJECT, false)] {
        let mut statement = connection.prepare(class.unused)?;
        let rows = statement.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let variants: i64 = row.get(5)?;
            Ok(UnusedAuthority {
                authority: if agent {
                    LinkedAuthority::Agent(AgentId(id))
                } else {
                    LinkedAuthority::Subject(SubjectId(id))
                },
                kind: row.get(1)?,
                heading: row.get(2)?,
                version: row.get(3)?,
                source: row.get(4)?,
                variants: u64::try_from(variants).unwrap_or_default(),
            })
        })?;
        for row in rows {
            found.rows.push(row?);
        }
    }
    found.recorded = recorded(connection)?;
    Ok(found)
}

fn exists(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Why `authority` stays, when its version is the one read (items 25 and 78).
fn kept_by(
    connection: &Connection,
    authority: LinkedAuthority,
    with_records: bool,
) -> Result<Option<CatalogRefusal>, StoreError> {
    let (class, id) = class_of(authority);
    let heading = || -> Result<String, StoreError> {
        Ok(connection.query_row(class.row, params![id], |row| row.get(1))?)
    };
    if exists(connection, class.in_use, id)? {
        return Ok(Some(CatalogRefusal::AuthorityInUse(heading()?)));
    }
    let record = Record::of(connection, authority)?;
    if record.is_some() && !with_records {
        return Ok(Some(CatalogRefusal::AuthorityHasRecord(heading()?)));
    }
    let led_here = match record {
        Some(record) => records_aside::led_here(connection, record.node)?,
        None => false,
    };
    if led_here || exists(connection, class.related, id)? {
        return Ok(Some(CatalogRefusal::AuthorityHasRelations(heading()?)));
    }
    Ok(None)
}

/// Deletes every authority of `deletion`, or none (items 25, 26 and 78).
pub(crate) fn delete_authorities(
    tx: &WriteTx<'_>,
    deletion: &AuthorityDeletion,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    // Every check runs before the first delete, so a refusal writes nothing.
    for deleted in &deletion.authorities {
        let (class, id) = class_of(deleted.authority);
        let current: Option<i64> = connection
            .query_row(class.row, params![id], |row| row.get(0))
            .optional()
            .map_err(StoreError::from)?;
        let Some(current) = current else {
            return Err(refused(match deleted.authority {
                LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
                LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
            }));
        };
        if current != deleted.version {
            return Err(refused(CatalogRefusal::Stale {
                read: deleted.version,
                current,
            }));
        }
        for half in halves(connection, deleted.authority)? {
            if let Some(why) = kept_by(connection, half, deletion.with_records)? {
                return Err(refused(why));
            }
        }
    }
    for deleted in &deletion.authorities {
        let gone = halves(connection, deleted.authority)?;
        if let Some(record) = Record::of(connection, deleted.authority).map_err(StoreError::from)? {
            records_aside::remove(connection, record.node).map_err(StoreError::from)?;
        }
        for half in gone {
            delete(connection, half)?;
        }
    }
    Ok(CatalogOutput::AuthoritiesDeleted {
        count: deletion.authorities.len(),
    })
}

/// `authority` first, and the other one of the same record.
fn halves(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<LinkedAuthority>, StoreError> {
    let mut halves = vec![authority];
    halves
        .extend(Record::of(connection, authority)?.and_then(|record| record.other_half(authority)));
    Ok(halves)
}

fn delete(connection: &Connection, authority: LinkedAuthority) -> Result<(), StoreError> {
    let (class, id) = class_of(authority);
    crate::authority_unmerge::forget(connection, authority)?;
    // The redirects that led to it and its "Not the same" marks go with it (item 26).
    connection.execute(
        "DELETE FROM authority_merges WHERE class = ?1 AND kept = ?2",
        params![class.name, id],
    )?;
    connection.execute(
        "DELETE FROM authority_distinct WHERE class = ?1 AND (low = ?2 OR high = ?2)",
        params![class.name, id],
    )?;
    connection.execute(class.delete, params![id])?;
    Ok(())
}
