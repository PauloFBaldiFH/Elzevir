// SPDX-License-Identifier: GPL-3.0-or-later
//! Reconcile explicitly bound local references with native, position-specific links.
use super::{Observed, Occurrence, UNAVAILABLE, digest, fingerprint};
use elzevir_app::{
    import::{
        authority::Document,
        independent::{LocalReferenceReview, Reconciliation},
    },
    marc_mapping::LocalOccurrence,
};
use rusqlite::{Connection, params};

const CHANGED: &str = "local authority occurrence requires explicit reconciliation";

struct Work {
    id: i64,
    version: i64,
    shared: bool,
}

pub(super) fn review(
    c: &Connection,
    origin: &str,
    doc: &Document,
    (family, marker): (&str, &[u8]),
    states: &mut [Observed<'_>],
    budget: &mut usize,
    totals: &mut Reconciliation,
) -> Result<String, String> {
    // Bound the entire scan, including sources rejected by the binary prefilter.
    let bounded: bool = c
        .query_row(
            "SELECT count(*)=count(s.record) AND count(*)<=100000 AND coalesce(sum(length(s.record)),0)<=536870912
         FROM original_records o LEFT JOIN source_records s USING(instance_id)
         WHERE o.origin=?1 AND o.family=?2",
            [origin, family],
            |r| r.get(0),
        )
        .map_err(|_| UNAVAILABLE)?;
    if !bounded {
        return Err("incomplete or oversized local authority source review".into());
    }
    let mut query = c
        .prepare(
            "SELECT i.id,w.id,w.row_version,s.record,
         EXISTS(SELECT 1 FROM instances j WHERE j.work_id=w.id AND j.id<>i.id)
         FROM original_records o JOIN source_records s USING(instance_id)
         JOIN instances i ON i.id=o.instance_id JOIN works w ON w.id=i.work_id
         WHERE o.origin=?1 AND o.family=?2 AND instr(s.record,?3)>0 ORDER BY i.id",
        )
        .map_err(|_| UNAVAILABLE)?;
    let records = query
        .query_map(params![origin, family, marker], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Work {
                    id: r.get(1)?,
                    version: r.get(2)?,
                    shared: r.get(4)?,
                },
                r.get::<_, Vec<u8>>(3)?,
            ))
        })
        .map_err(|_| UNAVAILABLE)?;
    let mut counts = LocalReferenceReview::default();
    let mut evidence = Vec::new();
    for record in records {
        let (instance, work, source) = record.map_err(|_| UNAVAILABLE)?;
        let fields = doc.local_occurrences(&source)?;
        if fields.is_empty() {
            continue;
        }
        let mut observations = Vec::new();
        for field in fields {
            *budget = budget
                .checked_sub(1)
                .ok_or("authority occurrence review limit exceeded")?;
            let Some(target) = field.target else {
                counts.missing += 1;
                continue;
            };
            let state = states.get_mut(target).ok_or(CHANGED)?;
            let (occurrence, node) = native(c, &work, &field)?;
            observations.push((occurrence, node, target));
            if node.is_some() {
                if node != state.id {
                    return Err(CHANGED.into());
                }
                counts.already_linked += 1;
                continue;
            }
            if field.identified && !state.occurrences.contains(&occurrence) {
                return Err("conflicting typed and local authority references".into());
            }
            counts.linked += 1;
            if state.occurrences.insert(occurrence) {
                if field.subject {
                    totals.linked_subjects += 1;
                } else {
                    totals.linked_contributions += 1;
                }
            }
        }
        evidence.push((
            instance,
            work.id,
            work.version,
            digest(&source),
            observations,
        ));
    }
    totals.local_references = Some(counts);
    fingerprint(&evidence).map_err(|_| UNAVAILABLE.into())
}

fn native(
    c: &Connection,
    work: &Work,
    field: &LocalOccurrence,
) -> Result<(Occurrence, Option<i64>), String> {
    if work.shared {
        return Err(CHANGED.into());
    }
    let sql = if field.subject {
        "SELECT a.id,a.row_version,a.heading,a.kind,n.id FROM work_subjects c
         JOIN subjects a ON a.id=c.subject_id LEFT JOIN authority_nodes n ON n.subject_id=a.id
         WHERE c.work_id=?1 AND c.position=?2"
    } else {
        "SELECT a.id,a.row_version,a.heading,a.kind,n.id FROM contributions c
         JOIN agents a ON a.id=c.agent_id LEFT JOIN authority_nodes n ON n.agent_id=a.id
         WHERE c.work_id=?1 AND c.position=?2"
    };
    let position = i64::try_from(field.position).map_err(|_| CHANGED)?;
    let (previous, heading_version, heading, kind, node) = c
        .prepare_cached(sql)
        .map_err(|_| UNAVAILABLE)?
        .query_row(params![work.id, position], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u8>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })
        .map_err(|_| CHANGED)?;
    if kind != field.kind
        || node.is_none() && (work.version != 1 || heading_version != 1 || heading != field.heading)
    {
        return Err(CHANGED.into());
    }
    Ok((
        Occurrence {
            subject: field.subject,
            work: work.id,
            position,
            previous,
            version: work.version,
            heading_version,
        },
        node,
    ))
}
