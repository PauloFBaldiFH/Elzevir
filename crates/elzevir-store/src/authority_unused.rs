// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities no Work names, and `catalog.delete_authorities`
//! (docs/specs/catalog/authority-merge.md, items 23 to 27).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unused::{AuthorityDeletion, UnusedAuthorities, UnusedAuthority};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// Its name in `authority_merges` and `authority_distinct`.
    name: &'static str,
    /// The unused ones without an authority record: id, kind, heading, version, source,
    /// variants.
    unused: &'static str,
    /// How many unused ones an authority record keeps.
    with_records: &'static str,
    /// `?1` the authority: its `row_version` and heading.
    row: &'static str,
    /// `?1` the authority: 1 when a Work or an Instance names it.
    in_use: &'static str,
    /// `?1` the authority: 1 when an authority record keeps it.
    recorded: &'static str,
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
    with_records: "SELECT count(*) FROM agents a
                   WHERE NOT EXISTS (SELECT 1 FROM authority_uses u WHERE u.agent_id = a.id)
                     AND EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)",
    row: "SELECT row_version, heading FROM agents WHERE id = ?1",
    in_use: "SELECT 1 FROM authority_uses WHERE agent_id = ?1 LIMIT 1",
    recorded: "SELECT 1 FROM authority_nodes WHERE agent_id = ?1",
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
    with_records: "SELECT count(*) FROM subjects s
                   WHERE NOT EXISTS (SELECT 1 FROM subject_uses w WHERE w.subject_id = s.id)
                     AND EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id)",
    row: "SELECT row_version, heading FROM subjects WHERE id = ?1",
    in_use: "SELECT 1 FROM subject_uses WHERE subject_id = ?1 LIMIT 1",
    recorded: "SELECT 1 FROM authority_nodes WHERE subject_id = ?1",
    related: "SELECT 1 FROM authority_own_relations
              WHERE source_subject = ?1 OR target_subject = ?1 LIMIT 1",
    delete: "DELETE FROM subjects WHERE id = ?1",
};

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// The unused authorities, in no order, and how many an authority record keeps (items 23
/// and 24).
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
        let kept: i64 = connection.query_row(class.with_records, [], |row| row.get(0))?;
        found.with_records += u64::try_from(kept).unwrap_or_default();
    }
    Ok(found)
}

fn exists(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Deletes every authority of `deletion`, or none (items 25 and 26).
pub(crate) fn delete_authorities(
    tx: &WriteTx<'_>,
    deletion: &AuthorityDeletion,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    // Every check runs before the first delete, so a refusal writes nothing.
    for deleted in &deletion.authorities {
        let (class, id) = class_of(deleted.authority);
        let row: Option<(i64, String)> = connection
            .query_row(class.row, params![id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
            .map_err(StoreError::from)?;
        let Some((current, heading)) = row else {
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
        if exists(connection, class.in_use, id)? {
            return Err(refused(CatalogRefusal::AuthorityInUse(heading)));
        }
        if exists(connection, class.recorded, id)? {
            return Err(refused(CatalogRefusal::AuthorityHasRecord(heading)));
        }
        if exists(connection, class.related, id)? {
            return Err(refused(CatalogRefusal::AuthorityHasRelations(heading)));
        }
    }
    for deleted in &deletion.authorities {
        let (class, id) = class_of(deleted.authority);
        crate::authority_unmerge::forget(connection, deleted.authority)?;
        // The redirects that led to it and its "Not the same" marks go with it (item 26).
        connection
            .execute(
                "DELETE FROM authority_merges WHERE class = ?1 AND kept = ?2",
                params![class.name, id],
            )
            .map_err(StoreError::from)?;
        connection
            .execute(
                "DELETE FROM authority_distinct WHERE class = ?1 AND (low = ?2 OR high = ?2)",
                params![class.name, id],
            )
            .map_err(StoreError::from)?;
        connection
            .execute(class.delete, params![id])
            .map_err(StoreError::from)?;
    }
    Ok(CatalogOutput::AuthoritiesDeleted {
        count: deletion.authorities.len(),
    })
}
