// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last renaming of an authority (docs/specs/catalog/undo.md, items 17 to 22):
//! its earlier heading comes back, with its variant forms, in it and in the authority of
//! the same record.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogCommand, CatalogRefusal};
use elzevir_app::undo::{
    AuthorityName, LeftWhy, UndoRefusal, Undone, name_to_undo, renamed_authority,
};
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use super::restore::Checked;
use super::unread;
use crate::cached::CachedStatements;
use crate::catalog::{name_parts_column, name_parts_of_column, refused};
use crate::editing::bump;
use crate::{StoreError, WriteTx};

/// The statements of a class of authority; `?1` is always its id.
struct Class {
    name: &'static str,
    linked: fn(i64) -> LinkedAuthority,
    /// Its heading and the parts of its name.
    read: &'static str,
    /// Its variant forms, in order.
    variants: &'static str,
    forget_variants: &'static str,
    /// `?2` position, `?3` heading.
    add_variant: &'static str,
    /// `?2` heading, `?3` parts.
    write: &'static str,
    /// Another one that has the heading `?2` and all else the catalog tells it apart by.
    taken: &'static str,
    bump: &'static str,
    /// The authority of the other class that shares its authority record.
    peer: &'static str,
}

const AGENT: Class = Class {
    name: "agent",
    linked: |id| LinkedAuthority::Agent(AgentId(id)),
    read: "SELECT heading, name_parts FROM agents WHERE id = ?1",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM agent_variants WHERE agent_id = ?1",
    add_variant: "INSERT INTO agent_variants (agent_id, position, heading) VALUES (?1, ?2, ?3)",
    write: "UPDATE agents SET heading = ?2, name_parts = ?3 WHERE id = ?1",
    taken: "SELECT other.id FROM agents other JOIN agents this ON this.id = ?1
            WHERE other.kind = this.kind AND other.heading = ?2
              AND other.identity = this.identity AND other.id <> this.id",
    bump: "UPDATE agents SET row_version = row_version + 1 WHERE id = ?1 RETURNING row_version",
    peer: "SELECT subject_id FROM authority_nodes WHERE agent_id = ?1",
};

const SUBJECT: Class = Class {
    name: "subject",
    linked: |id| LinkedAuthority::Subject(SubjectId(id)),
    read: "SELECT heading, name_parts FROM subjects WHERE id = ?1",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
    forget_variants: "DELETE FROM subject_variants WHERE subject_id = ?1",
    add_variant: "INSERT INTO subject_variants (subject_id, position, heading)
                  VALUES (?1, ?2, ?3)",
    write: "UPDATE subjects SET heading = ?2, name_parts = ?3 WHERE id = ?1",
    taken: "SELECT other.id FROM subjects other JOIN subjects this ON this.id = ?1
            WHERE other.kind = this.kind AND other.heading = ?2
              AND coalesce(other.thesaurus, 0) = coalesce(this.thesaurus, 0)
              AND other.subdivisions = this.subdivisions
              AND other.identity = this.identity AND other.id <> this.id",
    bump: "UPDATE subjects SET row_version = row_version + 1 WHERE id = ?1
           RETURNING row_version",
    peer: "SELECT agent_id FROM authority_nodes WHERE subject_id = ?1 AND agent_id IS NOT NULL",
};

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(agent) => (&AGENT, agent.0),
        LinkedAuthority::Subject(subject) => (&SUBJECT, subject.0),
    }
}

/// The names of the authorities a command is about to rename.
pub(super) type Names = Vec<(LinkedAuthority, AuthorityName)>;

/// The names of the authority `command` renames, or undoes the renaming of, and of the one
/// of the same record, before it runs.
pub(super) fn before(
    connection: &Connection,
    command: &CatalogCommand,
) -> Result<Names, StoreError> {
    let authority = match command {
        CatalogCommand::UndoSave(undo) => {
            super::undo::saving(connection, undo.save)?.and_then(|save| renamed_authority(&save))
        }
        command => renamed_authority(command),
    };
    let Some(authority) = authority else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for authority in [Some(authority), peer(connection, authority)?]
        .into_iter()
        .flatten()
    {
        if let Some(name) = name(connection, authority)? {
            names.push((authority, name));
        }
    }
    Ok(names)
}

/// Keeps the names the renaming changed (item 18).
pub(super) fn keep(tx: &WriteTx<'_>, before: Names) -> Result<(), StoreError> {
    let connection = tx.connection();
    for (authority, before) in before {
        let Some(after) = name(connection, authority)? else {
            continue;
        };
        if after == before {
            continue;
        }
        let (class, id) = class_of(authority);
        connection.execute_cached(
            "INSERT INTO last_renamings (class, id, audit_seq, before, after)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (class, id) DO UPDATE SET
                 audit_seq = excluded.audit_seq, before = excluded.before,
                 after = excluded.after",
            params![
                class.name,
                id,
                tx.audit_seq(),
                before.encode()?,
                after.encode()?
            ],
        )?;
    }
    Ok(())
}

