// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related terms of an authority, and the search for them
//! (docs/specs/catalog/authorities.md, items 74 to 80).

use elzevir_app::authority_relatives::{MAX_DEPTH, MAX_PATHS, MAX_RELATIVES, Relative, Relatives};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{StoreError, WriteTx};

/// The statement of the authorities that one leads to by a relation: those of its record
/// (`$record`, of the record `?1`) and those the library wrote, where the agent `?2` or the
/// subject `?3` is on the `$here` side and the other one is on `$there`. Each comes with the
/// agent and the subject its record has, so one said twice is read once.
macro_rules! led {
    ($record:literal, $kind:literal, $($here:literal => $there:literal),+) => {
        concat!(
            "SELECT e.agent, e.subject, coalesce(s.heading, a.heading) FROM (
               SELECT n.agent_id AS agent, n.subject_id AS subject FROM authority_nodes n
               WHERE n.id IN (", $record, ")",
            $("
               UNION SELECT coalesce(r.", $there, "_agent, n.agent_id),
                            coalesce(r.", $there, "_subject, n.subject_id)
               FROM authority_own_relations r LEFT JOIN authority_nodes n
                 ON n.agent_id = r.", $there, "_agent OR n.subject_id = r.", $there, "_subject
               WHERE r.kind = '", $kind, "'
                 AND (r.", $here, "_agent = ?2 OR r.", $here, "_subject = ?3)",)+
            ") e LEFT JOIN subjects s ON s.id = e.subject LEFT JOIN agents a ON a.id = e.agent
             WHERE NOT (e.agent IS ?2 AND e.subject IS ?3)
             ORDER BY 3 COLLATE NAMES, e.subject, e.agent LIMIT ?4"
        )
    };
}

/// The terms above an authority: either side may say it.
const BROADER: &str = led!(
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'broader'
     UNION SELECT source FROM authority_relations WHERE target = ?1 AND kind = 'narrower'",
    "broader", "source" => "target"
);
/// The terms below it.
const NARROWER: &str = led!(
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'narrower'
     UNION SELECT source FROM authority_relations WHERE target = ?1 AND kind = 'broader'",
    "broader", "target" => "source"
);
/// The ones its record says to see also, and those the library related, from both sides.
const RELATED: &str = led!(
    "SELECT target FROM authority_relations WHERE source = ?1 AND kind = 'related'",
    "related", "source" => "target", "target" => "source"
);

/// The headings that the authorities of the Work `?1` lead to, each once: `$links` names
/// them by `$id`, a column of the authority records.
macro_rules! headings_led {
    ($links:literal, $id:literal, $agent:literal, $subject:literal) => {
        concat!(
            "SELECT t.heading FROM ",
            $links,
            " l JOIN authority_nodes n ON n.",
            $id,
            " = l.",
            $id,
            "
             JOIN authority_relations r ON r.source = n.id
             JOIN authority_nodes tn ON tn.id = r.target JOIN subjects t ON t.id = tn.subject_id
             WHERE l.work_id = ?1
             UNION SELECT coalesce(s.heading, a.heading) FROM ",
            $links,
            " l
             LEFT JOIN authority_nodes n ON n.",
            $id,
            " = l.",
            $id,
            "
             JOIN authority_own_relations r
               ON r.source_agent = ",
            $agent,
            " OR r.source_subject = ",
            $subject,
            "
             LEFT JOIN subjects s ON s.id = r.target_subject
             LEFT JOIN agents a ON a.id = r.target_agent
             WHERE l.work_id = ?1
             UNION SELECT coalesce(s.heading, a.heading) FROM ",
            $links,
            " l
             LEFT JOIN authority_nodes n ON n.",
            $id,
            " = l.",
            $id,
            "
             JOIN authority_own_relations r
               ON r.target_agent = ",
            $agent,
            " OR r.target_subject = ",
            $subject,
            "
             LEFT JOIN subjects s ON s.id = r.source_subject
             LEFT JOIN agents a ON a.id = r.source_agent
             WHERE l.work_id = ?1 ORDER BY 1"
        )
    };
}

/// The headings of the authorities that the contributors of Work `?1` lead to, each once.
pub(crate) const OF_CONTRIBUTORS: &str =
    headings_led!("contributions", "agent_id", "l.agent_id", "n.subject_id");

/// The headings of the authorities that the subjects of Work `?1` lead to, each once.
pub(crate) const OF_SUBJECTS: &str =
    headings_led!("work_subjects", "subject_id", "n.agent_id", "l.subject_id");

/// The Instances of the Works that name a record with a link: to record `?1`, or to any
/// when it is `NULL`.
const LEADING: &str = "SELECT i.id FROM instances i WHERE i.work_id IN (
       SELECT c.work_id FROM contributions c JOIN authority_nodes n ON n.agent_id = c.agent_id
       JOIN authority_relations r ON r.source = n.id WHERE ?1 IS NULL OR r.target = ?1
       UNION
       SELECT s.work_id FROM work_subjects s JOIN authority_nodes n ON n.subject_id = s.subject_id
       JOIN authority_relations r ON r.source = n.id WHERE ?1 IS NULL OR r.target = ?1)
     ORDER BY i.id";

