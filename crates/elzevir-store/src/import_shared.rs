// SPDX-License-Identifier: GPL-3.0-or-later
//! What came along with an import and is of no one record, once the records of its undoing are
//! done: each Hub, authority, term and place the import created goes when nothing uses it
//! (docs/specs/catalog/undoing-an-import.md, item 22).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::registries::RegistryEntry;
use elzevir_domain::catalog::{BatchId, CollectionId, HubId, SublocationId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::instance_deletion::named_by;
use crate::instance_move::take_hub;
use crate::record_bin::entity;
use crate::{CommandFailed, StoreError, WriteTx};

/// What a slice took away.
pub(crate) struct Taken {
    /// The Works, with only the import's own Works around them.
    pub(crate) works: Vec<EntityRef>,
    /// Whether nothing is left to look at.
    pub(crate) last: bool,
}

/// Looks at the next `limit` of what `batch` created besides its records.
pub(crate) fn take(
    tx: &WriteTx<'_>,
    batch: BatchId,
    limit: usize,
) -> Result<Taken, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let works = crate::import_undo::lone_works(tx, batch)?;
    let next = next(connection, batch, limit)?;
    for (kind, id) in &next {
        let gone = goes(tx, kind, *id)?;
        connection
            .execute_cached(
                "UPDATE import_batch_made SET state = iif(?4, 1, 2), gone_seq = iif(?4, ?5, NULL)
                 WHERE batch_id = ?1 AND kind = ?2 AND made_id = ?3",
                params![batch.0, kind, id, gone, tx.audit_seq()],
            )
            .map_err(StoreError::from)?;
    }
    Ok(Taken {
        works,
        last: next.len() < limit,
    })
}

/// The terms come last, because a subject names its thesaurus.
fn next(
    connection: &Connection,
    batch: BatchId,
    limit: usize,
) -> Result<Vec<(String, i64)>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT kind, made_id FROM import_batch_made WHERE batch_id = ?1 AND state = 0
             ORDER BY kind = 'term', kind, made_id LIMIT ?2",
        )?
        .query_map(
            params![batch.0, i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<_>>()?)
}

/// Takes `id` away when nothing uses it and nobody worked on it since; whether it went.
fn goes(tx: &WriteTx<'_>, kind: &str, id: i64) -> Result<bool, StoreError> {
    let connection = tx.connection();
    match kind {
        "hub" => hub(tx, HubId(id)),
        "agent" => heading(connection, &AGENT, id),
        "subject" => heading(connection, &SUBJECT, id),
        "sublocation" => crate::registries::delete_unused(
            connection,
            RegistryEntry::Sublocation(SublocationId(id)),
        ),
        "collection" => crate::registries::delete_unused(
            connection,
            RegistryEntry::Collection(CollectionId(id)),
        ),
        _ => term(connection, id),
    }
}

/// Whether `sql` finds a row for `id`.
fn finds(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row_cached(sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// A Hub without Works that nothing names goes to the bin, as when its last Work moves.
fn hub(tx: &WriteTx<'_>, hub: HubId) -> Result<bool, StoreError> {
    let connection = tx.connection();
    let alone = finds(
        connection,
        "SELECT 1 FROM hubs h WHERE h.id = ?1 AND h.row_version = 1
           AND NOT EXISTS (SELECT 1 FROM works w WHERE w.hub_id = h.id)",
        hub.0,
    )?;
    if !alone || named_by(connection, entity(EntityKind::Hub, hub.0), &|_| false)?.is_some() {
        return Ok(false);
    }
    take_hub(tx, hub)?;
    Ok(true)
}

/// The statements of one class of authority: constants, never built from input.
struct Class {
    /// `?1` the authority: a row when it is as the import made it, no Work names it, no
    /// authority record keeps it and no merge led to it.
    alone: &'static str,
    delete: &'static str,
}

const AGENT: Class = Class {
    alone: "SELECT 1 FROM agents a WHERE a.id = ?1 AND a.row_version = 1
              AND NOT EXISTS (SELECT 1 FROM authority_uses u WHERE u.agent_id = a.id)
              AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)
              AND NOT EXISTS (SELECT 1 FROM authority_merges m
                              WHERE m.class = 'agent' AND m.kept = a.id)
              AND NOT EXISTS (SELECT 1 FROM authority_distinct d
                              WHERE d.class = 'agent' AND a.id IN (d.low, d.high))",
    delete: "DELETE FROM agents WHERE id = ?1",
};

const SUBJECT: Class = Class {
    alone: "SELECT 1 FROM subjects s WHERE s.id = ?1 AND s.row_version = 1
              AND NOT EXISTS (SELECT 1 FROM work_subjects w WHERE w.subject_id = s.id)
              AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id)
              AND NOT EXISTS (SELECT 1 FROM authority_merges m
                              WHERE m.class = 'subject' AND m.kept = s.id)
              AND NOT EXISTS (SELECT 1 FROM authority_distinct d
                              WHERE d.class = 'subject' AND s.id IN (d.low, d.high))",
    delete: "DELETE FROM subjects WHERE id = ?1",
};

fn heading(connection: &Connection, class: &Class, id: i64) -> Result<bool, StoreError> {
    if !finds(connection, class.alone, id)? {
        return Ok(false);
    }
    connection.execute_cached(class.delete, params![id])?;
    Ok(true)
}

/// A term someone named, or that anything still refers to, stays. The database knows every
/// table that refers to one, and refuses to delete it.
fn term(connection: &Connection, id: i64) -> Result<bool, StoreError> {
    let gone = connection.execute_cached(
        "DELETE FROM terms WHERE id = ?1 AND label = code",
        params![id],
    );
    match gone {
        Ok(gone) => Ok(gone > 0),
        Err(error) if crate::catalog::is_constraint(&error) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