/// The name of `authority` now, or `None` when it is not in the catalog.
fn name(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Option<AuthorityName>, StoreError> {
    let (class, id) = class_of(authority);
    let row: Option<(String, String)> = connection
        .query_row_cached(class.read, params![id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let Some((heading, parts)) = row else {
        return Ok(None);
    };
    let variants = connection
        .prepare_cached(class.variants)?
        .query_map(params![id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(Some(AuthorityName {
        heading,
        parts: name_parts_of_column(&parts).map_err(unread)?,
        variants,
        search_terms: crate::authority_search_terms::of(connection, authority)?,
        identifiers: crate::authority_own_identifiers::of(connection, authority)?,
    }))
}

/// The authority of the other class that shares the authority record of `authority`.
fn peer(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Option<LinkedAuthority>, StoreError> {
    let (class, id) = class_of(authority);
    let other = match authority {
        LinkedAuthority::Agent(_) => &SUBJECT,
        LinkedAuthority::Subject(_) => &AGENT,
    };
    let peer: Option<i64> = connection
        .query_row_cached(class.peer, params![id], |row| row.get(0))
        .optional()?;
    Ok(peer.map(other.linked))
}

/// The last renaming of an authority.
struct Kept {
    save: i64,
    before: AuthorityName,
    after: AuthorityName,
}

fn kept(connection: &Connection, authority: LinkedAuthority) -> Result<Option<Kept>, StoreError> {
    let (class, id) = class_of(authority);
    let row: Option<(i64, String, String)> = connection
        .query_row_cached(
            "SELECT audit_seq, before, after FROM last_renamings WHERE class = ?1 AND id = ?2",
            params![class.name, id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let decoded = |text: &str| {
        AuthorityName::decode(text).map_err(|error| {
            StoreError::Sqlite(format!(
                "the last renaming of {} {id} cannot be read: {error}",
                class.name
            ))
        })
    };
    row.map(|(save, before, after)| {
        Ok(Kept {
            save,
            before: decoded(&before)?,
            after: decoded(&after)?,
        })
    })
    .transpose()
}

/// The command that changed `authority` after `save`.
fn changed_by(
    connection: &Connection,
    authority: LinkedAuthority,
    save: i64,
) -> Result<Option<i64>, StoreError> {
    let (entity, id) = match authority {
        LinkedAuthority::Agent(agent) => (AuditEntity::Agent, agent.0),
        LinkedAuthority::Subject(subject) => (AuditEntity::Subject, subject.0),
    };
    Ok(connection.query_row_cached(
        "SELECT max(audit_seq) FROM audit_entities
         WHERE entity_kind = ?1 AND entity_id = ?2 AND audit_seq > ?3",
        params![entity.number(), id, save],
        |row| row.get(0),
    )?)
}

/// Undoes the renaming `save` of `authority` (items 17 to 21).
pub(super) fn undo(tx: &WriteTx<'_>, save: i64, authority: LinkedAuthority) -> Checked<Undone> {
    let connection = tx.connection();
    let stays = |authority, why| {
        refused(CatalogRefusal::Undo(UndoRefusal::Authority {
            authority,
            why,
        }))
    };
    let Some(now) = name(connection, authority)? else {
        return Err(stays(authority, LeftWhy::Gone));
    };
    let Some(renaming) = kept(connection, authority)?.filter(|kept| kept.save >= save) else {
        return Err(refused(CatalogRefusal::Undo(UndoRefusal::NothingKept(
            save,
        ))));
    };
    if renaming.save > save {
        return Err(stays(authority, LeftWhy::Changed(Some(renaming.save))));
    }
    let Some(earlier) = name_to_undo(&renaming.before, &renaming.after, &now) else {
        let by = changed_by(connection, authority, save)?;
        return Err(stays(authority, LeftWhy::Changed(by)));
    };
    let search_terms = earlier.search_terms.clone();
    let identifiers = earlier.identifiers.clone();
    let mut names = vec![(authority, earlier)];
    // The authority of the same record has the same heading, as after any renaming; one
    // that joined it since has nothing kept, and keeps its variant forms.
    if let Some(peer) = peer(connection, authority)?
        && let Some(now) = name(connection, peer)?
    {
        let renamed = kept(connection, peer)?.filter(|kept| kept.save == save);
        let earlier = match renamed {
            Some(kept) => name_to_undo(&kept.before, &kept.after, &now),
            None => name_to_undo(&renaming.before, &renaming.after, &now),
        };
        names.extend(earlier.map(|earlier| (peer, earlier)));
    }
    for (authority, name) in &names {
        if let Some(other) = taken(connection, *authority, &name.heading)? {
            let heading = name.heading.clone();
            return Err(stays(*authority, LeftWhy::HeadingTaken { heading, other }));
        }
        write(connection, *authority, name)?;
    }
    // The authority of the same record has the same ones, so they are written once, when
    // both have their names.
    crate::authority_search_terms::give_back(connection, authority, search_terms)?;
    crate::authority_own_identifiers::write(connection, authority, &identifiers)
        .map_err(StoreError::from)?;
    crate::authorities::renamed(tx, authority)?;
    Ok(Undone {
        save,
        authority: Some(authority),
        ..Undone::default()
    })
}

/// The other authority that has `heading`, if one has it.
fn taken(
    connection: &Connection,
    authority: LinkedAuthority,
    heading: &str,
) -> Result<Option<LinkedAuthority>, StoreError> {
    let (class, id) = class_of(authority);
    let other: Option<i64> = connection
        .query_row_cached(class.taken, params![id, heading], |row| row.get(0))
        .optional()?;
    Ok(other.map(class.linked))
}

fn write(
    connection: &Connection,
    authority: LinkedAuthority,
    name: &AuthorityName,
) -> Result<(), StoreError> {
    let (class, id) = class_of(authority);
    connection.execute_cached(
        class.write,
        params![id, name.heading, name_parts_column(&name.parts)],
    )?;
    connection.execute_cached(class.forget_variants, params![id])?;
    for (position, form) in name.variants.iter().enumerate() {
        let position = i64::try_from(position).unwrap_or(i64::MAX);
        connection.execute_cached(class.add_variant, params![id, position, form])?;
    }
    bump(connection, class.bump, id)?;
    Ok(())
}
