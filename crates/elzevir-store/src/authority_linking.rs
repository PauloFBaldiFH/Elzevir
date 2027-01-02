// SPDX-License-Identifier: GPL-3.0-or-later
//! What linking headings to authority records compares, and
//! `catalog.link_to_authority_records` (docs/specs/catalog/authority-merge.md, items 29 to
//! 34).

use std::collections::BTreeMap;

use elzevir_app::authority_linking::{Candidate, LinkInput, RecordHeading, RecordLinking};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{AgentId, SubjectId, WorkId};
use elzevir_domain::heading_use::HeadingUse;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// The record authorities of one class: node, authority, kind, heading, version, uses.
const AGENT_RECORDS: &str = "SELECT n.id, a.id, a.kind, a.heading, a.row_version, n.heading_use
                             FROM authority_nodes n JOIN agents a ON a.id = n.agent_id";
const SUBJECT_RECORDS: &str = "SELECT n.id, s.id, s.kind, s.heading, s.row_version, n.heading_use
                               FROM authority_nodes n JOIN subjects s ON s.id = n.subject_id";
/// The candidates of one class: authority, kind, heading, version, Works.
const AGENT_CANDIDATES: &str = "SELECT a.id, a.kind, a.heading, a.row_version,
                                       (SELECT count(DISTINCT work_id) FROM authority_uses c
                                        WHERE c.agent_id = a.id)
                                FROM agents a
                                WHERE NOT EXISTS (SELECT 1 FROM authority_nodes n
                                                  WHERE n.agent_id = a.id)";
const SUBJECT_CANDIDATES: &str = "SELECT s.id, s.kind, s.heading, s.row_version,
                                         (SELECT count(DISTINCT work_id) FROM work_subjects w
                                          WHERE w.subject_id = s.id)
                                  FROM subjects s
                                  WHERE s.uncontrolled = 0
                                    AND NOT EXISTS (SELECT 1 FROM authority_nodes n
                                                    WHERE n.subject_id = s.id)";

const fn linked(agent: bool, id: i64) -> LinkedAuthority {
    if agent {
        LinkedAuthority::Agent(AgentId(id))
    } else {
        LinkedAuthority::Subject(SubjectId(id))
    }
}

/// The records' authorities with their variant forms, and the candidates (item 29). While
/// the library considers the uses of the headings, a record that says another use is left
/// out (authorities.md, item 83).
pub(crate) fn link_input(connection: &Connection) -> Result<LinkInput, rusqlite::Error> {
    let mut variants: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    let mut statement = connection
        .prepare("SELECT node_id, heading FROM authority_variants ORDER BY node_id, position")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))?;
    for row in rows {
        let (node, heading) = row?;
        variants.entry(node).or_default().push(heading);
    }
    let considers = crate::policy::technical_row(connection)?.consider_heading_use == Some(true);
    let mut input = LinkInput::default();
    for (sql, agent) in [(AGENT_RECORDS, true), (SUBJECT_RECORDS, false)] {
        let mut statement = connection.prepare(sql)?;
        let rows = statement.query_map([], |row| {
            let node: i64 = row.get(0)?;
            let uses: Option<u8> = row.get(5)?;
            let fits = uses
                .map(HeadingUse::from_code)
                .is_none_or(|uses| if agent { uses.name } else { uses.subject });
            if considers && !fits {
                return Ok(None);
            }
            Ok(Some(RecordHeading {
                authority: linked(agent, row.get(1)?),
                kind: row.get(2)?,
                heading: row.get(3)?,
                version: row.get(4)?,
                variants: variants.get(&node).cloned().unwrap_or_default(),
            }))
        })?;
        for row in rows {
            input.records.extend(row?);
        }
    }
    for (sql, agent) in [(AGENT_CANDIDATES, true), (SUBJECT_CANDIDATES, false)] {
        let mut statement = connection.prepare(sql)?;
        let rows = statement.query_map([], |row| {
            let works: i64 = row.get(4)?;
            Ok(Candidate {
                authority: linked(agent, row.get(0)?),
                kind: row.get(1)?,
                heading: row.get(2)?,
                version: row.get(3)?,
                works: u64::try_from(works).unwrap_or_default(),
            })
        })?;
        for row in rows {
            input.candidates.push(row?);
        }
    }
    Ok(input)
}

