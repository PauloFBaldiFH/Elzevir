// SPDX-License-Identifier: GPL-3.0-or-later
//! A name the library already changed, when a record brings the old form back
//! (docs/specs/catalog/authorities.md, item 9a).
//!
//! Correcting a name keeps the old one as a variant form. A record imported later with the
//! old form names the same authority, as long as nothing says otherwise.

use elzevir_app::catalog::{NewContribution, NewSubject};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::catalog::HeadingSource;

/// The statements of one class of authority.
struct Class {
    /// Whether an authority of the kind has the name as its heading.
    adopted: &'static str,
    /// The authorities of the kind that have it as a variant form of their own, two at most.
    varied: &'static str,
    /// Whether the record of another authority of the kind has it as a variant form.
    recorded: &'static str,
}

const AGENT: Class = Class {
    adopted: "SELECT EXISTS (SELECT 1 FROM agents WHERE kind = ?1 AND heading = ?2)",
    varied: "SELECT DISTINCT a.id FROM agent_variants v JOIN agents a ON a.id = v.agent_id
             WHERE v.heading = ?2 COLLATE NOCASE AND v.heading = ?2 AND a.kind = ?1 LIMIT 2",
    recorded: "SELECT EXISTS (SELECT 1 FROM authority_variants v
                   JOIN authority_nodes n ON n.id = v.node_id
                   JOIN agents a ON a.id = n.agent_id
                   WHERE v.heading = ?2 AND a.kind = ?1 AND a.id <> ?3)",
};

const SUBJECT: Class = Class {
    adopted: "SELECT EXISTS (SELECT 1 FROM subjects WHERE kind = ?1 AND heading = ?2)",
    varied: "SELECT DISTINCT s.id FROM subject_variants v JOIN subjects s ON s.id = v.subject_id
             WHERE v.heading = ?2 COLLATE NOCASE AND v.heading = ?2 AND s.kind = ?1 LIMIT 2",
    recorded: "SELECT EXISTS (SELECT 1 FROM authority_variants v
                   JOIN authority_nodes n ON n.id = v.node_id
                   JOIN subjects s ON s.id = n.subject_id
                   WHERE v.heading = ?2 AND s.kind = ?1 AND s.id <> ?3)",
};

impl Class {
    /// The one authority of `kind` that `heading` is only a variant form of.
    fn only(
        &self,
        connection: &Connection,
        kind: u8,
        heading: &str,
    ) -> Result<Option<i64>, StoreError> {
        let varied: Vec<i64> = connection
            .prepare_cached(self.varied)?
            .query_map(params![kind, heading], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let [only] = varied.as_slice() else {
            return Ok(None);
        };
        let ask = |sql: &'static str, values: &[&dyn rusqlite::ToSql]| {
            connection
                .query_row_cached(sql, values, |row| row.get::<_, bool>(0))
                .optional()
                .map(|found| found.unwrap_or_default())
        };
        // A name in use says itself which authority it is.
        if ask(self.adopted, params![kind, heading])?
            || ask(self.recorded, params![kind, heading, only])?
        {
            return Ok(None);
        }
        Ok(Some(*only))
    }
}

/// The agent a contribution imported under a name the library changed is of. A name with an
/// identifier is told apart by the identifier, and one typed here is what its cataloger
/// wrote.
pub(crate) fn agent(
    connection: &Connection,
    origin: HeadingSource<'_>,
    contribution: &NewContribution,
) -> Result<Option<i64>, StoreError> {
    if !matches!(origin, HeadingSource::Import(_)) || !contribution.identifiers.is_empty() {
        return Ok(None);
    }
    AGENT.only(connection, contribution.kind.code(), &contribution.heading)
}

/// The same of a subject.
pub(crate) fn subject(
    connection: &Connection,
    origin: HeadingSource<'_>,
    subject: &NewSubject,
) -> Result<Option<i64>, StoreError> {
    if !matches!(origin, HeadingSource::Import(_)) || !subject.identifiers.is_empty() {
        return Ok(None);
    }
    SUBJECT.only(connection, subject.kind.code(), &subject.heading)
}
