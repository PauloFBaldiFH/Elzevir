// SPDX-License-Identifier: GPL-3.0-or-later
//! Agents and subjects for the authorities' search index (docs/specs/catalog/editing.md,
//! items 61 to 63): the reindex effects of each command and the documents the indexer
//! reads.

use elzevir_app::authority_search::{AuthorityDocument, AuthorityDocuments, REINDEX_AUTHORITY};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::search::SearchError;
use rusqlite::{Connection, OptionalExtension};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the authorities the triggers of `authority_index.sql` noted during this command
/// into reindex effects of the command, and forgets them.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object(class, id) FROM authority_changes ORDER BY class, id",
        rusqlite::params![tx.audit_seq(), REINDEX_AUTHORITY],
    )?;
    connection.execute_cached("DELETE FROM authority_changes", [])?;
    Ok(())
}

/// The statements that read one class's heading, variant forms and usage, by id.
struct Reads {
    heading: &'static str,
    variants: &'static str,
    works: &'static str,
}

const AGENT: Reads = Reads {
    heading: "SELECT heading FROM agents WHERE id = ?1",
    variants: "SELECT heading FROM agent_variants WHERE agent_id = ?1
               UNION ALL SELECT v.heading FROM authority_variants v
                 JOIN authority_nodes n ON n.id = v.node_id WHERE n.agent_id = ?1",
    works: "SELECT count(DISTINCT work_id) FROM authority_uses WHERE agent_id = ?1",
};

const SUBJECT: Reads = Reads {
    // An uncontrolled term is no heading to choose (local-subjects.md, item 13).
    heading: "SELECT heading FROM subjects WHERE id = ?1 AND uncontrolled = 0",
    variants: "SELECT heading FROM subject_variants WHERE subject_id = ?1
               UNION ALL SELECT v.heading FROM authority_variants v
                 JOIN authority_nodes n ON n.id = v.node_id WHERE n.subject_id = ?1",
    works: "SELECT count(DISTINCT work_id) FROM work_subjects WHERE subject_id = ?1",
};

/// The document of one authority, `None` once it is gone or for an uncontrolled term.
fn document(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<AuthorityDocument>> {
    let (reads, id) = match authority {
        LinkedAuthority::Agent(agent) => (&AGENT, agent.0),
        LinkedAuthority::Subject(subject) => (&SUBJECT, subject.0),
    };
    let Some(heading) = connection
        .prepare_cached(reads.heading)?
        .query_row([id], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(None);
    };
    let variants = connection
        .prepare_cached(reads.variants)?
        .query_map([id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let works: i64 = connection
        .prepare_cached(reads.works)?
        .query_row([id], |row| row.get(0))?;
    Ok(Some(AuthorityDocument {
        authority,
        heading,
        variants,
        works: u64::try_from(works).unwrap_or_default(),
    }))
}

impl<H: CommandHandler> AuthorityDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn authority_documents(
        &self,
        authorities: &[LinkedAuthority],
    ) -> Result<Vec<(LinkedAuthority, Option<AuthorityDocument>)>, SearchError> {
        self.readers()
            .read(|c| {
                authorities
                    .iter()
                    .map(|authority| Ok((*authority, document(c, *authority)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
