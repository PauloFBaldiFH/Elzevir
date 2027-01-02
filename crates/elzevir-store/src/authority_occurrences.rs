// SPDX-License-Identifier: GPL-3.0-or-later
//! Reviewed reconciliation of existing bibliographic occurrences from the same installation.
use crate::{
    StoreError, WriteTx,
    catalog::{record_changed, subdivisions_column},
};
use elzevir_app::{
    catalog::AuthorityLink,
    import::{
        authority::{ControlKey, Unit},
        independent::Reconciliation,
    },
};
use elzevir_domain::catalog::{AuthorityLinkKind, InstanceId};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Native versions and positions form part of the review token.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Serialize)]
pub(crate) struct Occurrence {
    pub(crate) subject: bool,
    pub(crate) work: i64,
    pub(crate) position: i64,
    pub(crate) previous: i64,
    pub(crate) version: i64,
    pub(crate) heading_version: i64,
}

// A merge can move a native authority record onto a heading that still has
// its two-part import identity. Only unbound headings can enter either query.
const CONTRIBUTIONS: &str = "SELECT c.work_id,c.position,c.agent_id,w.row_version,a.row_version,a.identity,a.kind,''
    FROM contribution_identifiers i JOIN contributions c ON c.work_id=i.work_id AND c.position=i.contribution
    JOIN works w ON w.id=c.work_id JOIN agents a ON a.id=c.agent_id
    WHERE NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id=a.id)
    AND json_valid(a.identity) AND json_array_length(a.identity)=2 AND json_extract(a.identity,'$[0]')=?1";
const SUBJECTS: &str = "SELECT c.work_id,c.position,c.subject_id,w.row_version,a.row_version,a.identity,a.kind,a.subdivisions
    FROM subject_identifiers i JOIN work_subjects c ON c.work_id=i.work_id AND c.position=i.subject
    JOIN works w ON w.id=c.work_id JOIN subjects a ON a.id=c.subject_id
    WHERE NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id=a.id)
    AND json_valid(a.identity) AND json_array_length(a.identity)=2 AND json_extract(a.identity,'$[0]')=?1";

/// An identifier of the record and whether a use it does not fit stops the review: one of
/// the fields `024` and `035` never does (authority-export.md, item 34).
struct Accepted {
    link: AuthorityLink,
    strict: bool,
}

/// What names the record of `unit`: its key, the identifiers of its form and those of its
/// fields, without the ones another record carries too.
fn accepted(
    c: &Connection,
    origin: &str,
    (key, node): (&ControlKey, Option<i64>),
    unit: &Unit,
    shared: &BTreeSet<(u8, &str)>,
) -> Result<Vec<Accepted>, rusqlite::Error> {
    let mut taken = c.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM authority_identifiers i JOIN authority_nodes n ON n.id=i.node_id
           WHERE n.origin=?1 AND n.id IS NOT ?2 AND i.kind=?3 AND i.value=?4)
         OR ?3=1 AND EXISTS(SELECT 1 FROM authority_record_keys k
           WHERE k.origin=?1 AND k.node IS NOT ?2 AND '('||k.agency||')'||k.external_id=?4)",
    )?;
    let form = unit.authorized.identifiers.iter().map(|link| (link, true));
    let fields = unit.further_identifiers();
    let mut accepted = Vec::new();
    for (link, strict) in form.chain(fields.into_iter().map(|link| (link, false))) {
        let code = link.kind.code();
        if !shared.contains(&(code, link.value.as_str()))
            && !taken.query_row(params![origin, node, code, link.value], |r| r.get(0))?
        {
            let link = link.clone();
            accepted.push(Accepted { link, strict });
        }
    }
    accepted.push(Accepted {
        link: AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: key.qualified(),
        },
        strict: true,
    });
    Ok(accepted)
}

