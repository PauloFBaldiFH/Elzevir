// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.unlink_authority` and what its dialog reads (docs/specs/catalog/
//! authorities.md, items 17 to 27).

use elzevir_app::authority_unlink::{
    AuthorityUnlink, LinkedAuthority, UnlinkedWork, UnlinkingAuthority, UnlinkingKind,
    UnlinkingWork,
};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentKind, InstanceId, SubjectKind, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{exists, record_changed, refused};
use crate::edition_contributions;
use crate::role_said::role_said;
use crate::{CommandFailed, StoreError, WriteTx};

/// The statements of one kind of authority: constants, never built from input.
struct Links {
    /// `?1` the authority: whether it exists.
    known: &'static str,
    /// `?1` the Work, `?2` the authority: whether the Work names it.
    named: &'static str,
    /// `?1` the Work, `?2` the authority: removes its links, with their identifiers.
    remove: &'static str,
}

const AGENT: Links = Links {
    known: "SELECT 1 FROM agents WHERE id = ?1",
    named: "SELECT 1 FROM contributions WHERE work_id = ?1 AND agent_id = ?2",
    remove: "DELETE FROM contributions WHERE work_id = ?1 AND agent_id = ?2",
};

const SUBJECT: Links = Links {
    known: "SELECT 1 FROM subjects WHERE id = ?1",
    named: "SELECT 1 FROM work_subjects WHERE work_id = ?1 AND subject_id = ?2",
    remove: "DELETE FROM work_subjects WHERE work_id = ?1 AND subject_id = ?2",
};