/// The Instances of the Works that name the agent `?1` or the subject `?2`.
const NAMING: &str = "SELECT i.id FROM instances i WHERE i.work_id IN (
       SELECT work_id FROM contributions WHERE agent_id = ?1
       UNION SELECT work_id FROM work_subjects WHERE subject_id = ?2)
     ORDER BY i.id";

/// An authority by every number it has: its record, its agent and its subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Numbers {
    node: Option<i64>,
    agent: Option<i64>,
    subject: Option<i64>,
}

/// The numbers of `authority`, with those of its record when it has one.
pub(crate) fn numbers(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Numbers> {
    let (sql, id, alone) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT id, agent_id, subject_id FROM authority_nodes WHERE agent_id = ?1",
            id.0,
            (Some(id.0), None),
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT id, agent_id, subject_id FROM authority_nodes WHERE subject_id = ?1",
            id.0,
            (None, Some(id.0)),
        ),
    };
    let recorded = connection
        .prepare_cached(sql)?
        .query_row([id], |row| {
            Ok(Numbers {
                node: row.get(0)?,
                agent: row.get(1)?,
                subject: row.get(2)?,
            })
        })
        .optional()?;
    Ok(recorded.unwrap_or(Numbers {
        node: None,
        agent: alone.0,
        subject: alone.1,
    }))
}

impl Numbers {
    /// The authority: its agent when `agents` are asked for, or when it has no subject.
    fn authority(self, agents: bool) -> Option<LinkedAuthority> {
        let agent = self.agent.map(|id| LinkedAuthority::Agent(AgentId(id)));
        let subject = self
            .subject
            .map(|id| LinkedAuthority::Subject(SubjectId(id)));
        if agents {
            agent.or(subject)
        } else {
            subject.or(agent)
        }
    }

    /// Its agent and its subject.
    pub(crate) const fn both(self) -> (Option<i64>, Option<i64>) {
        (self.agent, self.subject)
    }

    fn same(self, other: Self) -> bool {
        (self.agent, self.subject) == (other.agent, other.subject)
    }
}

/// The authorities `sql` leads to, by heading: one past the limit, when there are more, for
/// the page to say so.
fn leads(
    connection: &Connection,
    sql: &'static str,
    from: Numbers,
    agents: bool,
) -> rusqlite::Result<Vec<(Numbers, Relative)>> {
    let limit = i64::try_from(MAX_RELATIVES + 1).unwrap_or(i64::MAX);
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(params![from.node, from.agent, from.subject, limit])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let mut led = Numbers {
            node: None,
            agent: row.get(0)?,
            subject: row.get(1)?,
        };
        let Some(authority) = led.authority(agents) else {
            continue;
        };
        led.node = numbers(connection, authority)?.node;
        found.push((
            led,
            Relative {
                authority,
                heading: row.get(2)?,
            },
        ));
    }
    Ok(found)
}

