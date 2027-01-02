// SPDX-License-Identifier: GPL-3.0-or-later
//! Families for the staff listing (docs/specs/catalog/listing.md).
//!
//! A page is read in a fixed number of queries whatever its size: one for the heads, then
//! one each for Hub titles, Works, languages, subjects, Instances and Items of the page.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogReadError, ItemView};
use elzevir_app::description::{genres, labels, other_titles, physical_description};
use elzevir_app::listing::{
    CatalogListing, Family, FamilyCursor, FamilyHead, FamilyInstance, FamilyWork, ScanCode,
    Scanned, ShownAgent, ShownSubject,
};
use elzevir_app::material::Material;
use elzevir_app::material::material_of;
use elzevir_app::opac_rules::OpacSight;
use elzevir_domain::catalog::{
    AgentId, AgentKind, BranchId, CollectionId, HubId, IdentifierKind, InstanceId, ItemId,
    MatchRule, PolicyId, SubjectId, SubjectKind, SublocationId, WorkId,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::ElzevirStore;
use crate::catalog::{ReadFailure, status_at};
use crate::role_said::role_said;
use crate::statements::read_description;

impl CatalogListing for ElzevirStore {
    fn families_after(
        &self,
        after: Option<&FamilyCursor>,
        limit: NonZeroUsize,
    ) -> Result<Vec<Family>, CatalogReadError> {
        self.readers()
            .read(|c| load(c, heads_after(c, after, limit)?, None))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn families(&self, heads: &[FamilyHead]) -> Result<Vec<Family>, CatalogReadError> {
        self.readers()
            .read(|c| load(c, cursors_of(c, heads)?, None))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn members_seen(
        &self,
        hub: HubId,
        sight: OpacSight,
    ) -> Result<Vec<(WorkId, Vec<InstanceId>)>, CatalogReadError> {
        self.readers()
            .read(|c| members_seen(c, hub, sight))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn family_with(
        &self,
        head: FamilyHead,
        works: &[WorkId],
    ) -> Result<Option<Family>, CatalogReadError> {
        let only: Vec<i64> = works.iter().map(|work| work.0).collect();
        self.readers()
            .read(|c| load(c, cursors_of(c, &[head])?, Some(&only)))
            .map(|families| families.into_iter().next())
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn scanned(&self, code: ScanCode<'_>) -> Result<Option<Scanned>, CatalogReadError> {
        self.readers()
            .read(|c| owner_of(c, code))
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// The owner of a barcode (unique), of an ISBN or ISSN match key (the oldest Instance, as
/// in matching), or of the number a source gave.
fn owner_of(c: &Connection, code: ScanCode<'_>) -> Result<Option<Scanned>, rusqlite::Error> {
    let owner = |row: &rusqlite::Row<'_>| {
        let work: i64 = row.get(0)?;
        let hub: Option<i64> = row.get(1)?;
        Ok(Scanned {
            head: hub.map_or(FamilyHead::Work(WorkId(work)), |hub| {
                FamilyHead::Hub(HubId(hub))
            }),
            instance: InstanceId(row.get(2)?),
            item: row.get::<_, Option<i64>>(3)?.map(ItemId),
        })
    };
    let rule = match code {
        ScanCode::Issn(_) => MatchRule::Issn,
        _ => MatchRule::Isbn,
    };
    match code {
        ScanCode::Barcode(barcode) => c
            .query_row(
                "SELECT works.id, works.hub_id, instances.id, items.id
                 FROM items
                 JOIN instances ON instances.id = items.instance_id
                 JOIN works ON works.id = instances.work_id
                 WHERE items.barcode = ?1",
                params![crate::policy::scanned_barcode(c, barcode)?],
                owner,
            )
            .optional(),
        ScanCode::Isbn(key) | ScanCode::Issn(key) => c
            .query_row(
                "SELECT works.id, works.hub_id, instances.id, NULL
                 FROM match_keys
                 JOIN instances ON instances.id = match_keys.instance_id
                 JOIN works ON works.id = instances.work_id
                 WHERE match_keys.rule = ?1 AND match_keys.key = ?2
                 ORDER BY instances.id LIMIT 1",
                params![rule.code(), key],
                owner,
            )
            .optional(),
        ScanCode::Source {
            origin,
            system,
            number,
        } => c
            .query_row(
                "SELECT works.id, works.hub_id, instances.id, NULL
                 FROM import_identities AS known
                 JOIN instances ON instances.id = known.instance_id
                 JOIN works ON works.id = instances.work_id
                 WHERE known.origin = ?1 AND known.entity = 'instance'
                   AND known.system = ?2 AND known.external_id = ?3",
                params![origin, system, number],
                owner,
            )
            .optional(),
    }
}

/// The cursors of these heads, in the given order; heads that do not exist, and Works
/// that belong to a Hub, are left out.
fn cursors_of(c: &Connection, heads: &[FamilyHead]) -> Result<Vec<FamilyCursor>, ReadFailure> {
    let mut hubs = Vec::new();
    let mut works = Vec::new();
    for head in heads {
        match head {
            FamilyHead::Hub(hub) => hubs.push(hub.0),
            FamilyHead::Work(work) => works.push(work.0),
        }
    }
    let mut keys: BTreeMap<FamilyHead, String> = BTreeMap::new();
    for (sql, ids, head) in [
        (
            "SELECT id, sort_key FROM hubs WHERE id IN ({})",
            &hubs,
            (|id| FamilyHead::Hub(HubId(id))) as fn(i64) -> FamilyHead,
        ),
        (
            "SELECT id, sort_key FROM works WHERE hub_id IS NULL AND id IN ({})",
            &works,
            |id| FamilyHead::Work(WorkId(id)),
        ),
    ] {
        if ids.is_empty() {
            continue;
        }
        let sql = sql.replace("{}", &placeholders(ids.len()));
        let mut statement = c.prepare(&sql)?;
        let mut rows = statement.query(params_from_iter(ids.iter()))?;
        while let Some(row) = rows.next()? {
            keys.insert(head(row.get(0)?), row.get(1)?);
        }
    }
    Ok(heads
        .iter()
        .filter_map(|head| {
            keys.get(head).map(|key| FamilyCursor {
                sort_key: key.clone(),
                head: *head,
            })
        })
        .collect())
}

/// The Works of `hub` in listing order, each with the Instances `sight` sees.
fn members_seen(
    c: &Connection,
    hub: HubId,
    sight: OpacSight,
) -> Result<Vec<(WorkId, Vec<InstanceId>)>, ReadFailure> {
    let mut statement = c.prepare_cached(match sight {
        OpacSight::Public => {
            "SELECT works.id, instances.id FROM works
             LEFT JOIN instances ON instances.work_id = works.id
                 AND NOT EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id)
             WHERE works.hub_id = ?1 ORDER BY works.id, instances.id"
        }
        OpacSight::Exempt => {
            "SELECT works.id, instances.id FROM works
             LEFT JOIN instances ON instances.work_id = works.id AND instances.opac_hidden = 0
             WHERE works.hub_id = ?1 ORDER BY works.id, instances.id"
        }
        OpacSight::Inside => {
            "SELECT works.id, instances.id FROM works
             LEFT JOIN instances ON instances.work_id = works.id
                 AND (instances.opac_hidden = 1 OR NOT EXISTS
                      (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id))
             WHERE works.hub_id = ?1 ORDER BY works.id, instances.id"
        }
        OpacSight::InsideExempt => {
            "SELECT works.id, instances.id FROM works
             LEFT JOIN instances ON instances.work_id = works.id
             WHERE works.hub_id = ?1 ORDER BY works.id, instances.id"
        }
    })?;
    let mut rows = statement.query(params![hub.0])?;
    let mut members: Vec<(WorkId, Vec<InstanceId>)> = Vec::new();
    while let Some(row) = rows.next()? {
        let work = WorkId(row.get(0)?);
        let instance: Option<i64> = row.get(1)?;
        if members.last().is_none_or(|(last, _)| *last != work) {
            members.push((work, Vec::new()));
        }
        if let (Some(instance), Some((_, shown))) = (instance, members.last_mut()) {
            shown.push(InstanceId(instance));
        }
    }
    Ok(members)
}

/// The families of these heads in the given order: complete, or with only the Works in
/// `only` when given.
fn load(
    c: &Connection,
    heads: Vec<FamilyCursor>,
    only: Option<&[i64]>,
) -> Result<Vec<Family>, ReadFailure> {
    let hub_ids: Vec<i64> = heads
        .iter()
        .filter_map(|cursor| match cursor.head {
            FamilyHead::Hub(hub) => Some(hub.0),
            FamilyHead::Work(_) => None,
        })
        .collect();
    let hub_titles = hub_titles(c, &hub_ids)?;
    let mut works = works_of(c, &heads, &hub_ids, only)?;
    let mut families = Vec::with_capacity(heads.len());
    for cursor in heads {
        let (hub_title, members) = match cursor.head {
            FamilyHead::Hub(hub) => (
                hub_titles.get(&hub.0).cloned(),
                works.remove(&Owner::Hub(hub.0)).unwrap_or_default(),
            ),
            FamilyHead::Work(work) => {
                (None, works.remove(&Owner::Work(work.0)).unwrap_or_default())
            }
        };
        families.push(Family {
            cursor,
            hub_title,
            works: members,
        });
    }
    Ok(families)
}

/// The next `limit` heads: Hubs and Works outside a Hub, merged in listing order. Each side
/// reads at most `limit` rows from its own index.
fn heads_after(
    c: &Connection,
    after: Option<&FamilyCursor>,
    limit: NonZeroUsize,
) -> Result<Vec<FamilyCursor>, ReadFailure> {
    // Hubs come before Works with the same key, so after a Work no Hub of its key is left,
    // and after a Hub every Work of its key still is.
    let (key, hub_after, work_after) = match after {
        None => ("", i64::MIN, i64::MIN),
        Some(cursor) => match cursor.head {
            FamilyHead::Hub(hub) => (cursor.sort_key.as_str(), hub.0, i64::MIN),
            FamilyHead::Work(work) => (cursor.sort_key.as_str(), i64::MAX, work.0),
        },
    };
    let limit = i64::try_from(limit.get()).unwrap_or(i64::MAX);
    let mut statement = c.prepare_cached(
        "SELECT kind, id, sort_key FROM (
             SELECT * FROM (
                 SELECT 0 AS kind, id, sort_key FROM hubs
                 WHERE (sort_key, id) > (?1, ?2) ORDER BY sort_key, id LIMIT ?4)
             UNION ALL
             SELECT * FROM (
                 SELECT 1 AS kind, id, sort_key FROM works
                 WHERE hub_id IS NULL AND (sort_key, id) > (?1, ?3) ORDER BY sort_key, id
                 LIMIT ?4))
         ORDER BY sort_key, kind, id LIMIT ?4",
    )?;
    let heads = statement
        .query_map(params![key, hub_after, work_after, limit], |row| {
            let id: i64 = row.get(1)?;
            let head = if row.get::<_, i64>(0)? == 0 {
                FamilyHead::Hub(HubId(id))
            } else {
                FamilyHead::Work(WorkId(id))
            };
            Ok(FamilyCursor {
                sort_key: row.get(2)?,
                head,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(heads)
}

/// `?, ?, ?` for `n` values; the values themselves are always bound as parameters.
fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

fn hub_titles(c: &Connection, hubs: &[i64]) -> Result<BTreeMap<i64, String>, ReadFailure> {
    if hubs.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = format!(
        "SELECT id, title FROM hubs WHERE id IN ({})",
        placeholders(hubs.len())
    );
    let mut statement = c.prepare(&sql)?;
    let titles = statement
        .query_map(params_from_iter(hubs), |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(titles)
}

/// Whose family a Work belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Hub(i64),
    Work(i64),
}

/// The Works of the page, complete with languages, subjects, Instances and Items, by
/// family.
fn works_of(
    c: &Connection,
    heads: &[FamilyCursor],
    hubs: &[i64],
    only: Option<&[i64]>,
) -> Result<BTreeMap<Owner, Vec<FamilyWork>>, ReadFailure> {
    let lone: Vec<i64> = heads
        .iter()
        .filter_map(|cursor| match cursor.head {
            FamilyHead::Work(work) => Some(work.0),
            FamilyHead::Hub(_) => None,
        })
        .collect();
    let mut rows = Vec::new();
    for (column, ids) in [("id", &lone), ("hub_id", &hubs.to_vec())] {
        if ids.is_empty() {
            continue;
        }
        // `column` is one of two constants above, never input.
        let sql = format!(
            "SELECT works.id, works.hub_id, works.title, works.classification,
                    main.kind, main.heading, main.id, works.audience, works.summary,
                    EXISTS (SELECT 1 FROM contributions
                            WHERE work_id = works.id AND is_primary = 1)
             FROM works
             LEFT JOIN agents main ON main.id =
                    (SELECT agent_id FROM contributions
                     WHERE contributions.work_id = works.id
                     ORDER BY is_primary DESC, position LIMIT 1)
             WHERE works.{column} IN ({}){} ORDER BY works.id",
            placeholders(ids.len()),
            only.map_or_else(String::new, |only| format!(
                " AND works.id IN ({})",
                placeholders(only.len())
            ))
        );
        let mut statement = c.prepare(&sql)?;
        let parameters = ids.iter().chain(only.unwrap_or_default());
        let found = statement
            .query_map(params_from_iter(parameters), |row| {
                let id: i64 = row.get(0)?;
                let hub: Option<i64> = row.get(1)?;
                Ok((
                    hub.map_or(Owner::Work(id), Owner::Hub),
                    FamilyWork {
                        id: WorkId(id),
                        title: row.get(2)?,
                        classification: row.get(3)?,
                        main_contributor: main_contributor(row.get(4)?, row.get(5)?)?,
                        main_agent: row.get::<_, Option<i64>>(6)?.map(AgentId),
                        main_entry: row.get(9)?,
                        main_roles: Vec::new(),
                        other_agents: Vec::new(),
                        languages: Vec::new(),
                        other_titles: Vec::new(),
                        genres: Vec::new(),
                        audience: row.get(7)?,
                        summary: row.get(8)?,
                        coverage: Vec::new(),
                        subjects: Vec::new(),
                        instances: Vec::new(),
                    },
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.extend(found);
    }
    let ids: Vec<i64> = rows.iter().map(|(_, work)| work.id.0).collect();
    let mut languages = by_owner(
        c,
        "SELECT work_id, terms.code FROM work_languages
         JOIN terms ON terms.id = work_languages.language
         WHERE work_id IN ({}) ORDER BY work_id, position",
        &ids,
    )?;
    let mut subjects = subjects_of(c, &ids)?;
    let mut agents = agents_of(c, &ids)?;
    let mut instances = instances_of(c, &ids)?;
    let mut families: BTreeMap<Owner, Vec<FamilyWork>> = BTreeMap::new();
    for (owner, mut work) in rows {
        work.languages = languages.remove(&work.id.0).unwrap_or_default();
        work.subjects = subjects.remove(&work.id.0).unwrap_or_default();
        let contributors = agents.remove(&work.id.0).unwrap_or_default();
        share_agents(&mut work, contributors);
        work.instances = instances.remove(&work.id.0).unwrap_or_default();
        let description = read_description(
            c,
            EntityRef {
                entity: EntityKind::Work,
                id: work.id.0,
            },
        )?;
        work.other_titles = other_titles(&[&description]);
        work.genres = genres(&description);
        work.coverage = labels(&description, "geographicCoverage");
        if work.audience.is_none() {
            let audiences = labels(&description, "intendedAudience");
            work.audience = (!audiences.is_empty()).then(|| audiences.join(" / "));
        }
        families.entry(owner).or_default().push(work);
    }
    Ok(families)
}

/// Text values grouped by their owner id, in query order. `sql` has one `{}` for the id
/// placeholders and selects the owner id, then the value.
fn by_owner(
    c: &Connection,
    sql: &str,
    ids: &[i64],
) -> Result<BTreeMap<i64, Vec<String>>, ReadFailure> {
    let mut grouped: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let sql = sql.replace("{}", &placeholders(ids.len()));
    let mut statement = c.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(ids))?;
    while let Some(row) = rows.next()? {
        grouped.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    Ok(grouped)
}

/// The subjects of these Works, by Work, in order.
fn subjects_of(
    c: &Connection,
    works: &[i64],
) -> Result<BTreeMap<i64, Vec<ShownSubject>>, ReadFailure> {
    grouped_subjects(
        c,
        "SELECT work_id, subjects.id, subjects.kind, subjects.heading FROM work_subjects
         JOIN subjects ON subjects.id = work_subjects.subject_id
         WHERE work_id IN ($ids) ORDER BY work_id, position",
        works,
    )
}

/// The places of publication of these editions, by Instance, in order (authorities.md,
/// item 101).
fn edition_places_of(
    c: &Connection,
    editions: &[i64],
) -> Result<BTreeMap<i64, Vec<ShownSubject>>, ReadFailure> {
    grouped_subjects(
        c,
        "SELECT instance_id, subjects.id, subjects.kind, subjects.heading FROM instance_places
         JOIN subjects ON subjects.id = instance_places.subject_id
         WHERE instance_id IN ($ids) ORDER BY instance_id, position",
        editions,
    )
}

/// The subjects `sql` reads for `owners`, whose place in it is `$ids`.
fn grouped_subjects(
    c: &Connection,
    sql: &str,
    owners: &[i64],
) -> Result<BTreeMap<i64, Vec<ShownSubject>>, ReadFailure> {
    let mut grouped: BTreeMap<i64, Vec<ShownSubject>> = BTreeMap::new();
    if owners.is_empty() {
        return Ok(grouped);
    }
    let mut statement = c.prepare(&sql.replace("$ids", &placeholders(owners.len())))?;
    let mut rows = statement.query(params_from_iter(owners))?;
    while let Some(row) = rows.next()? {
        let code: u8 = row.get(2)?;
        let kind = SubjectKind::from_code(code).ok_or(ReadFailure::UnknownCode {
            what: "subject kind",
            code,
        })?;
        grouped.entry(row.get(0)?).or_default().push(ShownSubject {
            id: SubjectId(row.get(1)?),
            kind,
            heading: row.get(3)?,
        });
    }
    Ok(grouped)
}

/// The contributors of these Works, by Work, in contribution order.
fn agents_of(c: &Connection, works: &[i64]) -> Result<BTreeMap<i64, Vec<ShownAgent>>, ReadFailure> {
    grouped_agents(
        c,
        concat!(
            "SELECT work_id, agents.id, agents.kind, agents.heading, ",
            role_said!("contributions", "terms"),
            " FROM contributions
              JOIN agents ON agents.id = contributions.agent_id
              LEFT JOIN terms ON terms.id = contributions.role
              WHERE work_id IN ($ids) ORDER BY work_id, position"
        ),
        works,
    )
}

/// The contributors of these editions, by Instance, in order (authorities.md, item 93).
fn edition_agents_of(
    c: &Connection,
    editions: &[i64],
) -> Result<BTreeMap<i64, Vec<ShownAgent>>, ReadFailure> {
    grouped_agents(
        c,
        concat!(
            "SELECT instance_id, agents.id, agents.kind, agents.heading, ",
            role_said!("instance_contributions", "terms"),
            " FROM instance_contributions
              JOIN agents ON agents.id = instance_contributions.agent_id
              LEFT JOIN terms ON terms.id = instance_contributions.role
              WHERE instance_id IN ($ids) ORDER BY instance_id, position"
        ),
        editions,
    )
}

/// The agents `sql` reads for `owners`, whose place in it is `$ids`.
fn grouped_agents(
    c: &Connection,
    sql: &str,
    owners: &[i64],
) -> Result<BTreeMap<i64, Vec<ShownAgent>>, ReadFailure> {
    let mut grouped: BTreeMap<i64, Vec<ShownAgent>> = BTreeMap::new();
    if owners.is_empty() {
        return Ok(grouped);
    }
    let mut statement = c.prepare(&sql.replace("$ids", &placeholders(owners.len())))?;
    let mut rows = statement.query(params_from_iter(owners))?;
    while let Some(row) = rows.next()? {
        let code: u8 = row.get(2)?;
        let kind = AgentKind::from_code(code).ok_or(ReadFailure::UnknownCode {
            what: "agent kind",
            code,
        })?;
        grouped.entry(row.get(0)?).or_default().push(ShownAgent {
            id: AgentId(row.get(1)?),
            kind,
            heading: row.get(3)?,
            roles: row.get::<_, Option<String>>(4)?.into_iter().collect(),
        });
    }
    Ok(grouped)
}

/// Gives `work` its contributors in order. The main one has its own block, and an agent with
/// two roles is one block with both.
fn share_agents(work: &mut FamilyWork, agents: Vec<ShownAgent>) {
    for agent in agents {
        if Some(agent.id) == work.main_agent {
            add_roles(&mut work.main_roles, agent.roles);
        } else {
            share_agent(&mut work.other_agents, agent);
        }
    }
}

/// Adds `agent` to `shown`, or its roles to the one already there.
fn share_agent(shown: &mut Vec<ShownAgent>, agent: ShownAgent) {
    if let Some(known) = shown.iter_mut().find(|known| known.id == agent.id) {
        add_roles(&mut known.roles, agent.roles);
    } else {
        shown.push(agent);
    }
}

/// Adds the roles `known` has not yet, in order.
fn add_roles(known: &mut Vec<String>, roles: Vec<String>) {
    for role in roles {
        if !known.contains(&role) {
            known.push(role);
        }
    }
}

/// The Instances of these Works with their Items, by Work, in id order.
fn instances_of(
    c: &Connection,
    works: &[i64],
) -> Result<BTreeMap<i64, Vec<FamilyInstance>>, ReadFailure> {
    let mut grouped: BTreeMap<i64, Vec<FamilyInstance>> = BTreeMap::new();
    if works.is_empty() {
        return Ok(grouped);
    }
    let sql = format!(
        "SELECT work_id, id, row_version, title, edition, publisher, date,
                (SELECT value FROM instance_identifiers
                 WHERE instance_id = instances.id AND kind = ?
                 ORDER BY position LIMIT 1),
                place, extent, series,
                EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id),
                opac_hidden
         FROM instances WHERE work_id IN ({}) ORDER BY id",
        placeholders(works.len())
    );
    let isbn = i64::from(IdentifierKind::Isbn.code());
    let parameters = std::iter::once(&isbn).chain(works);
    let mut statement = c.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(parameters))?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let flagged: bool = row.get(12)?;
        found.push((
            row.get::<_, i64>(0)?,
            FamilyInstance {
                id: InstanceId(row.get(1)?),
                version: row.get(2)?,
                title: row.get(3)?,
                edition: row.get(4)?,
                place: row.get(8)?,
                publisher: row.get(5)?,
                date: row.get(6)?,
                extent: row.get(9)?,
                responsibility: None,
                series: row.get(10)?,
                material: Material::default(),
                isbn: row.get(7)?,
                items: Vec::new(),
                agents: Vec::new(),
                places: Vec::new(),
                opac_hidden: flagged,
                elsewhere: 0,
                hidden_by_rule: row.get::<_, bool>(11)? && !flagged,
            },
        ));
    }
    let ids: Vec<i64> = found.iter().map(|(_, instance)| instance.id.0).collect();
    let mut items = items_of(c, &ids)?;
    let mut agents = edition_agents_of(c, &ids)?;
    let mut places = edition_places_of(c, &ids)?;
    for (work, mut instance) in found {
        for agent in agents.remove(&instance.id.0).unwrap_or_default() {
            share_agent(&mut instance.agents, agent);
        }
        instance.places = places.remove(&instance.id.0).unwrap_or_default();
        let described = |entity, id| read_description(c, EntityRef { entity, id });
        let edition = described(EntityKind::Instance, instance.id.0)?;
        instance.material = material_of(&described(EntityKind::Work, work)?, &edition);
        instance.extent = physical_description(instance.extent.as_deref(), &edition);
        instance.responsibility = labels(&edition, "responsibilityStatement")
            .into_iter()
            .next();
        instance.items = items.remove(&instance.id.0).unwrap_or_default();
        grouped.entry(work).or_default().push(instance);
    }
    Ok(grouped)
}

/// The main contributor of a row, with its kind of agent.
fn main_contributor(
    kind: Option<u8>,
    heading: Option<String>,
) -> Result<Option<(AgentKind, String)>, rusqlite::Error> {
    let (Some(code), Some(heading)) = (kind, heading) else {
        return Ok(None);
    };
    // Written by this store from an `AgentKind`; another number is a newer schema.
    let kind = AgentKind::from_code(code).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Integer,
            format!("unknown agent kind {code}").into(),
        )
    })?;
    Ok(Some((kind, heading)))
}

fn items_of(
    c: &Connection,
    instances: &[i64],
) -> Result<BTreeMap<i64, Vec<ItemView>>, ReadFailure> {
    items_by(c, "instance_id", instances)
}

/// One Item with its status now, for the list of cords
/// (docs/specs/catalog/cord-list.md, item 5).
pub(crate) fn item_view(c: &Connection, id: ItemId) -> Result<Option<ItemView>, ReadFailure> {
    Ok(items_by(c, "id", &[id.0])?.into_values().flatten().next())
}

/// The Items whose `column`, one of the two constants above and never input, is one of
/// `ids`, by Instance.
fn items_by(
    c: &Connection,
    column: &str,
    ids: &[i64],
) -> Result<BTreeMap<i64, Vec<ItemView>>, ReadFailure> {
    let mut grouped: BTreeMap<i64, Vec<ItemView>> = BTreeMap::new();
    if ids.is_empty() {
        return Ok(grouped);
    }
    let sql = format!(
        "SELECT items.instance_id, items.id, barcode, inventory_number, items.home_branch,
                items.policy_id, call_number, items.sublocation_id, not_for_loan, damaged,
                lost, withdrawn, restricted, {}, {}, items.collection_id,
                items.acquired_on,
                EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = items.id),
                item_sources.source, items.holding_branch
         FROM items LEFT JOIN item_sources ON item_sources.item_id = items.id
         WHERE items.{column} IN ({}) ORDER BY items.id",
        crate::catalog::DUE,
        crate::catalog::MOVEMENT,
        placeholders(ids.len())
    );
    let mut statement = c.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(ids))?;
    while let Some(row) = rows.next()? {
        grouped.entry(row.get(0)?).or_default().push(ItemView {
            id: ItemId(row.get(1)?),
            barcode: row.get(2)?,
            inventory_number: row.get(3)?,
            home_branch: BranchId(row.get(4)?),
            holding_branch: BranchId(row.get(19)?),
            policy: PolicyId(row.get(5)?),
            call_number: row.get(6)?,
            location: row.get::<_, Option<i64>>(7)?.map(SublocationId),
            collection: row.get::<_, Option<i64>>(15)?.map(CollectionId),
            status: status_at(row, 8)?,
            due: crate::catalog::loaned_until(row, 13)?,
            movement: crate::catalog::movement_at(row, 14)?,
            acquired_on: row.get(16)?,
            source: crate::gifts::source_at(row, 18)?,
            opac_hidden: row.get(17)?,
            courses: Vec::new(),
            taken: Vec::new(),
        });
    }
    crate::course_rules::fill(c, grouped.values_mut().flatten())?;
    Ok(grouped)
}
