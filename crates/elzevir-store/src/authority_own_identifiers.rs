// SPDX-License-Identifier: GPL-3.0-or-later
//! The identifiers of an authority that are its own, apart from those the Works that name
//! it carry (docs/specs/catalog/authorities.md, items 65 to 73).
//!
//! An authority with a record has them in the record's identifiers, whatever its class, so
//! every reader of a record's identifiers meets them. One without a record has them in a
//! table of its class.

use elzevir_app::authority_identity::{canonical, typed};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{AuthorityLink, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::import::authority::ControlKey;
use elzevir_domain::catalog::AuthorityLinkKind;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::catalog::refused;
use crate::{CommandFailed, StoreError};

/// The statements of one class of authority, each taking the authority as `?1`.
struct Class {
    /// The record it has: its id, agency and number.
    record: &'static str,
    own: &'static str,
    clear: &'static str,
    add: &'static str,
}

const AGENT: Class = Class {
    record: "SELECT id, agency, external_id FROM authority_nodes WHERE agent_id = ?1",
    own: "SELECT kind, value FROM agent_own_identifiers WHERE agent_id = ?1 ORDER BY position",
    clear: "DELETE FROM agent_own_identifiers WHERE agent_id = ?1",
    add: "INSERT INTO agent_own_identifiers (agent_id, position, kind, value)
          VALUES (?1, ?2, ?3, ?4)",
};

const SUBJECT: Class = Class {
    record: "SELECT id, agency, external_id FROM authority_nodes WHERE subject_id = ?1",
    own: "SELECT kind, value FROM subject_own_identifiers WHERE subject_id = ?1 ORDER BY position",
    clear: "DELETE FROM subject_own_identifiers WHERE subject_id = ?1",
    add: "INSERT INTO subject_own_identifiers (subject_id, position, kind, value)
          VALUES (?1, ?2, ?3, ?4)",
};

const OF_RECORD: &str =
    "SELECT kind, value FROM authority_identifiers WHERE node_id = ?1 ORDER BY position";

const fn class_of(authority: LinkedAuthority) -> (&'static Class, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (&AGENT, id.0),
        LinkedAuthority::Subject(id) => (&SUBJECT, id.0),
    }
}

