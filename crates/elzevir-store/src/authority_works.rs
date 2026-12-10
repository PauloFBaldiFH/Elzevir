// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works that name an agent or a subject, for its Works dialog
//! (docs/specs/catalog/authorities.md, items 28 to 32).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_works::{AuthorityWork, AuthorityWorks, MAX_SHOWN_WORKS};
use elzevir_app::listing::sort_key;
use elzevir_domain::catalog::{HubId, WorkId};
use rusqlite::{Connection, OptionalExtension, params};

/// `?1` the authority: the Works that name it, each once, with their titles.
const AGENT_WORKS: &str = "SELECT w.id, w.title FROM works w
     WHERE w.id IN (SELECT work_id FROM contributions WHERE agent_id = ?1)";
const SUBJECT_WORKS: &str = "SELECT w.id, w.title FROM works w
     WHERE w.id IN (SELECT work_id FROM work_subjects WHERE subject_id = ?1)";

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
    // Every title is read to sort them as the listing does; a title is short, and even a
    // subject of thousands of Works reads in one pass.
    let mut titled: Vec<(String, i64)> = c
        .prepare_cached(sql)?
        .query_map(params![id], |row| {
            Ok((sort_key(&row.get::<_, String>(1)?), row.get(0)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let total = titled.len();
    titled.sort_unstable();
    let shown: Vec<WorkId> = titled
        .into_iter()
        .take(MAX_SHOWN_WORKS)
        .map(|(_, work)| WorkId(work))
        .collect();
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

fn first_date(c: &Connection, work: WorkId) -> rusqlite::Result<Option<String>> {
    c.prepare_cached(
        "SELECT date FROM instances WHERE work_id = ?1 AND trim(coalesce(date, '')) <> ''
         ORDER BY id LIMIT 1",
    )?
    .query_row(params![work.0], |row| row.get(0))
    .optional()
}

fn hub(c: &Connection, work: WorkId) -> rusqlite::Result<Option<(HubId, String)>> {
    c.prepare_cached(
        "SELECT h.id, h.title FROM works w JOIN hubs h ON h.id = w.hub_id WHERE w.id = ?1",
    )?
    .query_row(params![work.0], |row| Ok((HubId(row.get(0)?), row.get(1)?)))
    .optional()
}