/// An authority's `row_version` and heading, and whether a record names it.
fn read(
    connection: &Connection,
    authority: LinkedAuthority,
) -> Result<Option<(i64, String, bool)>, StoreError> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT row_version, heading,
                    EXISTS (SELECT 1 FROM authority_nodes WHERE agent_id = agents.id)
             FROM agents WHERE id = ?1",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT row_version, heading,
                    EXISTS (SELECT 1 FROM authority_nodes WHERE subject_id = subjects.id)
             FROM subjects WHERE id = ?1",
            id.0,
        ),
    };
    Ok(connection
        .query_row(sql, params![id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?)
}

fn unknown(authority: LinkedAuthority) -> CommandFailed<WriteRefusal> {
    refused(match authority {
        LinkedAuthority::Agent(id) => CatalogRefusal::UnknownAgent(id),
        LinkedAuthority::Subject(id) => CatalogRefusal::UnknownSubject(id),
    })
}

/// The pair a link merges, or `None` when it joins an agent and a subject.
const fn pair(from: LinkedAuthority, into: LinkedAuthority) -> Option<MergedPair> {
    match (from, into) {
        (LinkedAuthority::Agent(from), LinkedAuthority::Agent(into)) => {
            Some(MergedPair::Agents { from, into })
        }
        (LinkedAuthority::Subject(from), LinkedAuthority::Subject(into)) => {
            Some(MergedPair::Subjects { from, into })
        }
        _ => None,
    }
}

/// Checks every link before the first merge, so a refusal writes nothing (item 32).
fn check(
    connection: &Connection,
    linking: &RecordLinking,
) -> Result<Vec<MergedPair>, CommandFailed<WriteRefusal>> {
    let mut pairs = Vec::with_capacity(linking.links.len());
    for link in &linking.links {
        let pair =
            pair(link.from, link.into).ok_or_else(|| refused(CatalogRefusal::MergeKindDiffers))?;
        let (version, heading, recorded) =
            read(connection, link.from)?.ok_or_else(|| unknown(link.from))?;
        if version != link.from_version {
            return Err(refused(CatalogRefusal::Stale {
                read: link.from_version,
                current: version,
            }));
        }
        let (into_version, _, into_recorded) =
            read(connection, link.into)?.ok_or_else(|| unknown(link.into))?;
        // Every link is checked before the first merge gives the record's authority a new
        // version, so all links into it carry the version the plan read.
        if into_version != link.into_version {
            return Err(refused(CatalogRefusal::Stale {
                read: link.into_version,
                current: into_version,
            }));
        }
        if recorded || !into_recorded {
            return Err(refused(CatalogRefusal::LinkTargetChanged(heading)));
        }
        pairs.push(pair);
    }
    Ok(pairs)
}

/// Merges each heading into the authority its record names, all or nothing (items 31 and
/// 32).
pub(crate) fn link_to_records(
    tx: &WriteTx<'_>,
    linking: &RecordLinking,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let pairs = check(connection, linking)?;
    let change = serde_json::json!({ "link_to_authority_records": pairs.len() });
    let batch = crate::authority_unmerge::open_batch(tx, &change, pairs.len())?;
    let mut works: Vec<WorkId> = Vec::new();
    for pair in pairs {
        let current = |authority| -> Result<i64, CommandFailed<WriteRefusal>> {
            Ok(read(connection, authority)?
                .ok_or_else(|| unknown(authority))?
                .0)
        };
        let merge = AuthorityMerge {
            pair,
            from_version: current(pair.from())?,
            into_version: current(pair.into())?,
        };
        if let CatalogOutput::AuthoritiesMerged { works: moved, .. } =
            crate::authority_merge::merge_in_batch(tx, &merge, batch)?
        {
            for work in moved {
                if !works.contains(&work) {
                    works.push(work);
                }
            }
        }
    }
    Ok(CatalogOutput::HeadingsLinked {
        links: linking.links.len(),
        works,
    })
}
