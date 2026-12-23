// SPDX-License-Identifier: GPL-3.0-or-later
//! The terms the library adds to an authority only to find its records
//! (docs/specs/catalog/authorities.md, items 56 to 64).
//!
//! An agent and a subject of one authority record are the same authority, so they have the
//! same terms, as they have the same heading.

use elzevir_app::authority_duplicates::folded;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::WriteRefusal;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::{CommandFailed, StoreError};

/// The statements of one class of authority.
struct Class {
    /// The terms, in order.
    terms: &'static str,
    /// The heading and the variant forms, those of its authority record included.
    names: &'static str,
    /// The authority of the other class in the same authority record.
    pair: &'static str,
    clear: &'static str,
    add: &'static str,
}

const AGENT: Class = Class {
    terms: "SELECT term FROM agent_search_terms WHERE agent_id = ?1 ORDER BY position",
    names: "SELECT heading FROM agents WHERE id = ?1 UNION ALL
            SELECT heading FROM agent_variants WHERE agent_id = ?1 UNION ALL
            SELECT v.heading FROM authority_nodes n JOIN authority_variants v ON v.node_id = n.id
            WHERE n.agent_id = ?1",
    pair: "SELECT subject_id FROM authority_nodes WHERE agent_id = ?1 AND subject_id IS NOT NULL",
    clear: "DELETE FROM agent_search_terms WHERE agent_id = ?1",
    add: "INSERT INTO agent_search_terms (agent_id, position, term) VALUES (?1, ?2, ?3)",
};

const SUBJECT: Class = Class {
    terms: "SELECT term FROM subject_search_terms WHERE subject_id = ?1 ORDER BY position",
    names: "SELECT heading FROM subjects WHERE id = ?1 UNION ALL
            SELECT heading FROM subject_variants WHERE subject_id = ?1 UNION ALL
            SELECT v.heading FROM authority_nodes n JOIN authority_variants v ON v.node_id = n.id
            WHERE n.subject_id = ?1",
    pair: "SELECT agent_id FROM authority_nodes WHERE subject_id = ?1 AND agent_id IS NOT NULL",
    clear: "DELETE FROM subject_search_terms WHERE subject_id = ?1",
    add: "INSERT INTO subject_search_terms (subject_id, position, term) VALUES (?1, ?2, ?3)",
};

/// The search-only terms of the contributors of a Work, each once.
pub(crate) const OF_CONTRIBUTORS: &str =
    "SELECT t.term FROM contributions c JOIN agent_search_terms t ON t.agent_id = c.agent_id
     WHERE c.work_id = ?1
     UNION
     SELECT t.term FROM contributions c JOIN authority_nodes n ON n.agent_id = c.agent_id
     JOIN subject_search_terms t ON t.subject_id = n.subject_id
     WHERE c.work_id = ?1
     ORDER BY 1";

/// The search-only terms of the subjects of a Work, each once.
pub(crate) const OF_SUBJECTS: &str =
    "SELECT t.term FROM work_subjects s JOIN subject_search_terms t ON t.subject_id = s.subject_id
     WHERE s.work_id = ?1
     UNION
     SELECT t.term FROM work_subjects s JOIN authority_nodes n ON n.subject_id = s.subject_id
     JOIN agent_search_terms t ON t.agent_id = n.agent_id
     WHERE s.work_id = ?1
     ORDER BY 1";

/// The authority and the one of the other class in the same record, if any.
fn same_authority(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<(&'static Class, i64)>, rusqlite::Error> {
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

/// The texts `sql` reads of each authority of `all`.
fn texts(
    connection: &Connection,
    all: &[(&'static Class, i64)],
    sql: impl Fn(&Class) -> &'static str,
) -> Result<Vec<String>, rusqlite::Error> {
    let mut found = Vec::new();
    for (class, id) in all {
        let mut statement = connection.prepare_cached(sql(class))?;
        let rows = statement.query_map([id], |row| row.get(0))?;
        for text in rows {
            found.push(text?);
        }
    }
    Ok(found)
}

/// `terms` without the ones that repeat an earlier one or one of `names`, case and accents
/// ignored.
fn distinct(terms: Vec<String>, names: &[String]) -> Vec<String> {
    let mut seen: Vec<String> = names.iter().map(|name| folded(name)).collect();
    terms
        .into_iter()
        .filter(|term| {
            let key = folded(term);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        })
        .collect()
}

/// The search-only terms of `authority`, in order, each once.
pub(crate) fn of(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Vec<String>, rusqlite::Error> {
    let all = same_authority(connection, authority)?;
    Ok(distinct(texts(connection, &all, |class| class.terms)?, &[]))
}

fn write(
    connection: &Connection,
    all: &[(&'static Class, i64)],
    terms: &[String],
) -> Result<(), rusqlite::Error> {
    for (class, id) in all {
        connection.execute(class.clear, [id])?;
        for (position, term) in (0_i64..).zip(terms) {
            connection.execute(class.add, params![id, position, term])?;
        }
    }
    Ok(())
}

/// Replaces the search-only terms of `authority`: one that is already a name of it is
/// refused, since the search finds it by that name (item 59).
pub(crate) fn replace(
    connection: &Connection,
    authority: LinkedAuthority,
    terms: &[String],
) -> Result<(), CommandFailed<WriteRefusal>> {
    let all = same_authority(connection, authority).map_err(StoreError::from)?;
    let names = texts(connection, &all, |class| class.names).map_err(StoreError::from)?;
    for term in terms {
        let key = folded(term);
        if let Some(name) = names.iter().find(|name| folded(name) == key) {
            return Err(refused(CatalogRefusal::SearchTermIsAName {
                term: term.clone(),
                name: name.clone(),
            }));
        }
    }
    write(connection, &all, terms).map_err(StoreError::from)?;
    Ok(())
}

/// Drops the terms that became a name of `authority`, after a rename (item 60).
pub(crate) fn drop_names(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<(), StoreError> {
    let all = same_authority(connection, authority)?;
    let terms = texts(connection, &all, |class| class.terms)?;
    if terms.is_empty() {
        return Ok(());
    }
    let names = texts(connection, &all, |class| class.names)?;
    write(connection, &all, &distinct(terms, &names))?;
    Ok(())
}

/// Makes `terms` the search-only terms of `authority` when a save is undone, without those
/// that are a name of it now (undo.md, item 20).
pub(crate) fn give_back(
    connection: &Connection,
    authority: LinkedAuthority,
    terms: Vec<String>,
) -> Result<(), StoreError> {
    let all = same_authority(connection, authority)?;
    let names = texts(connection, &all, |class| class.names)?;
    write(connection, &all, &distinct(terms, &names))?;
    Ok(())
}

/// The kept authority of a merge gets the terms of the one removed after its own, once
/// its names are those of both (item 61).
pub(crate) fn merge(
    connection: &Connection,
    removed: LinkedAuthority,
    kept: LinkedAuthority,
) -> Result<(), StoreError> {
    let theirs = of(connection, removed)?;
    if theirs.is_empty() && of(connection, kept)?.is_empty() {
        return Ok(());
    }
    let all = same_authority(connection, kept)?;
    let mut terms = texts(connection, &all, |class| class.terms)?;
    terms.extend(theirs);
    let names = texts(connection, &all, |class| class.names)?;
    write(connection, &all, &distinct(terms, &names))?;
    Ok(())
}
