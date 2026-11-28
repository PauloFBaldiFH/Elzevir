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
use rusqlite::{Connection, params};

#[derive(Clone, Copy)]
pub(crate) enum Usage<'a> {
    Contributor(AgentKind),
    Subject(&'a NewSubject),
}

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
    let mut query=c.prepare_cached("SELECT n.agent_id,a.kind,n.subject_id,s.kind,s.subdivisions FROM authority_nodes n
        JOIN subjects s ON s.id=n.subject_id LEFT JOIN agents a ON a.id=n.agent_id
        WHERE n.id IN (SELECT id FROM authority_nodes WHERE origin=?1 AND agency=?2 AND external_id=?3
            UNION SELECT i.node_id FROM authority_identifiers i JOIN authority_nodes claimed ON claimed.id=i.node_id
                  WHERE claimed.origin=?1 AND i.kind=?4 AND i.value=?5) LIMIT 2").map_err(StoreError::from)?;
    let mut resolved = None;
    for link in links {
        let control = (link.kind == AuthorityLinkKind::AuthorityRecord)
            .then(|| link.value.strip_prefix('(')?.split_once(')'))
            .flatten();
        let mut rows = query
            .query(params![
                origin,
                control.map(|c| c.0),
                control.map(|c| c.1),
                link.kind.code(),
                link.value
            ])
            .map_err(StoreError::from)?;
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let matched = match usage {
                Usage::Contributor(kind)
                    if row.get::<_, Option<u8>>(1).map_err(StoreError::from)?
                        == Some(kind.code()) =>
                {
                    row.get(0)
                }
                Usage::Subject(form)
                    if row.get::<_, u8>(3).map_err(StoreError::from)? == form.kind.code()
                        && row.get::<_, String>(4).map_err(StoreError::from)?
                            == crate::catalog::subdivisions_column(&form.subdivisions) =>
                {
                    row.get(2)
                }
                _ => return Err(conflict()),
            }
            .map_err(StoreError::from)?;
            if resolved.replace(matched).is_some_and(|old| old != matched) {
                return Err(conflict());
            }
        }
    }
    Ok(resolved)
}
