// SPDX-License-Identifier: GPL-3.0-or-later
//! The links between records that their linking entries make
//! (docs/specs/catalog/linking-entries.md, items 13 to 18). The writer keeps an index of
//! the numbers each entry gives; what they name is found here, each time, so a record that
//! arrives, leaves or comes back needs nothing written in the others.

use std::collections::BTreeSet;

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::host_view::ShownHost;
use elzevir_app::hosts::ControlNumber;
use elzevir_app::linking::{
    ChainTitle, Link, LinkEntry, LinkKey, LinkReader, MAX_CHAIN, RecordLinks, Side, inverse,
    link_entries, side,
};
use elzevir_app::matching::MatchKey;
use elzevir_domain::catalog::{InstanceId, MatchRule, WorkRelationKind};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::host_links::{named, own_code, without_agency};
use crate::host_view::linked;
use crate::schema::LINK_KEYS_VERSION;
use crate::statements::{kind_number, read_statements};
use crate::{ElzevirStore, StoreError};

/// The rule of a control number in the index.
const CONTROL_NUMBER: u8 = 0;

impl LinkReader for ElzevirStore {
    fn links_of(&self, instance: InstanceId) -> Result<RecordLinks, CatalogReadError> {
        self.readers()
            .read(|c| {
                let work = Owner::Work(0).holding(c, instance.0)?;
                Ok(RecordLinks {
                    work: work.map_or_else(|| Ok(Vec::new()), |work| links(c, work))?,
                    instance: links(c, Owner::Instance(instance.0))?,
                })
            })
            .map_err(|error: StoreError| CatalogReadError(error.to_string()))
    }

    fn chain_of(&self, instance: InstanceId) -> Result<Vec<ChainTitle>, CatalogReadError> {
        self.readers()
            .read(|c| chain(c, instance))
            .map_err(|error: StoreError| CatalogReadError(error.to_string()))
    }
}

/// The entity whose entries are read, and what its numbers may name: a Work's name a Work,
/// by any of its Instances; an Instance's, an Instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owner {
    Work(i64),
    Instance(i64),
}

impl Owner {
    /// The owner of the entries of `entity`; `None` for a Hub or an Item, which have none.
    const fn of(entity: EntityRef) -> Option<Self> {
        match entity.entity {
            EntityKind::Work => Some(Self::Work(entity.id)),
            EntityKind::Instance => Some(Self::Instance(entity.id)),
            EntityKind::Hub | EntityKind::Item => None,
        }
    }

    const fn entity(self) -> EntityRef {
        match self {
            Self::Work(id) => EntityRef {
                entity: EntityKind::Work,
                id,
            },
            Self::Instance(id) => EntityRef {
                entity: EntityKind::Instance,
                id,
            },
        }
    }

    const fn table(self) -> &'static str {
        match self {
            Self::Work(_) => "work_link_keys",
            Self::Instance(_) => "instance_link_keys",
        }
    }

    /// The owner of the same kind as this one that has `instance`.
    fn holding(self, c: &Connection, instance: i64) -> Result<Option<Self>, StoreError> {
        Ok(match self {
            Self::Instance(_) => Some(Self::Instance(instance)),
            Self::Work(_) => c
                .query_row_cached(
                    "SELECT work_id FROM instances WHERE id = ?1",
                    params![instance],
                    |row| row.get(0),
                )
                .optional()?
                .map(Self::Work),
        })
    }

    /// The Instance itself, or the first of the Work.
    fn first_instance(self, c: &Connection) -> Result<Option<InstanceId>, StoreError> {
        match self {
            Self::Instance(id) => Ok(Some(InstanceId(id))),
            Self::Work(id) => Ok(c
                .query_row_cached(
                    "SELECT min(id) FROM instances WHERE work_id = ?1",
                    params![id],
                    |row| row.get::<_, Option<i64>>(0),
                )?
                .map(InstanceId)),
        }
    }
}

/// Rebuilds the index of `entity` from its statements as just written. Migrations older
/// than the index leave it alone: its own builds it whole.
pub(crate) fn refresh(
    c: &Connection,
    entity: EntityRef,
    statements: &[Statement],
) -> Result<(), StoreError> {
    let Some(owner) = Owner::of(entity) else {
        return Ok(());
    };
    let version: i64 = c.query_row_cached("PRAGMA user_version", [], |row| row.get(0))?;
    if version < LINK_KEYS_VERSION {
        return Ok(());
    }
    index(c, owner, statements)
}

