// SPDX-License-Identifier: GPL-3.0-or-later
//! What the authority records say of those who contribute to a Work, and the uses they say
//! their headings are appropriate for (docs/specs/catalog/authorities.md, items 81 to 89).

use elzevir_app::author_facts::{AuthorFacts, Fact, FactKind};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::catalog::{AgentId, InstanceId};
use elzevir_domain::heading_use::HeadingUse;
use rusqlite::{Connection, params};

/// Writes the facts of a new authority record.
pub(crate) fn write<'a>(
    connection: &Connection,
    node: i64,
    facts: impl Iterator<Item = &'a Fact>,
) -> rusqlite::Result<()> {
    let mut statement = connection.prepare_cached(
        "INSERT INTO authority_facts (node_id, position, kind, text, since, until, address)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for (position, fact) in (0_i64..).zip(facts) {
        statement.execute(params![
            node,
            position,
            fact.kind.name(),
            fact.text,
            fact.since,
            fact.until,
            fact.address
        ])?;
    }
    Ok(())
}

/// The facts of a record.
const FACTS: &str = "SELECT kind, text, since, until, address FROM authority_facts
                     WHERE node_id = ?1 ORDER BY position";
/// The life or the history a record tells.
const LIFE: &str = "SELECT kind, text, NULL, NULL, NULL FROM authority_notes
                    WHERE node_id = ?1 AND kind = 'biography' ORDER BY position";
/// The web addresses that name an agent in other datasets: those of its record, and those
/// the library gave it.
const IDENTITIES: &str = "SELECT 'identifiers', value, NULL, NULL, value FROM (
        SELECT 1 AS own, i.position, i.value FROM authority_identifiers i
          JOIN authority_nodes n ON n.id = i.node_id WHERE n.agent_id = ?1
        UNION ALL
        SELECT 2, position, value FROM agent_own_identifiers WHERE agent_id = ?1)
     WHERE value LIKE 'https://%' OR value LIKE 'http://%'
     GROUP BY value ORDER BY min(own), min(position)";

/// The facts the library wrote of an agent (item 112).
const WRITTEN: &str = "SELECT kind, text, NULL, NULL,
        CASE WHEN kind = 'uri' AND (text LIKE 'https://%' OR text LIKE 'http://%') THEN text END
      FROM agent_notes WHERE agent_id = ?1
        AND kind NOT IN ('source', 'scope', 'staff') ORDER BY position";

fn facts(connection: &Connection, sql: &str, id: i64) -> rusqlite::Result<Vec<Fact>> {
    connection
        .prepare_cached(sql)?
        .query_map([id], |row| {
            let name: String = row.get(0)?;
            let kind = FactKind::from_name(&name).ok_or_else(|| {
                rusqlite::Error::InvalidColumnType(0, name, rusqlite::types::Type::Text)
            })?;
            Ok(Fact {
                kind,
                text: row.get(1)?,
                since: row.get(2)?,
                until: row.get(3)?,
                address: row.get(4)?,
            })
        })?
        .collect()
}

/// What is known of an agent, whose record is `node`: by kind, and in the order of the record
/// and then of the library.
pub(crate) fn of_agent(
    connection: &Connection,
    agent: i64,
    node: Option<i64>,
) -> rusqlite::Result<Vec<Fact>> {
    let mut known = facts(connection, IDENTITIES, agent)?;
    if let Some(node) = node {
        known.extend(facts(connection, LIFE, node)?);
        known.extend(facts(connection, FACTS, node)?);
    }
    known.extend(facts(connection, WRITTEN, agent)?);
    known.sort_by_key(|fact| fact.kind);
    Ok(known)
}

/// Who contributes to the Work of `instance` and is known by more than a name, in the order
/// of the Work, each with the facts by kind and in the order of the record (item 86).
pub(crate) fn of_instance(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<AuthorFacts>> {
    let authors: Vec<(i64, String, Option<i64>)> = connection
        .prepare_cached(
            "SELECT a.id, a.heading, n.id
               FROM instances i
               JOIN contributions c ON c.work_id = i.work_id
               JOIN agents a ON a.id = c.agent_id
               LEFT JOIN authority_nodes n ON n.agent_id = a.id
              WHERE i.id = ?1
              GROUP BY a.id ORDER BY min(c.position)",
        )?
        .query_map([instance.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut found = Vec::new();
    for (agent, heading, node) in authors {
        let known = of_agent(connection, agent, node)?;
        if !known.is_empty() {
            found.push(AuthorFacts {
                agent: AgentId(agent),
                heading,
                facts: known,
            });
        }
    }
    Ok(found)
}

/// The uses the records of `authorities` say; one with no record, or whose record came
/// before they were read, is left out (item 82).
pub(crate) fn heading_uses(
    connection: &Connection,
    authorities: &[LinkedAuthority],
) -> rusqlite::Result<Vec<(LinkedAuthority, HeadingUse)>> {
    let mut agents = connection
        .prepare_cached("SELECT max(heading_use) FROM authority_nodes WHERE agent_id = ?1")?;
    let mut subjects = connection
        .prepare_cached("SELECT max(heading_use) FROM authority_nodes WHERE subject_id = ?1")?;
    let mut uses = Vec::new();
    for authority in authorities {
        let (statement, id) = match authority {
            LinkedAuthority::Agent(id) => (&mut agents, id.0),
            LinkedAuthority::Subject(id) => (&mut subjects, id.0),
        };
        let code: Option<u8> = statement.query_row([id], |row| row.get(0))?;
        uses.extend(code.map(|code| (*authority, HeadingUse::from_code(code))));
    }
    Ok(uses)
}
