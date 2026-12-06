// SPDX-License-Identifier: GPL-3.0-or-later
//! Agents and subjects by the start of their name (docs/specs/catalog/editing.md, items 33
//! to 37).

use elzevir_app::catalog::{AuthorityLink, CatalogReadError};
use elzevir_app::suggestions::{AgentSuggestion, AuthoritySuggestions, SubjectSuggestion};
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use rusqlite::{Connection, params};

use crate::ElzevirStore;
use crate::catalog::ReadFailure;

impl AuthoritySuggestions for ElzevirStore {
    fn agents(&self, prefix: &str, limit: usize) -> Result<Vec<AgentSuggestion>, CatalogReadError> {
        self.readers()
            .read(|c| agents(c, prefix, limit))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn subjects(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<SubjectSuggestion>, CatalogReadError> {
        self.readers()
            .read(|c| subjects(c, prefix, limit))
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// `prefix` as a `LIKE` pattern: its own `%`, `_` and `\\` match only themselves.
fn starts_with(prefix: &str) -> String {
    let mut pattern = String::with_capacity(prefix.len() + 1);
    for character in prefix.chars() {
        if matches!(character, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

fn limit_of(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// The links an identity holds (`catalog::heading_identity`): none for a local heading.
fn identity_links(identity: &str) -> Vec<AuthorityLink> {
    if identity.is_empty() {
        return Vec::new();
    }
    // An identity this build cannot read only loses the source shown in the list.
    serde_json::from_str::<(Option<String>, Vec<AuthorityLink>)>(identity)
        .map(|(_, links)| links)
        .unwrap_or_default()
}

fn agents(c: &Connection, prefix: &str, limit: usize) -> Result<Vec<AgentSuggestion>, ReadFailure> {
    // LIKE ignores ASCII case, and the NOCASE index of migration 10 serves it. The Works
    // are counted for the page found only; homonyms there come in most Works first.
    let mut statement = c.prepare_cached(
        "WITH found AS (
           SELECT id, heading, kind, identity FROM agents WHERE heading LIKE ?1 ESCAPE '\\'
           OR id IN (SELECT n.agent_id FROM authority_variants v JOIN authority_nodes n ON n.id=v.node_id
                     WHERE v.heading LIKE ?1 ESCAPE '\\' AND n.agent_id IS NOT NULL)
           -- A merge's variant forms find the agent kept (authority-merge.md, item 9).
           OR id IN (SELECT agent_id FROM agent_variants WHERE heading LIKE ?1 ESCAPE '\\')
           ORDER BY heading COLLATE NOCASE, kind LIMIT ?2)
         SELECT id, heading, kind, identity,
                (SELECT count(DISTINCT work_id) FROM contributions WHERE agent_id = found.id) AS works
         FROM found ORDER BY heading COLLATE NOCASE, works DESC, kind, id",
    )?;
    let rows = statement.query_map(params![starts_with(prefix), limit_of(limit)], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, u8>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    rows.map(|row| {
        let (id, heading, kind, identity, works) = row?;
        let kind = AgentKind::from_code(kind).ok_or(ReadFailure::UnknownCode {
            what: "agent kind",
            code: kind,
        })?;
        Ok(AgentSuggestion {
            id: AgentId(id),
            heading,
            kind,
            links: identity_links(&identity),
            works: u64::try_from(works).unwrap_or(0),
        })
    })
    .collect()
}

fn subjects(
    c: &Connection,
    prefix: &str,
    limit: usize,
) -> Result<Vec<SubjectSuggestion>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "WITH found AS (
           SELECT subjects.id, subjects.heading, subjects.kind, terms.code AS thesaurus,
                  subjects.identity, subjects.subdivisions FROM subjects
           LEFT JOIN terms ON terms.id = subjects.thesaurus
           WHERE (subjects.heading LIKE ?1 ESCAPE '\\'
             OR subjects.id IN (SELECT n.subject_id FROM authority_variants v JOIN authority_nodes n ON n.id=v.node_id
                                WHERE v.heading LIKE ?1 ESCAPE '\\')
             OR subjects.id IN (SELECT subject_id FROM subject_variants
                                WHERE heading LIKE ?1 ESCAPE '\\'))
             -- An uncontrolled term is no heading to choose (local-subjects.md, item 13).
             AND subjects.uncontrolled = 0
           ORDER BY subjects.heading COLLATE NOCASE, subjects.kind LIMIT ?2)
         SELECT id, heading, kind, thesaurus, identity,
                (SELECT count(DISTINCT work_id) FROM work_subjects WHERE subject_id = found.id) AS works,
                subdivisions
         FROM found ORDER BY heading COLLATE NOCASE, works DESC, kind, id",
    )?;
    let rows = statement.query_map(params![starts_with(prefix), limit_of(limit)], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, u8>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (id, heading, kind, thesaurus, identity, works, subdivisions) = row?;
        let kind = SubjectKind::from_code(kind).ok_or(ReadFailure::UnknownCode {
            what: "subject kind",
            code: kind,
        })?;
        Ok(SubjectSuggestion {
            id: SubjectId(id),
            heading,
            kind,
            thesaurus,
            subdivisions: crate::catalog::subdivisions_of_column(&subdivisions)?,
            links: identity_links(&identity),
            works: u64::try_from(works).unwrap_or(0),
        })
    })
    .collect()
}
