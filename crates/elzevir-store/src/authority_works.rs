// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works that name an agent or a subject, for its Works dialog
//! (docs/specs/catalog/authorities.md, items 28 to 32).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_works::{AuthorityWork, AuthorityWorks, MAX_SHOWN_WORKS};
use elzevir_domain::catalog::{HubId, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

/// `?1` the authority: the Works that name it, each once, by title as the
/// listing sorts titles.
const AGENT_WORKS: &str = "SELECT w.id FROM works w
     WHERE w.id IN (SELECT work_id FROM authority_uses WHERE agent_id = ?1)
     ORDER BY w.sort_key, w.id";
const SUBJECT_WORKS: &str = "SELECT w.id FROM works w
     WHERE w.id IN (SELECT work_id FROM work_subjects WHERE subject_id = ?1)
     ORDER BY w.sort_key, w.id";

/// The authority and up to [`MAX_SHOWN_WORKS`] Works that name it, by title as the
/// listing sorts titles; `None` when the authority does not exist.
pub(crate) fn works_of(
    c: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Option<AuthorityWorks>> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(agent) => (AGENT_WORKS, agent.0),
        LinkedAuthority::Subject(subject) => (SUBJECT_WORKS, subject.0),
    };
    let ids: Vec<i64> = c
        .prepare_cached(sql)?
        .query_map(params![id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let total = ids.len();
    let shown: Vec<WorkId> = ids.into_iter().take(MAX_SHOWN_WORKS).map(WorkId).collect();
    let Some(read) = crate::authority_unlink::unlinking(c, authority, &shown)? else {
        return Ok(None);
    };
    let works = read
        .works
        .into_iter()
        .map(|work| {
            Ok(AuthorityWork {
                date: first_date(c, work.work)?,
                hub: hub(c, work.work)?,
                work,
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(AuthorityWorks {
        kind: read.kind,
        heading: read.heading,
        total,
        works,
    }))
}

pub(crate) fn first_date(c: &Connection, work: WorkId) -> rusqlite::Result<Option<String>> {
    c.prepare_cached(
        "SELECT date FROM instances WHERE work_id = ?1 AND trim(coalesce(date, '')) <> ''
         ORDER BY id LIMIT 1",
    )?
    .query_row(params![work.0], |row| row.get(0))
    .optional()
}

fn hub(c: &Connection, work: WorkId) -> rusqlite::Result<Option<HubId>> {
    c.prepare_cached("SELECT hub_id FROM works WHERE id = ?1")?
        .query_row(params![work.0], |row| {
            Ok(row.get::<_, Option<i64>>(0)?.map(HubId))
        })
}
