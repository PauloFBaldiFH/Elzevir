// SPDX-License-Identifier: GPL-3.0-or-later
//! The broader, narrower and related authorities the library writes
//! (docs/specs/catalog/authorities.md, items 118 to 124).

use elzevir_app::authority_duplicates::folded;
use elzevir_app::authority_own_relations::{
    AuthorityRelating, HeadedAuthority, MAX_NAMED, MAX_OWN_RELATIONS, NamedAuthority, OwnRelation,
    ShownRelation,
};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, Row, params};

use crate::authority_page::{read, touched};
use crate::authority_relatives::{Numbers, all, numbers, relations_changed, way_up};
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

/// The relations of the agent `?1` or of the subject `?2`: what the other one is, and its
/// agent and its subject.
const OF: &str = "SELECT iif(kind = 'broader', 'broader', 'related'), target_agent, target_subject,
        id
      FROM authority_own_relations WHERE source_agent = ?1 OR source_subject = ?2
    UNION ALL
    SELECT iif(kind = 'broader', 'narrower', 'related'), source_agent, source_subject, id
      FROM authority_own_relations WHERE target_agent = ?1 OR target_subject = ?2
    ORDER BY 4";

fn linked(agent: Option<i64>, subject: Option<i64>) -> Option<LinkedAuthority> {
    agent
        .map(|id| LinkedAuthority::Agent(AgentId(id)))
        .or_else(|| subject.map(|id| LinkedAuthority::Subject(SubjectId(id))))
}

const fn sides(authority: LinkedAuthority) -> (Option<i64>, Option<i64>) {
    match authority {
        LinkedAuthority::Agent(id) => (Some(id.0), None),
        LinkedAuthority::Subject(id) => (None, Some(id.0)),
    }
}

/// The relations the library wrote of `authority`, in the order they were written.
pub(crate) fn of(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<OwnRelation>> {
    let (agent, subject) = numbers(connection, authority)?.both();
    let mut statement = connection.prepare_cached(OF)?;
    let mut rows = statement.query(params![agent, subject])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let relation = AuthorityRelation::from_name(row.get_ref(0)?.as_str()?);
        if let Some((relation, other)) = relation.zip(linked(row.get(1)?, row.get(2)?)) {
            found.push(OwnRelation { relation, other });
        }
    }
    Ok(found)
}

