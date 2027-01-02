// SPDX-License-Identifier: GPL-3.0-or-later
//! The contributors of one edition: `bf:contribution` of a `bf:Instance`
//! (docs/specs/catalog/authorities.md, items 90 to 97), and what any authority that an
//! edition names, a contributor or a place of publication, has in common (item 101).

use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedEdition, UnlinkingEdition};
use elzevir_app::catalog::{CatalogRefusal, NewContribution};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::ContributionImage;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, InstanceId, Vocabulary, WorkId,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::{
    HeadingSource, ReadFailure, insert_links, name_parts_of_column, optional_term, record_changed,
    refused,
};
use crate::role_said::role_said;
use crate::{CommandFailed, StoreError, WriteTx};

/// The Instances whose own link names `authority`, by number.
pub(crate) fn naming(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<InstanceId>, StoreError> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT DISTINCT instance_id FROM instance_contributions WHERE agent_id = ?1
             ORDER BY instance_id",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT DISTINCT instance_id FROM instance_places WHERE subject_id = ?1
             ORDER BY instance_id",
            id.0,
        ),
    };
    Ok(connection
        .prepare_cached(sql)?
        .query_map(params![id], |row| row.get(0).map(InstanceId))?
        .collect::<Result<_, _>>()?)
}

/// The Work of `edition`.
pub(crate) fn work_of(connection: &Connection, edition: InstanceId) -> Result<WorkId, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT work_id FROM instances WHERE id = ?1",
        params![edition.0],
        |row| row.get(0).map(WorkId),
    )?)
}

/// Gives a new version to each of `editions` once, but for those of `works`, which already
/// have one, and tells the index (item 92).
pub(crate) fn changed<'a>(
    tx: &WriteTx<'_>,
    editions: impl Iterator<Item = &'a InstanceId>,
    works: &[WorkId],
) -> Result<(), StoreError> {
    let mut editions: Vec<InstanceId> = editions.copied().collect();
    editions.sort_unstable_by_key(|edition| edition.0);
    editions.dedup();
    for edition in editions {
        if !works.contains(&work_of(tx.connection(), edition)?) {
            record_changed(tx, edition)?;
        }
    }
    Ok(())
}

