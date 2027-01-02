// SPDX-License-Identifier: GPL-3.0-or-later
//! What renaming an authority changes (docs/specs/catalog/authorities.md, items 42 to 49).
//! The Works are chosen by the statement the save itself uses, so the preview and the save
//! cannot count differently.

use crate::role_said::role_said;
use elzevir_app::authority_impact::{
    AuthorityImpact, IMPACT_SAMPLE, ImpactRole, ImpactRoleName, ImpactScope, ImpactWork,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::listing::sort_key;
use elzevir_domain::catalog::WorkId;
use rusqlite::{Connection, OptionalExtension, params};

/// `?1` an agent: the Works a new heading of it changes, as a contributor, of the Work or of
/// one of its editions, and, when a record joins it to a subject, as that subject.
const AGENT_WORKS: &str = "SELECT work_id FROM authority_uses WHERE agent_id = ?1
     UNION SELECT w.work_id FROM subject_uses w
           JOIN authority_nodes n ON n.subject_id = w.subject_id WHERE n.agent_id = ?1";
/// `?1` a subject: the same the other way round.
const SUBJECT_WORKS: &str = "SELECT work_id FROM subject_uses WHERE subject_id = ?1
     UNION SELECT u.work_id FROM authority_uses u
           JOIN authority_nodes n ON n.agent_id = u.agent_id WHERE n.subject_id = ?1";

/// `?1` an agent: the records of [`AGENT_WORKS`] that name it: every one of a Work that does,
/// and only the editions that do of another (authorities.md, item 94).
pub(crate) const AGENT_RECORDS: &str = "SELECT i.id FROM authority_uses u
           JOIN instances i ON i.work_id = u.work_id AND coalesce(u.instance_id, i.id) = i.id
           WHERE u.agent_id = ?1
     UNION SELECT i.id FROM subject_uses w
           JOIN authority_nodes n ON n.subject_id = w.subject_id
           JOIN instances i ON i.work_id = w.work_id AND coalesce(w.instance_id, i.id) = i.id
           WHERE n.agent_id = ?1";
/// `?1` a subject: the same the other way round.
pub(crate) const SUBJECT_RECORDS: &str = "SELECT i.id FROM subject_uses w
           JOIN instances i ON i.work_id = w.work_id AND coalesce(w.instance_id, i.id) = i.id
           WHERE w.subject_id = ?1
     UNION SELECT i.id FROM authority_uses u
           JOIN authority_nodes n ON n.agent_id = u.agent_id
           JOIN instances i ON i.work_id = u.work_id AND coalesce(u.instance_id, i.id) = i.id
           WHERE n.subject_id = ?1";

/// `?1` an agent: the Works of [`AGENT_WORKS`] that name it themselves, whose forms hold its
/// heading.
pub(crate) const AGENT_OWN_WORKS: &str = "SELECT work_id FROM contributions WHERE agent_id = ?1
     UNION SELECT w.work_id FROM work_subjects w
           JOIN authority_nodes n ON n.subject_id = w.subject_id WHERE n.agent_id = ?1";
/// `?1` a subject: the same the other way round.
pub(crate) const SUBJECT_OWN_WORKS: &str = "SELECT work_id FROM work_subjects WHERE subject_id = ?1
     UNION SELECT c.work_id FROM contributions c
           JOIN authority_nodes n ON n.agent_id = c.agent_id WHERE n.subject_id = ?1";

/// Each Work that names an agent, itself or in one of its editions, with the role (`NULL`
/// without one), for the agents `$join` and `$filter` say.
macro_rules! contributor_roles {
    ($join:literal, $filter:literal) => {
        concat!(
            "SELECT c.work_id, ",
            role_said!("c", "t"),
            ", 0 FROM contributions c LEFT JOIN terms t ON t.id = c.role ",
            $join,
            " WHERE ",
            $filter,
            " UNION SELECT i.work_id, ",
            role_said!("c", "t"),
            ", 0 FROM instance_contributions c JOIN instances i ON i.id = c.instance_id
              LEFT JOIN terms t ON t.id = c.role ",
            $join,
            " WHERE ",
            $filter
        )
    };
}

/// Each Work that names a subject, as `1`, or that has an edition published there, as `2`
/// (item 101), for the subjects `$join` and `$filter` say.
macro_rules! subject_roles {
    ($join:literal, $filter:literal) => {
        concat!(
            "SELECT w.work_id, NULL, iif(w.instance_id IS NULL, 1, 2) FROM subject_uses w ",
            $join,
            " WHERE ",
            $filter
        )
    };
}

/// `?1` an agent: each Work that names it, with the role (`NULL` without one) and what it
/// is there: `0` a contributor, `1` a subject, `2` a place of publication.
const AGENT_ROLES: &str = concat!(
    contributor_roles!("", "c.agent_id = ?1"),
    " UNION ",
    subject_roles!(
        "JOIN authority_nodes n ON n.subject_id = w.subject_id",
        "n.agent_id = ?1"
    )
);
/// `?1` a subject: the same the other way round.
const SUBJECT_ROLES: &str = concat!(
    subject_roles!("", "w.subject_id = ?1"),
    " UNION ",
    contributor_roles!(
        "JOIN authority_nodes n ON n.agent_id = c.agent_id",
        "n.subject_id = ?1"
    )
);

/// The same with only the agent's own links, and only the subject's: those a merge moves.
const OWN_AGENT: Statements = Statements {
    works: "SELECT work_id FROM authority_uses WHERE agent_id = ?1",
    records: "SELECT i.id FROM authority_uses u
              JOIN instances i ON i.work_id = u.work_id AND coalesce(u.instance_id, i.id) = i.id
              WHERE u.agent_id = ?1",
    roles: contributor_roles!("", "c.agent_id = ?1"),
};
const OWN_SUBJECT: Statements = Statements {
    works: "SELECT work_id FROM subject_uses WHERE subject_id = ?1",
    records: "SELECT i.id FROM subject_uses w
              JOIN instances i ON i.work_id = w.work_id AND coalesce(w.instance_id, i.id) = i.id
              WHERE w.subject_id = ?1",
    roles: subject_roles!("", "w.subject_id = ?1"),
};

/// The statements of one kind of authority in one scope: constants, never built from input.
struct Statements {
    /// `?1` the authority: the Works.
    works: &'static str,
    /// `?1` the authority: the records of those Works that name it.
    records: &'static str,
    /// `?1` the authority: each Work with each way it names it.
    roles: &'static str,
}

/// How many Works a new heading of `authority` changes, or a merge of it alone.
pub(crate) fn works(
    c: &Connection,
    authority: LinkedAuthority,
    scope: ImpactScope,
) -> rusqlite::Result<usize> {
    let (Statements { works, .. }, id) = statements(authority, scope);
    counted(c, &format!("SELECT count(*) FROM ({works})"), id)
}

const fn statements(authority: LinkedAuthority, scope: ImpactScope) -> (Statements, i64) {
    match (authority, scope) {
        (LinkedAuthority::Agent(id), ImpactScope::Correction) => (
            Statements {
                works: AGENT_WORKS,
                records: AGENT_RECORDS,
                roles: AGENT_ROLES,
            },
            id.0,
        ),
        (LinkedAuthority::Subject(id), ImpactScope::Correction) => (
            Statements {
                works: SUBJECT_WORKS,
                records: SUBJECT_RECORDS,
                roles: SUBJECT_ROLES,
            },
            id.0,
        ),
        (LinkedAuthority::Agent(id), ImpactScope::Merge) => (OWN_AGENT, id.0),
        (LinkedAuthority::Subject(id), ImpactScope::Merge) => (OWN_SUBJECT, id.0),
    }
}

fn counted(c: &Connection, sql: &str, id: i64) -> rusqlite::Result<usize> {
    let count: i64 = c
        .prepare_cached(sql)?
        .query_row(params![id], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or_default())
}

/// The reach of `scope` on `authority`; `None` when it does not exist.
pub(crate) fn impact(
    c: &Connection,
    authority: LinkedAuthority,
    scope: ImpactScope,
) -> rusqlite::Result<Option<AuthorityImpact>> {
    let known = match authority {
        LinkedAuthority::Agent(_) => "SELECT 1 FROM agents WHERE id = ?1",
        LinkedAuthority::Subject(_) => "SELECT 1 FROM subjects WHERE id = ?1",
    };
    let (
        Statements {
            works,
            records,
            roles,
        },
        id,
    ) = statements(authority, scope);
    if c.query_row(known, params![id], |_| Ok(()))
        .optional()?
        .is_none()
    {
        return Ok(None);
    }
    // `works` and `records` are among the constants above, never input.
    let by_work = roles_by_work(c, roles, id)?;
    Ok(Some(AuthorityImpact {
        works: by_work.len(),
        instances: counted(c, &format!("SELECT count(*) FROM ({records})"), id)?,
        roles: by_role(&by_work),
        subscriptions: counted(
            c,
            &format!(
                "SELECT count(*) FROM subscriptions WHERE closed = 0 AND instance_id IN ({records})"
            ),
            id,
        )?,
        orders: counted(
            c,
            &format!(
                "SELECT count(*) FROM order_lines
                 WHERE status NOT IN ('complete', 'cancelled') AND instance_id IN ({records})"
            ),
            id,
        )?,
        lists: counted(
            c,
            &format!(
                "SELECT count(DISTINCT l.id) FROM record_lists l
                 JOIN record_list_entries e ON e.list_id = l.id
                 WHERE l.patron_id IS NULL AND e.instance_id IN ({records})"
            ),
            id,
        )?,
        same_name: match scope {
            ImpactScope::Correction => crate::authority_same_name::works(c, authority)?,
            ImpactScope::Merge => 0,
        },
        sample: sample(c, works, id, &by_work)?,
    }))
}

/// The Works with the ways each names the authority, by Work.
type RolesByWork = Vec<(i64, Vec<ImpactRoleName>)>;

fn roles_by_work(c: &Connection, sql: &str, id: i64) -> rusqlite::Result<RolesByWork> {
    let mut named: Vec<(i64, ImpactRoleName)> = c
        .prepare_cached(sql)?
        .query_map(params![id], |row| {
            let role = match (row.get::<_, u8>(2)?, row.get::<_, Option<String>>(1)?) {
                (1, _) => ImpactRoleName::Subject,
                (2, _) => ImpactRoleName::PlaceOfPublication,
                (_, Some(role)) => ImpactRoleName::Contributor(role),
                (_, None) => ImpactRoleName::ContributorWithoutRole,
            };
            Ok((row.get(0)?, role))
        })?
        .collect::<rusqlite::Result<_>>()?;
    named.sort_unstable();
    named.dedup();
    let mut by_work: RolesByWork = Vec::new();
    for (work, role) in named {
        match by_work.last_mut() {
            Some((last, roles)) if *last == work => roles.push(role),
            _ => by_work.push((work, vec![role])),
        }
    }
    Ok(by_work)
}

/// Each role with its Works, the most first, then by name.
fn by_role(by_work: &RolesByWork) -> Vec<ImpactRole> {
    let mut counts = std::collections::BTreeMap::new();
    for role in by_work.iter().flat_map(|(_, roles)| roles) {
        *counts.entry(role).or_insert(0_usize) += 1;
    }
    let mut roles: Vec<ImpactRole> = counts
        .into_iter()
        .map(|(role, works)| ImpactRole {
            role: role.clone(),
            works,
        })
        .collect();
    roles.sort_by(|a, b| b.works.cmp(&a.works).then_with(|| a.role.cmp(&b.role)));
    roles
}

fn sample(
    c: &Connection,
    works: &str,
    id: i64,
    by_work: &RolesByWork,
) -> rusqlite::Result<Vec<ImpactWork>> {
    // Every title is read to sort them as the listing does, as the Works dialog.
    let mut titled: Vec<(String, i64, String)> = c
        .prepare_cached(&format!(
            "SELECT id, title FROM works WHERE id IN ({works})"
        ))?
        .query_map(params![id], |row| {
            let title: String = row.get(1)?;
            Ok((sort_key(&title), row.get(0)?, title))
        })?
        .collect::<rusqlite::Result<_>>()?;
    titled.sort_unstable();
    titled
        .into_iter()
        .take(IMPACT_SAMPLE)
        .map(|(_, work, title)| {
            let roles = by_work
                .binary_search_by_key(&work, |(work, _)| *work)
                .ok()
                .and_then(|at| by_work.get(at))
                .map(|(_, roles)| roles.clone())
                .unwrap_or_default();
            Ok(ImpactWork {
                work: WorkId(work),
                title,
                date: crate::authority_works::first_date(c, WorkId(work))?,
                roles,
            })
        })
        .collect()
}
