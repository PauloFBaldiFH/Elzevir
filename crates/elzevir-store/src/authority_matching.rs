// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve a bibliographic occurrence only through a typed, scoped identifier.
use crate::{
    CommandFailed, StoreError,
    catalog::{HeadingSource, refused},
};
use elzevir_app::{
    catalog::{AuthorityLink, CatalogRefusal, NewSubject},
    commands::WriteRefusal,
};
use elzevir_domain::catalog::{AgentKind, AuthorityLinkKind};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(crate) enum Usage<'a> {
    Contributor(AgentKind),
    Subject(&'a NewSubject),
}

const COLUMNS: &str =
    "SELECT n.agent_id,a.kind,n.subject_id,s.kind,s.subdivisions FROM authority_nodes n
    JOIN subjects s ON s.id=n.subject_id LEFT JOIN agents a ON a.id=n.agent_id";

/// The authority of `origin` the heading's links name. A link that is a record's own key
/// names it, and a use the record does not fit is refused. Any other identifier names a
/// record only when no other record carries it and the use fits; when the links disagree,
/// the heading stays as it came (authority-export.md, item 34).
pub(crate) fn resolve(
    c: &Connection,
    source: HeadingSource<'_>,
    usage: Usage<'_>,
    links: &[AuthorityLink],
) -> Result<Option<i64>, CommandFailed<WriteRefusal>> {
    let HeadingSource::Import(Some(origin)) = source else {
        return Ok(None);
    };
    if links.is_empty() {
        return Ok(None);
    }
    let conflict = || {
        refused(CatalogRefusal::ImportConflict(
            "incompatible or ambiguous authority identifiers".into(),
        ))
    };
    let mut by_key = c
        .prepare_cached(&format!(
            "{COLUMNS} JOIN authority_record_keys k ON k.node=n.id
             WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3"
        ))
        .map_err(StoreError::from)?;
    let mut by_identifier = c
        .prepare_cached(&format!(
            "{COLUMNS} WHERE n.id IN (SELECT i.node_id FROM authority_identifiers i
               JOIN authority_nodes claimed ON claimed.id=i.node_id
               WHERE claimed.origin=?1 AND i.kind=?2 AND i.value=?3) LIMIT 2"
        ))
        .map_err(StoreError::from)?;
    let mut keyed = None;
    let mut identified = BTreeSet::new();
    for link in links {
        let control = (link.kind == AuthorityLinkKind::AuthorityRecord)
            .then(|| link.value.strip_prefix('(')?.split_once(')'))
            .flatten();
        if let Some((agency, number)) = control
            && let Some(found) = by_key
                .query_row(params![origin, agency, number], |row| fitting(row, usage))
                .optional()
                .map_err(StoreError::from)?
        {
            let found = found.ok_or_else(conflict)?;
            if keyed.replace(found).is_some_and(|old| old != found) {
                return Err(conflict());
            }
            continue;
        }
        let holders = by_identifier
            .query_map(params![origin, link.kind.code(), link.value], |row| {
                fitting(row, usage)
            })
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(StoreError::from)?;
        if let [Some(found)] = holders.as_slice() {
            identified.insert(*found);
        }
    }
    let agreed = (identified.len() == 1)
        .then(|| identified.first().copied())
        .flatten();
    Ok(keyed.or(agreed))
}

/// The record's agent or subject, when the use is of its kind and subdivisions.
fn fitting(row: &Row<'_>, usage: Usage<'_>) -> Result<Option<i64>, rusqlite::Error> {
    match usage {
        Usage::Contributor(kind) if row.get::<_, Option<u8>>(1)? == Some(kind.code()) => row.get(0),
        Usage::Subject(form)
            if row.get::<_, u8>(3)? == form.kind.code()
                && row.get::<_, String>(4)?
                    == crate::catalog::subdivisions_column(&form.subdivisions) =>
        {
            row.get(2)
        }
        _ => Ok(None),
    }
}