fn links(authority: LinkedAuthority) -> (&'static Links, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// Removes every link of the authority from each Work, all or nothing; the Works and
/// their Instances get new versions (items 20 to 25).
pub(crate) fn unlink_authority(
    tx: &WriteTx<'_>,
    unlink: &AuthorityUnlink,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let (sql, authority) = links(unlink.authority);
    if !exists(connection, sql.known, authority)? {
        return Err(refused(match unlink.authority {
            LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
            LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
        }));
    }
    if unlink.works.is_empty() && unlink.editions.is_empty() {
        return Err(refused(CatalogRefusal::NothingToUnlink));
    }
    let mut works: Vec<WorkId> = Vec::new();
    for asked in &unlink.works {
        if works.contains(&asked.work) {
            continue;
        }
        named_by(connection, unlink.authority, *asked)?;
        works.push(asked.work);
    }
    let mut editions: Vec<InstanceId> = Vec::new();
    if let LinkedAuthority::Agent(agent) = unlink.authority {
        for asked in &unlink.editions {
            if !editions.contains(&asked.instance) {
                edition_contributions::named_by(connection, agent, *asked)?;
                editions.push(asked.instance);
            }
        }
        // Before the Works, which give their editions a new version.
        for edition in &editions {
            edition_contributions::unlink(tx, agent, *edition)?;
        }
    }
    for work in &works {
        connection
            .execute(sql.remove, params![work.0, authority])
            .map_err(StoreError::from)?;
        changed(tx, *work)?;
    }
    Ok(CatalogOutput::AuthorityUnlinked { works, editions })
}

/// Whether the Work can lose its links to `authority`: it is there, at the version the
/// dialog read, and names it.
pub(crate) fn named_by(
    connection: &Connection,
    authority: LinkedAuthority,
    asked: UnlinkedWork,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let current: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM works WHERE id = ?1",
            params![asked.work.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(current) = current else {
        return Err(refused(CatalogRefusal::UnknownWork(asked.work)));
    };
    if current != asked.version {
        return Err(refused(CatalogRefusal::Stale {
            read: asked.version,
            current,
        }));
    }
    let (sql, authority) = links(authority);
    let named = connection
        .query_row(sql.named, params![asked.work.0, authority], |_| Ok(()))
        .optional()
        .map_err(StoreError::from)?
        .is_some();
    if named {
        Ok(())
    } else {
        Err(refused(CatalogRefusal::NotLinked(asked.work)))
    }
}

/// The new version of a Work whose links changed; its Instances get theirs too.
pub(crate) fn changed(tx: &WriteTx<'_>, work: WorkId) -> Result<i64, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let version = connection
        .query_row(
            "UPDATE works SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
            params![work.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    for instance in instances(connection, work)? {
        record_changed(tx, instance)?;
    }
    Ok(version)
}

fn instances(connection: &Connection, work: WorkId) -> Result<Vec<InstanceId>, StoreError> {
    let mut statement =
        connection.prepare_cached("SELECT id FROM instances WHERE work_id = ?1 ORDER BY id")?;
    let ids = statement
        .query_map(params![work.0], |row| row.get(0).map(InstanceId))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

/// The authority's heading and those of `works` that name it, in the order asked (item
/// 18); `None` when the authority does not exist.
pub(crate) fn unlinking(
    c: &Connection,
    authority: LinkedAuthority,
    works: &[WorkId],
) -> rusqlite::Result<Option<UnlinkingAuthority>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => ("SELECT kind, heading FROM agents WHERE id = ?1", id.0),
        LinkedAuthority::Subject(id) => ("SELECT kind, heading FROM subjects WHERE id = ?1", id.0),
    };
    let row: Option<(u8, String)> = c
        .query_row(sql, params![id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((code, heading)) = row else {
        return Ok(None);
    };
    let unknown = || rusqlite::Error::IntegralValueOutOfRange(0, i64::from(code));
    let kind = match authority {
        LinkedAuthority::Agent(_) => {
            UnlinkingKind::Agent(AgentKind::from_code(code).ok_or_else(unknown)?)
        }
        LinkedAuthority::Subject(_) => {
            UnlinkingKind::Subject(SubjectKind::from_code(code).ok_or_else(unknown)?)
        }
    };
    let mut found = Vec::new();
    for work in works {
        if found.iter().any(|w: &UnlinkingWork| w.work == *work) {
            continue;
        }
        let row: Option<(String, i64, i64)> = c
            .query_row(
                "SELECT title, row_version,
                        (SELECT count(*) FROM instances WHERE work_id = works.id)
                 FROM works WHERE id = ?1",
                params![work.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((title, version, instances)) = row else {
            continue;
        };
        let (roles, main, named) = match authority {
            LinkedAuthority::Agent(agent) => {
                let mut statement = c.prepare_cached(concat!(
                    "SELECT c.is_primary, ",
                    role_said!("c", "t"),
                    "
                     FROM contributions c LEFT JOIN terms t ON t.id = c.role
                     WHERE c.work_id = ?1 AND c.agent_id = ?2 ORDER BY c.position"
                ))?;
                let rows: Vec<(bool, Option<String>)> = statement
                    .query_map(params![work.0, agent.0], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?
                    .collect::<Result<_, _>>()?;
                let main = rows.iter().any(|(primary, _)| *primary);
                let named = !rows.is_empty();
                let mut roles: Vec<String> = Vec::new();
                for role in rows.into_iter().filter_map(|(_, role)| role) {
                    if !roles.contains(&role) {
                        roles.push(role);
                    }
                }
                (roles, main, named)
            }
            LinkedAuthority::Subject(subject) => {
                let named = c
                    .query_row(SUBJECT.named, params![work.0, subject.0], |_| Ok(()))
                    .optional()?
                    .is_some();
                (Vec::new(), false, named)
            }
        };
        let editions = match authority {
            LinkedAuthority::Agent(agent) => edition_contributions::of_work(c, *work, agent)?,
            LinkedAuthority::Subject(_) => Vec::new(),
        };
        if named || !editions.is_empty() {
            found.push(UnlinkingWork {
                work: *work,
                version,
                title,
                roles,
                main,
                instances: usize::try_from(instances).unwrap_or_default(),
                named,
                editions,
            });
        }
    }
    Ok(Some(UnlinkingAuthority {
        kind,
        heading,
        works: found,
    }))
}