pub(crate) fn find(
    c: &Connection,
    origin: &str,
    record: (&ControlKey, Option<i64>),
    unit: &Unit,
    shared: &BTreeSet<(u8, &str)>,
    budget: &mut usize,
) -> Result<BTreeSet<Occurrence>, String> {
    let unavailable = |_: rusqlite::Error| "cannot review previous occurrences";
    let accepted = accepted(c, origin, record, unit, shared).map_err(unavailable)?;
    let mut results = BTreeSet::new();
    for (subject, sql) in [(false, CONTRIBUTIONS), (true, SUBJECTS)] {
        let mut query = c
            .prepare_cached(&format!("{sql} AND i.kind=?2 AND i.value=?3 LIMIT 16385"))
            .map_err(unavailable)?;
        let expected = if subject {
            Some(unit.authorized.kind.code())
        } else {
            unit.authorized
                .kind
                .agent()
                .filter(|_| !unit.compound)
                .map(elzevir_domain::catalog::AgentKind::code)
        };
        for Accepted { link, strict } in &accepted {
            let mut rows = query
                .query(params![origin, link.kind.code(), link.value])
                .map_err(unavailable)?;
            while let Some(row) = rows.next().map_err(unavailable)? {
                let kind: u8 = row.get(6).map_err(unavailable)?;
                let identity: String = row.get(5).map_err(unavailable)?;
                let (_, others): (String, Vec<AuthorityLink>) =
                    serde_json::from_str(&identity).map_err(|_| "ambiguous previous occurrence")?;
                let fits = expected == Some(kind)
                    && others.iter().all(|x| accepted.iter().any(|a| a.link == *x))
                    && (!subject
                        || row.get::<_, String>(7).map_err(unavailable)?
                            == subdivisions_column(&unit.authorized.subdivisions));
                let occurrence = Occurrence {
                    subject,
                    work: row.get(0).map_err(unavailable)?,
                    position: row.get(1).map_err(unavailable)?,
                    previous: row.get(2).map_err(unavailable)?,
                    version: row.get(3).map_err(unavailable)?,
                    heading_version: row.get(4).map_err(unavailable)?,
                };
                let edited = occurrence.heading_version != 1;
                if !strict && (!fits || edited) {
                    continue;
                }
                if !fits {
                    return Err("previous occurrence requires explicit reconciliation".into());
                }
                if edited {
                    return Err("previous heading was edited locally".into());
                }
                if results.insert(occurrence) {
                    *budget = budget
                        .checked_sub(1)
                        .ok_or("authority occurrence review limit exceeded")?;
                }
            }
        }
    }
    Ok(results)
}

/// Each identified occurrence has one first identifier. Use the same origin and
/// two-part identity as `find`, excluding headings already bound to native nodes.
pub(crate) fn reconciliation<'a>(
    c: &Connection,
    origin: &str,
    links: impl Iterator<Item = &'a Occurrence>,
) -> Result<Reconciliation, String> {
    let mut linked_contributions = 0;
    let mut linked_subjects = 0;
    for link in links {
        if link.subject {
            linked_subjects += 1;
        } else {
            linked_contributions += 1;
        }
    }
    let pending = |sql: &str, linked| {
        let count = format!("SELECT count(*) FROM ({sql} AND i.position=0)");
        let total: i64 = c
            .query_row(&count, [origin], |row| row.get(0))
            .map_err(|_| "cannot count previous occurrences")?;
        usize::try_from(total)
            .map_err(|_| "authority occurrence count out of range")?
            .checked_sub(linked)
            .ok_or("inconsistent authority occurrence counts")
    };
    let pending_contributions = pending(CONTRIBUTIONS, linked_contributions)?;
    let pending_subjects = pending(SUBJECTS, linked_subjects)?;
    Ok(Reconciliation {
        linked_contributions,
        linked_subjects,
        pending_contributions,
        pending_subjects,
        local_references: None,
    })
}

pub(crate) fn apply(tx: &WriteTx<'_>, links: &BTreeMap<Occurrence, i64>) -> Result<(), StoreError> {
    let c = tx.connection();
    let mut works = BTreeSet::new();
    for (occurrence, node) in links {
        let query = if occurrence.subject {
            "UPDATE work_subjects SET subject_id=(SELECT subject_id FROM authority_nodes WHERE id=?1) WHERE work_id=?2 AND position=?3"
        } else {
            "UPDATE contributions SET agent_id=(SELECT agent_id FROM authority_nodes WHERE id=?1) WHERE work_id=?2 AND position=?3"
        };
        c.execute(query, params![node, occurrence.work, occurrence.position])?;
        works.insert(occurrence.work);
    }
    let mut instances =
        c.prepare_cached("SELECT id FROM instances WHERE work_id=?1 ORDER BY id")?;
    for work in works {
        c.execute(
            "UPDATE works SET row_version=row_version+1 WHERE id=?1",
            [work],
        )?;
        for instance in instances.query_map([work], |r| r.get(0))? {
            record_changed(tx, InstanceId(instance?))?;
        }
    }
    Ok(())
}