/// Links `contribution` to `edition`, an Instance of `work`, after its others; the new
/// version of the record (items 90 to 92).
pub(crate) fn link(
    tx: &WriteTx<'_>,
    work: WorkId,
    edition: InstanceId,
    contribution: &NewContribution,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    belongs(connection, edition, work)?;
    let linked: bool = connection
        .query_row_cached(
            "SELECT EXISTS (SELECT 1 FROM instance_contributions c
                            JOIN agents a ON a.id = c.agent_id
                            LEFT JOIN terms t ON t.id = c.role
                            WHERE c.instance_id = ?1 AND a.kind = ?2 AND a.heading = ?3
                              AND coalesce(t.code, '') = coalesce(?4, ''))",
            params![
                edition.0,
                contribution.kind.code(),
                contribution.heading,
                contribution.role
            ],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    if linked {
        return Err(refused(CatalogRefusal::AlreadyLinked(
            contribution.heading.clone(),
        )));
    }
    crate::cataloging_rules::check(tx, Some(work.0), std::slice::from_ref(contribution), &[])?;
    let agent = crate::catalog::agent_of(connection, contribution, HeadingSource::Catalog)?;
    let position: i64 = connection
        .query_row_cached(
            "SELECT coalesce(max(position) + 1, 0) FROM instance_contributions
             WHERE instance_id = ?1",
            params![edition.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    insert(
        connection,
        (edition, position),
        agent,
        (
            contribution.role.as_deref(),
            contribution.role_term.as_deref(),
        ),
        &contribution.identifiers,
    )?;
    Ok(new_version(tx, edition)?)
}

/// Refuses an `edition` that is not of `work`.
pub(crate) fn belongs(
    connection: &Connection,
    edition: InstanceId,
    work: WorkId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let of_work = connection
        .query_row_cached(
            "SELECT work_id = ?2 FROM instances WHERE id = ?1",
            params![edition.0, work.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if of_work == Some(true) {
        Ok(())
    } else {
        Err(refused(CatalogRefusal::UnknownInstance(edition)))
    }
}

/// The record of `edition` changed: its new version, which the index reads (item 92).
pub(crate) fn new_version(tx: &WriteTx<'_>, edition: InstanceId) -> Result<i64, StoreError> {
    record_changed(tx, edition)?;
    Ok(tx.connection().query_row_cached(
        "SELECT row_version FROM instances WHERE id = ?1",
        params![edition.0],
        |row| row.get(0),
    )?)
}

/// Writes one contribution, with its relator code and term and its identifiers.
pub(crate) fn insert(
    connection: &Connection,
    (edition, position): (InstanceId, i64),
    agent: i64,
    (role, role_term): (Option<&str>, Option<&str>),
    identifiers: &[elzevir_app::catalog::AuthorityLink],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let role = optional_term(connection, Vocabulary::Relator, role)?;
    connection
        .execute_cached(
            "INSERT INTO instance_contributions (instance_id, position, agent_id, role, role_term)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![edition.0, position, agent, role, role_term],
        )
        .map_err(StoreError::from)?;
    insert_links(
        connection,
        "INSERT INTO instance_contribution_identifiers
             (instance_id, contribution, position, kind, value)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        edition.0,
        position,
        identifiers,
    )
    .map_err(StoreError::from)?;
    Ok(())
}

/// Takes every contribution of `edition` away.
pub(crate) fn clear(connection: &Connection, edition: InstanceId) -> Result<(), StoreError> {
    connection.execute_cached(
        "DELETE FROM instance_contributions WHERE instance_id = ?1",
        params![edition.0],
    )?;
    Ok(())
}

/// Whether `asked` is as the dialog read it and names `authority` (item 95).
pub(crate) fn named_by(
    connection: &Connection,
    authority: LinkedAuthority,
    asked: UnlinkedEdition,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT row_version, work_id,
                    EXISTS (SELECT 1 FROM instance_contributions
                            WHERE instance_id = instances.id AND agent_id = ?2)
             FROM instances WHERE id = ?1",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT row_version, work_id,
                    EXISTS (SELECT 1 FROM instance_places
                            WHERE instance_id = instances.id AND subject_id = ?2)
             FROM instances WHERE id = ?1",
            id.0,
        ),
    };
    let found: Option<(i64, i64, bool)> = connection
        .query_row_cached(sql, params![asked.instance.0, id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refused(CatalogRefusal::UnknownInstance(asked.instance))),
        Some((current, ..)) if current != asked.version => Err(refused(CatalogRefusal::Stale {
            read: asked.version,
            current,
        })),
        Some((_, work, false)) => Err(refused(CatalogRefusal::NotLinked(WorkId(work)))),
        Some((.., true)) => Ok(()),
    }
}

/// Takes the links of `edition` to `authority` away, whatever their role.
pub(crate) fn unlink(
    tx: &WriteTx<'_>,
    authority: LinkedAuthority,
    edition: InstanceId,
) -> Result<(), StoreError> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "DELETE FROM instance_contributions WHERE instance_id = ?1 AND agent_id = ?2",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "DELETE FROM instance_places WHERE instance_id = ?1 AND subject_id = ?2",
            id.0,
        ),
    };
    tx.connection()
        .execute_cached(sql, params![edition.0, id])?;
    record_changed(tx, edition)
}