/// Every authority with a relation the library wrote.
pub(crate) fn related(connection: &Connection) -> rusqlite::Result<Vec<LinkedAuthority>> {
    let found = connection
        .prepare(
            "SELECT source_agent, source_subject FROM authority_own_relations
             UNION SELECT target_agent, target_subject FROM authority_own_relations",
        )?
        .query_map([], |row| Ok(linked(row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(found.into_iter().flatten().collect())
}

/// The relations of `authority` as its page shows them (item 118).
pub(crate) fn shown(
    connection: &Connection,
    authority: LinkedAuthority,
) -> rusqlite::Result<Vec<ShownRelation>> {
    let mut own = Vec::new();
    for relation in of(connection, authority)? {
        own.push((relation.relation, numbers(connection, relation.other)?));
    }
    all(connection, authority)?
        .into_iter()
        .map(|(relation, relative)| {
            let other = numbers(connection, relative.authority)?;
            Ok(ShownRelation {
                relation,
                other: HeadedAuthority {
                    authority: relative.authority,
                    heading: relative.heading,
                },
                own: own.contains(&(relation, other)),
            })
        })
        .collect()
}

fn insert(
    connection: &Connection,
    one: LinkedAuthority,
    relation: OwnRelation,
) -> rusqlite::Result<()> {
    // A narrower one is kept as the broader one of the other side.
    let (source, target, kind) = match relation.relation {
        AuthorityRelation::Broader => (one, relation.other, "broader"),
        AuthorityRelation::Narrower => (relation.other, one, "broader"),
        AuthorityRelation::Related => (one, relation.other, "related"),
    };
    let (source, target) = (sides(source), sides(target));
    connection
        .prepare_cached(
            "INSERT INTO authority_own_relations
               (source_agent, source_subject, target_agent, target_subject, kind)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![source.0, source.1, target.0, target.1, kind])?;
    Ok(())
}

/// Takes away the relation of the two, whichever side it is kept from; whether there was one.
fn take(
    connection: &Connection,
    one: LinkedAuthority,
    relation: OwnRelation,
) -> rusqlite::Result<bool> {
    let (one, other) = (
        numbers(connection, one)?.both(),
        numbers(connection, relation.other)?.both(),
    );
    let mut delete = connection.prepare_cached(
        "DELETE FROM authority_own_relations WHERE kind = ?5
           AND (source_agent = ?1 OR source_subject = ?2)
           AND (target_agent = ?3 OR target_subject = ?4)",
    )?;
    let mut gone = 0;
    if relation.relation != AuthorityRelation::Narrower {
        let kind = relation.relation.name();
        gone += delete.execute(params![one.0, one.1, other.0, other.1, kind])?;
    }
    if relation.relation != AuthorityRelation::Broader {
        let kind = match relation.relation {
            AuthorityRelation::Narrower => "broader",
            _ => "related",
        };
        gone += delete.execute(params![other.0, other.1, one.0, one.1, kind])?;
    }
    Ok(gone > 0)
}

/// Makes `relations` the ones the library wrote of `authority`. One to itself is left out,
/// and so is one whose other side is gone.
pub(crate) fn write(
    connection: &Connection,
    authority: LinkedAuthority,
    relations: &[OwnRelation],
) -> rusqlite::Result<()> {
    let own = numbers(connection, authority)?;
    let (agent, subject) = own.both();
    connection
        .prepare_cached(
            "DELETE FROM authority_own_relations
             WHERE source_agent = ?1 OR source_subject = ?2
                OR target_agent = ?1 OR target_subject = ?2",
        )?
        .execute(params![agent, subject])?;
    let mut written = Vec::new();
    for relation in relations {
        let other = numbers(connection, relation.other)?;
        if other != own && !written.contains(&other) && exists(connection, relation.other)? {
            insert(connection, authority, *relation)?;
            written.push(other);
        }
    }
    Ok(())
}

fn exists(connection: &Connection, authority: LinkedAuthority) -> rusqlite::Result<bool> {
    let (agent, subject) = sides(authority);
    connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM agents WHERE id = ?1)
                 OR EXISTS (SELECT 1 FROM subjects WHERE id = ?2)",
        )?
        .query_row(params![agent, subject], |row| row.get(0))
}

/// The kept authority of a merge gets the relations of the one removed after its own; one
/// that would then be above itself is refused (item 122).
pub(crate) fn merge(
    connection: &Connection,
    removed: LinkedAuthority,
    kept: LinkedAuthority,
) -> Checked<()> {
    let theirs = of(connection, removed).map_err(StoreError::from)?;
    if theirs.is_empty() {
        return Ok(());
    }
    let mut joined = of(connection, kept).map_err(StoreError::from)?;
    joined.extend(theirs);
    // The one removed goes at the end of the merge: what led the one kept to it goes now.
    let gone = numbers(connection, removed).map_err(StoreError::from)?;
    let mut all: Vec<(Numbers, OwnRelation)> = Vec::new();
    for relation in joined {
        let other = numbers(connection, relation.other).map_err(StoreError::from)?;
        if other == gone {
            continue;
        }
        // Above one of the two and below the other: writing the first alone would hide it.
        let opposite = relation.relation.turned();
        if opposite != relation.relation
            && all
                .iter()
                .any(|(held, first)| *held == other && first.relation == opposite)
        {
            let way = [kept, relation.other, kept].map(|one| heading(connection, one));
            let way = way.into_iter().collect::<rusqlite::Result<_>>();
            let way = way.map_err(StoreError::from)?;
            return Err(refused(CatalogRefusal::RelationCircle(way)));
        }
        all.push((other, relation));
    }
    let all: Vec<OwnRelation> = all.into_iter().map(|(_, relation)| relation).collect();
    write(connection, removed, &[]).map_err(StoreError::from)?;
    write(connection, kept, &all).map_err(StoreError::from)?;
    no_circle(connection, kept)
}

/// Refuses when `authority` is above itself (item 122).
pub(crate) fn no_circle(connection: &Connection, authority: LinkedAuthority) -> Checked<()> {
    circle(connection, authority, authority)
}

/// Refuses when `end` is above `start`.
fn circle(connection: &Connection, start: LinkedAuthority, end: LinkedAuthority) -> Checked<()> {
    let Some(way) = way_up(connection, start, end).map_err(StoreError::from)? else {
        return Ok(());
    };
    let mut headings = Vec::new();
    for authority in way {
        headings.push(heading(connection, authority).map_err(StoreError::from)?);
    }
    Err(refused(CatalogRefusal::RelationCircle(headings)))
}

fn heading(connection: &Connection, authority: LinkedAuthority) -> rusqlite::Result<String> {
    let (agent, subject) = sides(authority);
    connection
        .prepare_cached(
            "SELECT heading FROM agents WHERE id = ?1
             UNION ALL SELECT heading FROM subjects WHERE id = ?2",
        )?
        .query_row(params![agent, subject], |row| row.get(0))
}

/// `catalog.relate_authorities` and `catalog.unrelate_authorities` (items 119 to 121).
pub(crate) fn relate(tx: &WriteTx<'_>, relating: &AuthorityRelating) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let (one, other) = (relating.one.authority, relating.other.authority);
    let page = read(connection, one)?;
    read(connection, other)?;
    if page.version != relating.version {
        return Err(refused(CatalogRefusal::Stale {
            read: relating.version,
            current: page.version,
        }));
    }
    let relation = OwnRelation {
        relation: relating.relation,
        other,
    };
    if relating.remove {
        if !take(connection, one, relation).map_err(StoreError::from)? {
            return Err(refused(CatalogRefusal::NotRelated));
        }
    } else {
        add(connection, one, relation)?;
    }
    let row_version = touched(tx, one)?;
    touched(tx, other)?;
    relations_changed(tx, one)?;
    relations_changed(tx, other)?;
    Ok(CatalogOutput::AuthorityWritten {
        authority: one,
        row_version,
    })
}

fn add(connection: &Connection, one: LinkedAuthority, relation: OwnRelation) -> Checked<()> {
    let mine = numbers(connection, one).map_err(StoreError::from)?;
    let theirs = numbers(connection, relation.other).map_err(StoreError::from)?;
    if mine == theirs {
        return Err(refused(CatalogRefusal::RelatedToItself));
    }
    // From both sides: a record's "see also" goes one way.
    for (here, there, turned) in [(one, theirs, false), (relation.other, mine, true)] {
        for (held, relative) in all(connection, here).map_err(StoreError::from)? {
            if numbers(connection, relative.authority).map_err(StoreError::from)? == there {
                return Err(refused(CatalogRefusal::AlreadyRelated(if turned {
                    held.turned()
                } else {
                    held
                })));
            }
        }
    }
    for side in [one, relation.other] {
        if of(connection, side).map_err(StoreError::from)?.len() >= MAX_OWN_RELATIONS {
            return Err(refused(CatalogRefusal::TooManyRelations(MAX_OWN_RELATIONS)));
        }
    }
    match relation.relation {
        AuthorityRelation::Broader => circle(connection, relation.other, one)?,
        AuthorityRelation::Narrower => circle(connection, one, relation.other)?,
        AuthorityRelation::Related => {}
    }
    insert(connection, one, relation).map_err(StoreError::from)?;
    Ok(())
}

/// Each authority with each of its names: an agent with a record goes out once, as the agent.
const NAMES: &str = "SELECT a.id, NULL, a.heading FROM agents a
    UNION ALL SELECT agent_id, NULL, heading FROM agent_variants
    UNION ALL SELECT n.agent_id, iif(n.agent_id IS NULL, n.subject_id, NULL), v.heading
      FROM authority_variants v JOIN authority_nodes n ON n.id = v.node_id
    UNION ALL SELECT n.agent_id, iif(n.agent_id IS NULL, s.id, NULL), s.heading
      FROM subjects s LEFT JOIN authority_nodes n ON n.subject_id = s.id
      WHERE s.uncontrolled = 0
    UNION ALL SELECT n.agent_id, iif(n.agent_id IS NULL, v.subject_id, NULL), v.heading
      FROM subject_variants v LEFT JOIN authority_nodes n ON n.subject_id = v.subject_id";

/// The authorities with the whole name `name`, by heading (item 119).
pub(crate) fn named(connection: &Connection, name: &str) -> rusqlite::Result<Vec<NamedAuthority>> {
    let wanted = folded(name);
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let mut found: Vec<LinkedAuthority> = Vec::new();
    let mut statement = connection.prepare_cached(NAMES)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        if folded(row.get_ref(2)?.as_str()?) != wanted {
            continue;
        }
        if let Some(authority) = one_of(row)?.filter(|one| !found.contains(one)) {
            found.push(authority);
        }
    }
    let mut named = Vec::new();
    for authority in found.into_iter().take(MAX_NAMED) {
        if let Some(page) = crate::authority_page::page(connection, authority)? {
            named.push(NamedAuthority {
                named: HeadedAuthority {
                    authority,
                    heading: page.heading,
                },
                kind: page.kind,
                thesaurus: page.thesaurus,
            });
        }
    }
    named.sort_by(|a, b| a.named.heading.cmp(&b.named.heading));
    Ok(named)
}

fn one_of(row: &Row<'_>) -> rusqlite::Result<Option<LinkedAuthority>> {
    Ok(linked(row.get(0)?, row.get(1)?))
}
