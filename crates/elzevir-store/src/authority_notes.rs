// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes and facts of an authority: those the library writes, and those its imported
//! record came with (docs/specs/catalog/authorities.md, items 108 to 117).
//!
//! An agent and a subject of one authority record are the same authority, so they have the
//! same notes, as they have the same heading.

use elzevir_app::authority_page::AuthorityNote;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::authority_note::AuthorityNoteKind;
use rusqlite::{Connection, OptionalExtension, Row, params};

/// The statements of one class of authority, each taking the authority as `?1`.
struct Class {
    notes: &'static str,
    /// The authority of the other class in the same authority record.
    pair: &'static str,
    clear: &'static str,
    add: &'static str,
}

const AGENT: Class = Class {
    notes: "SELECT kind, text FROM agent_notes WHERE agent_id = ?1 ORDER BY position",
    pair: "SELECT subject_id FROM authority_nodes WHERE agent_id = ?1",
    clear: "DELETE FROM agent_notes WHERE agent_id = ?1",
    add: "INSERT INTO agent_notes (agent_id, position, kind, text) VALUES (?1, ?2, ?3, ?4)",
};

const SUBJECT: Class = Class {
    notes: "SELECT kind, text FROM subject_notes WHERE subject_id = ?1 ORDER BY position",
    pair: "SELECT agent_id FROM authority_nodes WHERE subject_id = ?1 AND agent_id IS NOT NULL",
    clear: "DELETE FROM subject_notes WHERE subject_id = ?1",
    add: "INSERT INTO subject_notes (subject_id, position, kind, text) VALUES (?1, ?2, ?3, ?4)",
};

/// What the record of an authority came with: its sources, its notes and its facts.
const OF_RECORD: &str = "SELECT kind, text FROM (
        SELECT 1 AS part, position, 'source' AS kind, citation AS text
        FROM authority_sources WHERE node_id = ?1
        UNION ALL
        SELECT 2, position, kind, text FROM authority_notes WHERE node_id = ?1
        UNION ALL
        SELECT 3, position, kind, text FROM authority_facts WHERE node_id = ?1)
     ORDER BY part, position";

fn read(row: &Row<'_>) -> rusqlite::Result<AuthorityNote> {
    let kind: String = row.get(0)?;
    let kind = AuthorityNoteKind::from_name(&kind).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            format!("no such kind of note: {kind}").into(),
        )
    })?;
    Ok(AuthorityNote {
        kind,
        text: row.get(1)?,
    })
}

fn notes(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<Vec<AuthorityNote>> {
    connection
        .prepare_cached(sql)?
        .query_map([id], read)?
        .collect()
}

/// Each of `notes` once, in the order of their kinds.
fn distinct(notes: Vec<AuthorityNote>) -> Vec<AuthorityNote> {
    let mut kept: Vec<AuthorityNote> = Vec::with_capacity(notes.len());
    for note in notes {
        if !kept.contains(&note) {
            kept.push(note);
        }
    }
    kept.sort_by_key(|note| note.kind);
    kept
}

/// The authority and the one of the other class in the same record, if any.
fn same_authority(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<(&'static Class, i64)>> {
    let (class, other, id) = match authority {
        LinkedAuthority::Agent(id) => (&AGENT, &SUBJECT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, &AGENT, id.0),
    };
    let pair: Option<i64> = connection
        .prepare_cached(class.pair)?
        .query_row([id], |row| row.get(0))
        .optional()?;
    let mut all = vec![(class, id)];
    all.extend(pair.map(|pair| (other, pair)));
    Ok(all)
}

/// What the library wrote of `authority`, each note once.
pub(crate) fn of(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<AuthorityNote>> {
    let mut found = Vec::new();
    for (class, id) in same_authority(connection, authority)? {
        found.extend(notes(connection, class.notes, id)?);
    }
    Ok(distinct(found))
}

/// What the record `node` came with.
pub(crate) fn of_record(
    connection: &Connection,
    node: i64,
) -> rusqlite::Result<Vec<AuthorityNote>> {
    notes(connection, OF_RECORD, node)
}

/// Makes `written` the notes of `authority`.
pub(crate) fn write(
    connection: &Connection,
    authority: LinkedAuthority,
    written: &[AuthorityNote],
) -> rusqlite::Result<()> {
    for (class, id) in same_authority(connection, authority)? {
        connection.execute(class.clear, [id])?;
        let mut add = connection.prepare_cached(class.add)?;
        for (position, note) in (0_i64..).zip(written) {
            add.execute(params![id, position, note.kind.name(), note.text])?;
        }
    }
    Ok(())
}

/// The kept authority of a merge gets the notes of the one removed after its own (item 113).
pub(crate) fn merge(
    connection: &Connection,
    removed: LinkedAuthority,
    kept: LinkedAuthority,
) -> rusqlite::Result<()> {
    let theirs = of(connection, removed)?;
    if theirs.is_empty() {
        return Ok(());
    }
    let mut all = of(connection, kept)?;
    all.extend(theirs);
    write(connection, kept, &distinct(all))
}

/// Writes the notes of a new authority record, but for its sources and its facts.
pub(crate) fn write_record<'a>(
    connection: &Connection,
    node: i64,
    notes: impl Iterator<Item = &'a AuthorityNote>,
) -> rusqlite::Result<()> {
    let mut add = connection.prepare_cached(
        "INSERT INTO authority_notes (node_id, position, kind, text) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (position, note) in (0_i64..).zip(notes) {
        add.execute(params![node, position, note.kind.name(), note.text])?;
    }
    Ok(())
}