/// The editions of `work` that name `authority`, for the dialogs (items 94 and 95).
pub(crate) fn of_work(
    c: &Connection,
    work: WorkId,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<UnlinkingEdition>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            concat!(
                "SELECT i.id, i.row_version, i.title, i.edition, i.date, ",
                role_said!("c", "t"),
                " FROM instances i JOIN instance_contributions c ON c.instance_id = i.id
                  LEFT JOIN terms t ON t.id = c.role
                  WHERE i.work_id = ?1 AND c.agent_id = ?2 ORDER BY i.id, c.position"
            ),
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT i.id, i.row_version, i.title, i.edition, i.date, NULL
             FROM instances i JOIN instance_places p ON p.instance_id = i.id
             WHERE i.work_id = ?1 AND p.subject_id = ?2 ORDER BY i.id, p.position",
            id.0,
        ),
    };
    let mut found: Vec<UnlinkingEdition> = Vec::new();
    let mut statement = c.prepare_cached(sql)?;
    let mut rows = statement.query(params![work.0, id])?;
    while let Some(row) = rows.next()? {
        let instance = InstanceId(row.get(0)?);
        let role: Option<String> = row.get(5)?;
        match found.last_mut() {
            Some(last) if last.instance == instance => {
                last.roles
                    .extend(role.filter(|role| !last.roles.contains(role)));
            }
            _ => found.push(UnlinkingEdition {
                instance,
                version: row.get(1)?,
                title: row.get(2)?,
                edition: row.get(3)?,
                date: row.get(4)?,
                roles: role.into_iter().collect(),
            }),
        }
    }
    Ok(found)
}

/// The contributions of `edition`, as its image keeps them.
pub(crate) fn images(
    connection: &Connection,
    edition: InstanceId,
) -> Result<Vec<ContributionImage>, ReadFailure> {
    let found = connection
        .prepare_cached(
            "SELECT c.position, a.id, a.kind, a.heading, a.name_parts, a.identity, t.code,
                    c.role_term
             FROM instance_contributions c JOIN agents a ON a.id = c.agent_id
             LEFT JOIN terms t ON t.id = c.role
             WHERE c.instance_id = ?1 ORDER BY c.position",
        )?
        .query_map(params![edition.0], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, u8>(2)?,
                row.get::<_, String>(4)?,
                ContributionImage {
                    agent: elzevir_app::entity_image::AgentImage {
                        id: AgentId(row.get(1)?),
                        kind: AgentKind::Person,
                        heading: row.get(3)?,
                        name_parts: Vec::new(),
                        identity: row.get(5)?,
                    },
                    role: row.get(6)?,
                    role_term: row.get(7)?,
                    primary: false,
                    identifiers: Vec::new(),
                },
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    found
        .into_iter()
        .map(|(position, code, parts, mut contribution)| {
            contribution.agent.kind =
                AgentKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                    what: "agent kind",
                    code,
                })?;
            contribution.agent.name_parts = name_parts_of_column(&parts)?;
            contribution.identifiers = identifiers(
                connection,
                "SELECT kind, value FROM instance_contribution_identifiers
                 WHERE instance_id = ?1 AND contribution = ?2 ORDER BY position",
                edition,
                position,
            )?;
            Ok(contribution)
        })
        .collect()
}

/// The identifiers `sql` reads for the link of `edition` at `position`.
pub(crate) fn identifiers(
    connection: &Connection,
    sql: &str,
    edition: InstanceId,
    position: i64,
) -> Result<Vec<elzevir_app::catalog::AuthorityLink>, ReadFailure> {
    connection
        .prepare_cached(sql)?
        .query_map(params![edition.0, position], |row| {
            Ok((row.get::<_, u8>(0)?, row.get(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|(code, value)| {
            let kind = AuthorityLinkKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "authority link kind",
                code,
            })?;
            Ok(elzevir_app::catalog::AuthorityLink { kind, value })
        })
        .collect()
}

/// The contributions of `edition`, as the exports read them.
pub(crate) fn exported(
    connection: &Connection,
    edition: InstanceId,
) -> Result<Vec<NewContribution>, ReadFailure> {
    Ok(images(connection, edition)?
        .into_iter()
        .map(|contribution| NewContribution {
            kind: contribution.agent.kind,
            heading: contribution.agent.heading,
            role: contribution.role,
            role_term: contribution.role_term,
            primary: false,
            name_parts: contribution.agent.name_parts,
            identifiers: contribution.identifiers,
            authority: None,
        })
        .collect())
}