/// The relations of `authority`: broader, narrower and related, each by heading.
pub(crate) fn all(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<(AuthorityRelation, Relative)>> {
    let from = numbers(connection, authority)?;
    let agents = matches!(authority, LinkedAuthority::Agent(_));
    let mut found = Vec::new();
    for (relation, sql) in [
        (AuthorityRelation::Broader, BROADER),
        (AuthorityRelation::Narrower, NARROWER),
        (AuthorityRelation::Related, RELATED),
    ] {
        let led = leads(connection, sql, from, agents)?;
        found.extend(led.into_iter().map(|(_, relative)| (relation, relative)));
    }
    Ok(found)
}

/// The shortest way up from `start` to `end`, both left in; `None` when `start` is not
/// below it. Each authority is read once, so a circle in the records ends it.
pub(crate) fn way_up(
    connection: &Connection,
    start: LinkedAuthority,
    end: LinkedAuthority,
) -> rusqlite::Result<Option<Vec<LinkedAuthority>>> {
    let end = numbers(connection, end)?;
    // Each authority reached, with the place of the one it was reached from.
    let mut reached: Vec<(Numbers, LinkedAuthority, Option<usize>)> =
        vec![(numbers(connection, start)?, start, None)];
    let mut at = 0;
    while let Some((here, ..)) = reached.get(at).copied() {
        for (above, relative) in leads(connection, BROADER, here, true)? {
            if above.same(end) {
                let mut way = vec![relative.authority];
                let mut back = Some(at);
                while let Some((_, one, from)) = back.and_then(|place| reached.get(place)) {
                    way.push(*one);
                    back = *from;
                }
                way.reverse();
                return Ok(Some(way));
            }
            if !reached.iter().any(|(seen, ..)| seen.same(above)) {
                reached.push((above, relative.authority, Some(at)));
            }
        }
        at += 1;
    }
    Ok(None)
}

/// Every way from a term with none broader down to `node`, without it. A term already on
/// the way ends it, so a circle in the records is read once. Also whether there are more
/// ways than are read.
fn paths(
    connection: &Connection,
    node: Numbers,
    agents: bool,
) -> rusqlite::Result<(Vec<Vec<Relative>>, bool)> {
    let mut finished = Vec::new();
    // Each way as read, from the bottom up, with the record it has come to.
    let mut open: Vec<(Numbers, Vec<(Numbers, Relative)>)> = vec![(node, Vec::new())];
    while let Some((at, way)) = open.pop() {
        if finished.len() >= MAX_PATHS {
            return Ok((finished, true));
        }
        let mut above = if way.len() < MAX_DEPTH {
            leads(connection, BROADER, at, agents)?
        } else {
            Vec::new()
        };
        above.retain(|(one, _)| !one.same(node) && !way.iter().any(|(seen, _)| seen.same(*one)));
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
    let node = numbers(connection, authority)?;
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
    again(tx, None)?;
    for authority in crate::authority_own_relations::related(tx.connection())? {
        naming_again(tx, authority)?;
    }
    Ok(())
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
    if let Some(node) = numbers(connection, authority)?.node {
        again(tx, Some(node))?;
    }
    for relation in crate::authority_own_relations::of(connection, authority)? {
        naming_again(tx, relation.other)?;
    }
    Ok(())
}

/// Queues again the records that name `authority`, whose relations changed, when a search
/// finds them by where it leads.
pub(crate) fn relations_changed(
    tx: &WriteTx<'_>,
    authority: LinkedAuthority,
) -> Result<(), StoreError> {
    if searched(tx.connection())? {
        naming_again(tx, authority)?;
    }
    Ok(())
}

fn naming_again(tx: &WriteTx<'_>, authority: LinkedAuthority) -> Result<(), StoreError> {
    let connection = tx.connection();
    let named = numbers(connection, authority)?;
    let instances: Vec<i64> = connection
        .prepare_cached(NAMING)?
        .query_map(params![named.agent, named.subject], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for instance in instances {
        crate::catalog::reindex(tx, InstanceId(instance))?;
    }
    Ok(())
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