/// The record of an authority and its key, if it has one.
fn record(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Option<(i64, ControlKey)>, rusqlite::Error> {
    let (class, id) = class_of(authority);
    connection
        .prepare_cached(class.record)?
        .query_row([id], |row| {
            let key = ControlKey {
                agency: row.get(1)?,
                number: row.get(2)?,
            };
            Ok((row.get(0)?, key))
        })
        .optional()
}

fn link(row: &Row<'_>) -> Result<AuthorityLink, rusqlite::Error> {
    let code: u8 = row.get(0)?;
    let kind = AuthorityLinkKind::from_code(code)
        .ok_or(rusqlite::Error::IntegralValueOutOfRange(0, code.into()))?;
    Ok(AuthorityLink {
        kind,
        value: row.get(1)?,
    })
}

/// The identifiers of `authority` that are its own, in order.
pub(crate) fn of(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<AuthorityLink>, rusqlite::Error> {
    let (class, id) = class_of(authority);
    let (sql, id) = match record(connection, authority)? {
        Some((node, _)) => (OF_RECORD, node),
        None => (class.own, id),
    };
    connection
        .prepare_cached(sql)?
        .query_map([id], link)?
        .collect()
}

/// The own identifiers of `authority` as its block edits them, each value once.
pub(crate) fn values(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut values: Vec<String> = Vec::new();
    for link in of(connection, authority)? {
        if !values.contains(&link.value) {
            values.push(link.value);
        }
    }
    Ok(values)
}

/// Replaces the own identifiers of `authority` by those typed. One it already had stays
/// exactly as it came; anything else is an identifier or is refused (item 67).
pub(crate) fn replace(
    connection: &Connection,
    authority: LinkedAuthority,
    texts: &[String],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let had = of(connection, authority).map_err(StoreError::from)?;
    let key = record(connection, authority)
        .map_err(StoreError::from)?
        .map(|(_, key)| key.qualified());
    let mut links: Vec<AuthorityLink> = Vec::new();
    for text in texts {
        let mut same = had.iter().filter(|link| link.value == *text).peekable();
        if same.peek().is_some() {
            links.extend(same.cloned());
            continue;
        }
        let link =
            typed(text).ok_or_else(|| refused(CatalogRefusal::NotAnIdentifier(text.clone())))?;
        // The record's own number already names it (item 68).
        if key.as_deref() != Some(link.value.as_str()) {
            links.push(link);
        }
    }
    write(connection, authority, &distinct(links)).map_err(StoreError::from)?;
    Ok(())
}

/// The own identifiers of two authorities, each once, those of `first` before.
pub(crate) fn of_both(
    connection: &Connection,
    first: LinkedAuthority,
    second: LinkedAuthority,
) -> Result<Vec<AuthorityLink>, rusqlite::Error> {
    let mut links = of(connection, first)?;
    links.extend(of(connection, second)?);
    Ok(distinct(links))
}

/// `links` without the ones that repeat an earlier one in another spelling.
fn distinct(links: Vec<AuthorityLink>) -> Vec<AuthorityLink> {
    let mut kept: Vec<AuthorityLink> = Vec::with_capacity(links.len());
    for link in links {
        let same = |other: &AuthorityLink| {
            other.kind == link.kind && canonical(&other.value) == canonical(&link.value)
        };
        if !kept.iter().any(same) {
            kept.push(link);
        }
    }
    kept
}

/// Makes `links` the own identifiers of `authority`. What a record loses is remembered,
/// because its original still says it (item 71).
pub(crate) fn write(
    connection: &Connection,
    authority: LinkedAuthority,
    links: &[AuthorityLink],
) -> Result<(), rusqlite::Error> {
    let (class, id) = class_of(authority);
    connection.execute(class.clear, [id])?;
    let Some((node, _)) = record(connection, authority)? else {
        return add(connection, class.add, id, links);
    };
    for lost in of(connection, authority)? {
        if !links.contains(&lost) {
            connection.execute(
                "INSERT OR IGNORE INTO authority_withdrawn_identifiers (node_id, kind, value)
                 VALUES (?1, ?2, ?3)",
                params![node, lost.kind.code(), lost.value],
            )?;
        }
    }
    for link in links {
        unmark(connection, node, link)?;
    }
    connection.execute(
        "DELETE FROM authority_identifiers WHERE node_id = ?1",
        [node],
    )?;
    add(
        connection,
        "INSERT INTO authority_identifiers (node_id, position, kind, value)
         VALUES (?1, ?2, ?3, ?4)",
        node,
        links,
    )
}

/// The identifiers taken from the record of `authority`, whose original still says them.
pub(crate) fn withdrawn(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<AuthorityLink>, rusqlite::Error> {
    let Some((node, _)) = record(connection, authority)? else {
        return Ok(Vec::new());
    };
    connection
        .prepare_cached(
            "SELECT kind, value FROM authority_withdrawn_identifiers WHERE node_id = ?1
             ORDER BY kind, value",
        )?
        .query_map([node], link)?
        .collect()
}

/// Says that `links` were never of the record of `authority`: only a merge had put them
/// there (authority-merge.md, item 57).
pub(crate) fn never_withdrawn(
    connection: &Connection,
    authority: LinkedAuthority,
    links: &[AuthorityLink],
) -> Result<(), rusqlite::Error> {
    let Some((node, _)) = record(connection, authority)? else {
        return Ok(());
    };
    for link in links {
        unmark(connection, node, link)?;
    }
    Ok(())
}

fn unmark(connection: &Connection, node: i64, link: &AuthorityLink) -> Result<(), rusqlite::Error> {
    connection.execute(
        "DELETE FROM authority_withdrawn_identifiers
         WHERE node_id = ?1 AND kind = ?2 AND value = ?3",
        params![node, link.kind.code(), link.value],
    )?;
    Ok(())
}

fn add(
    connection: &Connection,
    sql: &str,
    id: i64,
    links: &[AuthorityLink],
) -> Result<(), rusqlite::Error> {
    let mut insert = connection.prepare_cached(sql)?;
    for (position, link) in (0_i64..).zip(links) {
        insert.execute(params![id, position, link.kind.code(), link.value])?;
    }
    Ok(())
}
