// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related terms of an authority, and the search for them
//! (docs/specs/catalog/authorities.md, items 74 to 80).

use elzevir_app::authority_relatives::{MAX_DEPTH, MAX_PATHS, MAX_RELATIVES, Relative, Relatives};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{StoreError, WriteTx};

/// The terms above record `?1`: either side may say it.
const BROADER: &str =
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'broader'
     UNION SELECT source FROM authority_relations WHERE target = ?1 AND kind = 'narrower'";
/// The terms below it.
const NARROWER: &str =
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'narrower'
     UNION SELECT source FROM authority_relations WHERE target = ?1 AND kind = 'broader'";
/// The ones it says to see also.
const RELATED: &str =
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'related'";

/// The headings of the authorities that the contributors of Work `?1` lead to, each once.
pub(crate) const OF_CONTRIBUTORS: &str =
    "SELECT DISTINCT t.heading FROM contributions c JOIN authority_nodes n ON n.agent_id = c.agent_id
     JOIN authority_relations r ON r.source = n.id JOIN authority_nodes tn ON tn.id = r.target
     JOIN subjects t ON t.id = tn.subject_id
     WHERE c.work_id = ?1 ORDER BY 1";

/// The headings of the authorities that the subjects of Work `?1` lead to, each once.
pub(crate) const OF_SUBJECTS: &str =
    "SELECT DISTINCT t.heading FROM work_subjects s JOIN authority_nodes n ON n.subject_id = s.subject_id
     JOIN authority_relations r ON r.source = n.id JOIN authority_nodes tn ON tn.id = r.target
     JOIN subjects t ON t.id = tn.subject_id
     WHERE s.work_id = ?1 ORDER BY 1";

/// The Instances of the Works that name a record with a link: to record `?1`, or to any
/// when it is `NULL`.
const LEADING: &str = "SELECT i.id FROM instances i WHERE i.work_id IN (
       SELECT c.work_id FROM contributions c JOIN authority_nodes n ON n.agent_id = c.agent_id
       JOIN authority_relations r ON r.source = n.id WHERE ?1 IS NULL OR r.target = ?1
       UNION
       SELECT s.work_id FROM work_subjects s JOIN authority_nodes n ON n.subject_id = s.subject_id
       JOIN authority_relations r ON r.source = n.id WHERE ?1 IS NULL OR r.target = ?1)
     ORDER BY i.id";

fn node(connection: &Connection, authority: LinkedAuthority) -> rusqlite::Result<Option<i64>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => ("SELECT id FROM authority_nodes WHERE agent_id = ?1", id.0),
        LinkedAuthority::Subject(id) => {
            ("SELECT id FROM authority_nodes WHERE subject_id = ?1", id.0)
        }
    };
    connection
        .prepare_cached(sql)?
        .query_row([id], |row| row.get(0))
        .optional()
}

/// The records `sql` leads to from `node`, by heading: one past the limit, when there are
/// more, for the page to say so.
fn leads(
    connection: &Connection,
    sql: &'static str,
    node: i64,
    agents: bool,
) -> rusqlite::Result<Vec<(i64, Relative)>> {
    // `sql` is one of the constants above, never input.
    let sql = format!(
        "SELECT n.id, n.agent_id, n.subject_id, s.heading FROM authority_nodes n
         JOIN subjects s ON s.id = n.subject_id
         WHERE n.id IN ({sql}) AND n.id <> ?1 ORDER BY s.heading COLLATE NAMES, n.id LIMIT ?2"
    );
    let limit = i64::try_from(MAX_RELATIVES + 1).unwrap_or(i64::MAX);
    connection
        .prepare_cached(&sql)?
        .query_map(params![node, limit], |row| {
            let agent: Option<i64> = row.get(1)?;
            let authority = match agent.filter(|_| agents) {
                Some(agent) => LinkedAuthority::Agent(AgentId(agent)),
                None => LinkedAuthority::Subject(SubjectId(row.get(2)?)),
            };
            let heading = row.get(3)?;
            Ok((row.get(0)?, Relative { authority, heading }))
        })?
        .collect()
}

/// Every way from a term with none broader down to `node`, without it. A term already on
/// the way ends it, so a circle in the records is read once. Also whether there are more
/// ways than are read.
fn paths(
    connection: &Connection,
    node: i64,
    agents: bool,
) -> rusqlite::Result<(Vec<Vec<Relative>>, bool)> {
    let mut finished = Vec::new();
    // Each way as read, from the bottom up, with the record it has come to.
    let mut open: Vec<(i64, Vec<(i64, Relative)>)> = vec![(node, Vec::new())];
    while let Some((at, way)) = open.pop() {
        if finished.len() >= MAX_PATHS {
            return Ok((finished, true));
        }
        let mut above = if way.len() < MAX_DEPTH {
            leads(connection, BROADER, at, agents)?
        } else {
            Vec::new()
        };
        above.retain(|(id, _)| *id != node && !way.iter().any(|(seen, _)| seen == id));
        if above.is_empty() {
            if !way.is_empty() {
                finished.push(way.into_iter().rev().map(|(_, one)| one).collect());
            }
            continue;
        }
        // The last one open is read first: the order of the headings stays.
        for (id, one) in above.into_iter().rev() {
            let mut longer = way.clone();
            longer.push((id, one));
            open.push((id, longer));
        }
    }
    Ok((finished, false))
}

/// Where `authority` leads.
pub(crate) fn read(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Relatives> {
    let Some(node) = node(connection, authority)? else {
        return Ok(Relatives::default());
    };
    let agents = matches!(authority, LinkedAuthority::Agent(_));
    let (paths, mut more) = paths(connection, node, agents)?;
    let mut list = |sql| -> rusqlite::Result<Vec<Relative>> {
        let mut found = leads(connection, sql, node, agents)?;
        more |= found.len() > MAX_RELATIVES;
        found.truncate(MAX_RELATIVES);
        Ok(found.into_iter().map(|(_, one)| one).collect())
    };
    let (broader, narrower, related) = (list(BROADER)?, list(NARROWER)?, list(RELATED)?);
    Ok(Relatives {
        broader,
        narrower,
        related,
        paths,
        more,
    })
}

/// Whether a search also finds a record by the terms its authorities lead to
/// (`technical.cataloging.related_terms_in_search`).
pub(crate) fn searched(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(crate::policy::technical_row(connection)?.related_terms_in_search == Some(true))
}

/// Queues again the records that name an authority with links, which a search now finds, or
/// no longer finds, by where they lead.
pub(crate) fn search_changed(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    again(tx, None)
}

/// Queues again the records found by the heading of `authority`, which changed, though they
/// name another that leads to it.
pub(crate) fn heading_changed(
    tx: &WriteTx<'_>,
    authority: LinkedAuthority,
) -> Result<(), StoreError> {
    let connection = tx.connection();
    if !searched(connection)? {
        return Ok(());
    }
    match node(connection, authority)? {
        Some(node) => again(tx, Some(node)),
        None => Ok(()),
    }
}

fn again(tx: &WriteTx<'_>, target: Option<i64>) -> Result<(), StoreError> {
    let instances: Vec<i64> = tx
        .connection()
        .prepare_cached(LEADING)?
        .query_map([target], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for instance in instances {
        crate::catalog::reindex(tx, InstanceId(instance))?;
    }
    Ok(())
}