/// Builds the whole index from the stored statements.
pub(crate) fn backfill(c: &Connection) -> Result<(), StoreError> {
    for (kind, owner) in [
        (EntityKind::Work, Owner::Work as fn(i64) -> Owner),
        (EntityKind::Instance, Owner::Instance),
    ] {
        let mut related = c.prepare(
            "SELECT DISTINCT subject_id FROM statements
             WHERE subject_kind = ?1 AND parent IS NULL
               AND property = (SELECT id FROM ontology_names WHERE name = 'relation')
             ORDER BY subject_id",
        )?;
        let ids: Vec<i64> = related
            .query_map(params![kind_number(kind)], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for id in ids {
            let owner = owner(id);
            index(c, owner, &read_statements(c, owner.entity())?)?;
        }
    }
    Ok(())
}

/// Replaces the numbers of the entries of `owner`.
fn index(c: &Connection, owner: Owner, statements: &[Statement]) -> Result<(), StoreError> {
    let id = owner.entity().id;
    let table = owner.table();
    c.execute_cached(
        &format!("DELETE FROM {table} WHERE owner_id = ?1"),
        params![id],
    )?;
    let insert = format!(
        "INSERT INTO {table} (owner_id, entry, rank, relationship, rule, key, agency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    );
    for (entry, link) in (0_i64..).zip(link_entries(statements)) {
        for (rank, key) in (0_i64..).zip(link.keys) {
            let (rule, key, agency) = match key {
                LinkKey::Control(number) => (CONTROL_NUMBER, number.number, number.agency),
                LinkKey::Identifier(key) => (key.rule.code(), key.key, None),
            };
            c.execute_cached(
                &insert,
                params![
                    id,
                    entry,
                    rank,
                    link.relationship,
                    rule,
                    key,
                    agency.unwrap_or_default()
                ],
            )?;
        }
    }
    Ok(())
}

/// The Instance the numbers of an entry of `owner` name (item 14): a control number by the
/// rule of a host's, an ISSN or an ISBN when one record has it, or one Work for an entry
/// between Works. The first number that names something decides; it is not a link when that
/// is `owner` itself. `title` is the one the entry gives.
fn target(
    c: &Connection,
    owner: Owner,
    keys: &[LinkKey],
    title: Option<&str>,
) -> Result<Option<i64>, StoreError> {
    for key in keys {
        let found = match key {
            LinkKey::Control(number) => {
                named(c, &own_code(c)?, std::slice::from_ref(number), title)?
            }
            LinkKey::Identifier(key) => identified(c, owner, key.rule, &key.key)?,
        };
        if let Some(instance) = found {
            let own = owner.holding(c, instance)? == Some(owner);
            return Ok((!own).then_some(instance));
        }
    }
    Ok(None)
}

/// The one record with an ISSN or an ISBN; for a Work, the first Instance of the one Work.
fn identified(
    c: &Connection,
    owner: Owner,
    rule: MatchRule,
    key: &str,
) -> Result<Option<i64>, StoreError> {
    let sql = match owner {
        Owner::Work(_) => {
            "SELECT min(i.id) FROM match_keys k JOIN instances i ON i.id = k.instance_id
             WHERE k.rule = ?1 AND k.key = ?2 GROUP BY i.work_id LIMIT 2"
        }
        Owner::Instance(_) => {
            "SELECT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2 LIMIT 2"
        }
    };
    let found: Vec<i64> = c
        .prepare_cached(sql)?
        .query_map(params![rule.code(), key], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    })
}

/// A link before its other end is read in full.
pub(crate) struct Edge {
    pub(crate) relationship: &'static str,
    /// The entry of the record itself; `None` when the other record says the relation.
    pub(crate) entry: Option<LinkEntry>,
    /// The record of the catalog at the other end.
    pub(crate) to: Option<InstanceId>,
}

/// The entries of `owner`, then those of other records that name it and that it does not
/// say itself (item 15). With `towards`, only the relations of that side of time.
pub(crate) fn edges(
    c: &Connection,
    owner: Owner,
    towards: Option<Side>,
) -> Result<Vec<Edge>, StoreError> {
    let wanted = |relationship| towards.is_none() || side(relationship) == towards;
    let mut edges = Vec::new();
    let mut said: BTreeSet<(Owner, Option<Side>)> = BTreeSet::new();
    for entry in link_entries(&read_statements(c, owner.entity())?) {
        if !wanted(entry.relationship) {
            continue;
        }
        let to = target(c, owner, &entry.keys, entry.described.title.as_deref())?;
        if let Some(to) = to
            && let Some(other) = owner.holding(c, to)?
        {
            said.insert((other, side(entry.relationship)));
        }
        edges.push(Edge {
            relationship: entry.relationship,
            entry: Some(entry),
            to: to.map(InstanceId),
        });
    }
    for Naming {
        other,
        entry,
        relationship,
    } in naming(c, owner)?
    {
        let relationship = inverse(&relationship);
        if !wanted(relationship) || said.contains(&(other, side(relationship))) {
            continue;
        }
        // The entry may give a number that decides before the one that is `owner`'s.
        let keys = indexed_keys(c, other, entry)?;
        let title = entry_title(c, other, entry, &keys)?;
        let Some(to) = target(c, other, &keys, title.as_deref())? else {
            continue;
        };
        if owner.holding(c, to)? != Some(owner) {
            continue;
        }
        if let Some(first) = other.first_instance(c)? {
            said.insert((other, side(relationship)));
            edges.push(Edge {
                relationship,
                entry: None,
                to: Some(first),
            });
        }
    }
    Ok(edges)
}

/// An entry of another record that gives a number of the one asked.
struct Naming {
    other: Owner,
    entry: i64,
    relationship: String,
}

/// The entries of other owners that give a number of `owner`, in the order of the owners. The
/// numbers of the records merged into it are its own (record-merge.md, item 5).
fn naming(c: &Connection, owner: Owner) -> Result<Vec<Naming>, StoreError> {
    let table = owner.table();
    let of = match owner {
        Owner::Work(_) => "work_id",
        Owner::Instance(_) => "id",
    };
    // From the few Instances of the owner to their numbers, and from those to the entries.
    let sql = format!(
        "WITH RECURSIVE merged (id) AS (
             SELECT r.absorbed_id FROM instances i CROSS JOIN record_merges r
                  ON r.entity_kind = 3 AND r.active = 1 AND r.kept_id = i.id
             WHERE i.{of} = ?1
             UNION
             SELECT r.absorbed_id FROM merged m CROSS JOIN record_merges r
                  ON r.entity_kind = 3 AND r.active = 1 AND r.kept_id = m.id)
         SELECT k.owner_id, k.entry, k.relationship
         FROM instances i CROSS JOIN control_numbers n ON n.instance_id = i.id
             CROSS JOIN {table} k ON k.key = n.number AND k.rule = 0
         WHERE i.{of} = ?1 AND k.owner_id <> ?1
         UNION
         SELECT k.owner_id, k.entry, k.relationship
         FROM instances i CROSS JOIN match_keys m ON m.instance_id = i.id
             CROSS JOIN {table} k ON k.key = m.key AND k.rule = m.rule
         WHERE i.{of} = ?1 AND k.owner_id <> ?1
         UNION
         SELECT k.owner_id, k.entry, k.relationship
         FROM merged m CROSS JOIN record_merges r
                  ON r.entity_kind = 3 AND r.active = 1 AND r.absorbed_id = m.id
             CROSS JOIN {table} k ON k.key = r.number AND k.rule = 0
         WHERE k.owner_id <> ?1
         ORDER BY 1, 2"
    );
    Ok(c.prepare_cached(&sql)?
        .query_map(params![owner.entity().id], |row| {
            let id = row.get(0)?;
            Ok(Naming {
                other: match owner {
                    Owner::Work(_) => Owner::Work(id),
                    Owner::Instance(_) => Owner::Instance(id),
                },
                entry: row.get(1)?,
                relationship: row.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

/// The numbers of one entry, as the index has them.
fn indexed_keys(c: &Connection, owner: Owner, entry: i64) -> Result<Vec<LinkKey>, StoreError> {
    let sql = format!(
        "SELECT rule, key, agency FROM {} WHERE owner_id = ?1 AND entry = ?2 ORDER BY rank",
        owner.table()
    );
    let rows: Vec<(u8, String, String)> = c
        .prepare_cached(&sql)?
        .query_map(params![owner.entity().id, entry], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(rule, key, agency)| match rule {
            CONTROL_NUMBER => Some(LinkKey::Control(ControlNumber {
                agency: (!agency.is_empty()).then_some(agency),
                number: key,
            })),
            _ => MatchRule::from_code(rule).map(|rule| LinkKey::Identifier(MatchKey { rule, key })),
        })
        .collect())
}

/// The title entry `entry` of `owner` gives, read only when one of its `keys` says no
/// agency: nothing else asks for it.
fn entry_title(
    c: &Connection,
    owner: Owner,
    entry: i64,
    keys: &[LinkKey],
) -> Result<Option<String>, StoreError> {
    let asked = keys.iter().any(|key| match key {
        LinkKey::Control(number) => without_agency(std::slice::from_ref(number)),
        LinkKey::Identifier(_) => false,
    });
    let Some(at) = usize::try_from(entry).ok().filter(|_| asked) else {
        return Ok(None);
    };
    let entries = link_entries(&read_statements(c, owner.entity())?);
    Ok(entries
        .into_iter()
        .nth(at)
        .and_then(|entry| entry.described.title))
}

/// The links of `owner`, each with its other end as it is shown.
fn links(c: &Connection, owner: Owner) -> Result<Vec<Link>, StoreError> {
    let mut links = Vec::new();
    for Edge {
        relationship,
        entry,
        to,
    } in edges(c, owner, None)?
    {
        let (text, place, described) = entry.map_or_else(Default::default, |entry| {
            (entry.text, entry.place, entry.described)
        });
        links.push(Link {
            relationship,
            text,
            place,
            other: shown(c, to, ShownHost::Described(described))?,
        });
    }
    Ok(links)
}

/// The record `to`, or the description when there is none.
fn shown(
    c: &Connection,
    to: Option<InstanceId>,
    described: ShownHost,
) -> Result<ShownHost, StoreError> {
    Ok(match to {
        Some(to) => linked(c, to)?.map_or(described, ShownHost::Linked),
        None => described,
    })
}

/// The titles before and after the Work of `instance` (item 17), each Work once, nearest
/// first on each side, then put in the order of time.
fn chain(c: &Connection, instance: InstanceId) -> Result<Vec<ChainTitle>, StoreError> {
    let Some(start) = Owner::Work(0).holding(c, instance.0)? else {
        return Ok(Vec::new());
    };
    let mut seen = BTreeSet::from([start]);
    let mut earlier = walk(c, start, Side::Earlier, &mut seen)?;
    let later = walk(c, start, Side::Later, &mut seen)?;
    if earlier.is_empty() && later.is_empty() {
        return Ok(Vec::new());
    }
    let Some(itself) = linked(c, instance)? else {
        return Ok(Vec::new());
    };
    earlier.reverse();
    earlier.push(ChainTitle {
        side: None,
        relationship: None,
        other: ShownHost::Linked(itself),
    });
    earlier.extend(later);
    Ok(earlier)
}

/// The titles on one side of `start`, one step of the chain after the other.
fn walk(
    c: &Connection,
    start: Owner,
    towards: Side,
    seen: &mut BTreeSet<Owner>,
) -> Result<Vec<ChainTitle>, StoreError> {
    let mut titles = Vec::new();
    let mut step = vec![start];
    while !step.is_empty() {
        let mut next = Vec::new();
        for owner in step {
            let mut found = edges(c, owner, Some(towards))?;
            found.extend(continued(c, owner, towards)?);
            for Edge {
                relationship,
                entry,
                to,
            } in found
            {
                if titles.len() >= MAX_CHAIN {
                    return Ok(titles);
                }
                if let Some(to) = to {
                    let Some(other) = owner.holding(c, to.0)? else {
                        continue;
                    };
                    // A Work met before: a circle, or two titles that merged into one.
                    if !seen.insert(other) {
                        continue;
                    }
                    next.push(other);
                }
                titles.push(ChainTitle {
                    side: Some(towards),
                    relationship: Some(relationship),
                    other: shown(
                        c,
                        to,
                        ShownHost::Described(entry.map(|e| e.described).unwrap_or_default()),
                    )?,
                });
            }
        }
        step = next;
    }
    Ok(titles)
}

/// The Works a cataloger related to `owner` as its continuation or what it continues
/// (`work_relations`), as steps of the chain.
fn continued(c: &Connection, owner: Owner, towards: Side) -> Result<Vec<Edge>, StoreError> {
    let Owner::Work(work) = owner else {
        return Ok(Vec::new());
    };
    let (sql, relationship) = match towards {
        Side::Earlier => (
            "SELECT min(i.id) FROM work_relations r JOIN instances i ON i.work_id = r.related_work_id
             WHERE r.work_id = ?1 AND r.kind = ?2 GROUP BY r.related_work_id
             ORDER BY min(r.position)",
            "continuationof",
        ),
        Side::Later => (
            "SELECT min(i.id) FROM work_relations r JOIN instances i ON i.work_id = r.work_id
             WHERE r.related_work_id = ?1 AND r.kind = ?2 GROUP BY r.work_id ORDER BY r.work_id",
            "continuedby",
        ),
    };
    let found: Vec<i64> = c
        .prepare_cached(sql)?
        .query_map(
            params![work, WorkRelationKind::ContinuationOf.code()],
            |row| row.get(0),
        )?
        .collect::<Result<_, _>>()?;
    Ok(found
        .into_iter()
        .map(|instance| Edge {
            relationship,
            entry: None,
            to: Some(InstanceId(instance)),
        })
        .collect())
}
