// SPDX-License-Identifier: GPL-3.0-or-later
//! Reviewed reconciliation of existing bibliographic occurrences from the same installation.
use crate::{
    StoreError, WriteTx,
    catalog::{record_changed, subdivisions_column},
};
use elzevir_app::{
    catalog::AuthorityLink,
    import::authority::{ControlKey, Unit},
};
use elzevir_domain::catalog::{AuthorityLinkKind, InstanceId};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Native versions and positions form part of the review token.
#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Serialize)]
pub(crate) struct Occurrence {
    subject: bool,
    work: i64,
    position: i64,
    previous: i64,
    version: i64,
    heading_version: i64,
}

const CONTRIBUTIONS:&str="SELECT c.work_id,c.position,c.agent_id,w.row_version,a.row_version,a.identity,a.kind,''
    FROM contribution_identifiers i JOIN contributions c ON c.work_id=i.work_id AND c.position=i.contribution
    JOIN works w ON w.id=c.work_id JOIN agents a ON a.id=c.agent_id
    WHERE i.kind=?1 AND i.value=?2 AND json_valid(a.identity) AND json_array_length(a.identity)=2 AND json_extract(a.identity,'$[0]')=?3 LIMIT 16385";
const SUBJECTS:&str="SELECT c.work_id,c.position,c.subject_id,w.row_version,a.row_version,a.identity,a.kind,a.subdivisions
    FROM subject_identifiers i JOIN work_subjects c ON c.work_id=i.work_id AND c.position=i.subject
    JOIN works w ON w.id=c.work_id JOIN subjects a ON a.id=c.subject_id
    WHERE i.kind=?1 AND i.value=?2 AND json_valid(a.identity) AND json_array_length(a.identity)=2 AND json_extract(a.identity,'$[0]')=?3 LIMIT 16385";

pub(crate) fn find(
    c: &Connection,
    origin: &str,
    key: &ControlKey,
    unit: &Unit,
    budget: &mut usize,
) -> Result<BTreeSet<Occurrence>, String> {
    let mut accepted = unit.authorized.identifiers.clone();
    accepted.push(AuthorityLink {
        kind: AuthorityLinkKind::AuthorityRecord,
        value: format!("({}){}", key.agency, key.number),
    });
    let mut results = BTreeSet::new();
    let unavailable = |_: rusqlite::Error| "cannot review previous occurrences";
    for (subject, sql) in [(false, CONTRIBUTIONS), (true, SUBJECTS)] {
        let mut query = c.prepare_cached(sql).map_err(unavailable)?;
        for link in &accepted {
            let mut rows = query
                .query(params![link.kind.code(), link.value, origin])
                .map_err(unavailable)?;
            while let Some(row) = rows.next().map_err(unavailable)? {
                let kind: u8 = row.get(6).map_err(unavailable)?;
                let identity: String = row.get(5).map_err(unavailable)?;
                let (_, others): (String, Vec<AuthorityLink>) =
                    serde_json::from_str(&identity).map_err(|_| "ambiguous previous occurrence")?;
                let expected = if subject {
                    Some(unit.authorized.kind.code())
                } else {
                    unit.authorized
                        .kind
                        .agent()
                        .filter(|_| !unit.compound)
                        .map(elzevir_domain::catalog::AgentKind::code)
                };
                if expected != Some(kind)
                    || !others.iter().all(|x| accepted.contains(x))
                    || subject
                        && row.get::<_, String>(7).map_err(unavailable)?
                            != subdivisions_column(&unit.authorized.subdivisions)
                {
                    return Err("previous occurrence requires explicit reconciliation".into());
                }
                let occurrence = Occurrence {
                    subject,
                    work: row.get(0).map_err(unavailable)?,
                    position: row.get(1).map_err(unavailable)?,
                    previous: row.get(2).map_err(unavailable)?,
                    version: row.get(3).map_err(unavailable)?,
                    heading_version: row.get(4).map_err(unavailable)?,
                };
                if occurrence.heading_version != 1 {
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
