// SPDX-License-Identifier: GPL-3.0-or-later
//! The relations of a block of the canvas (docs/specs/catalog/cord-list.md): the ends of
//! every relation are read as ids, and only those of the page asked are read in full.

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::cords::{
    Block, Cord, CordContribution, CordEnd, CordFamily, CordList, CordReader, Relation,
    WorkContributors,
};
use elzevir_app::description::series_titles;
use elzevir_app::host_view::{DescribedHost, HostEntry, ShownHost};
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::{
    AgentId, AgentKind, HubId, InstanceId, ItemId, SubjectId, SubjectKind, WorkId, WorkRelationKind,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::ElzevirStore;
use crate::catalog::ReadFailure;
use crate::links::Owner;
use crate::role_said::role_said;
use crate::statements::read_description;

impl CordReader for ElzevirStore {
    fn cords(
        &self,
        block: Block,
        from: usize,
        limit: usize,
    ) -> Result<Option<CordList>, CatalogReadError> {
        self.readers()
            .read(|c| list(c, block, from, limit))
            .map_err(|error: ReadFailure| CatalogReadError(error.to_string()))
    }

    fn contributors(&self, work: WorkId) -> Result<Option<WorkContributors>, CatalogReadError> {
        self.readers()
            .read(|c| contributors(c, work))
            .map_err(|error: ReadFailure| CatalogReadError(error.to_string()))
    }
}

fn contributors(c: &Connection, work: WorkId) -> Result<Option<WorkContributors>, ReadFailure> {
    let Some(version) = version(c, work)? else {
        return Ok(None);
    };
    let agents = ids(
        c,
        "SELECT agent_id FROM contributions WHERE work_id = ?1 ORDER BY position",
        work.0,
    )?;
    let contributions = agents
        .into_iter()
        .map(AgentId)
        .zip(crate::export::contributions(c, work.0)?)
        .collect();
    Ok(Some(WorkContributors {
        version,
        contributions,
    }))
}

fn version(c: &Connection, work: WorkId) -> Result<Option<i64>, ReadFailure> {
    Ok(
        c.prepare_cached("SELECT row_version FROM works WHERE id = ?1")?
            .query_row(params![work.0], |row| row.get(0))
            .optional()?,
    )
}

/// A relation before it is read in full.
enum Edge {
    /// To a block of the catalog.
    To(Relation, Block),
    /// A linking entry, of the block or of another that names it.
    Link(crate::links::Edge),
    /// Already whole: a host entry or a series.
    Whole(Box<Cord>),
}

fn list(
    c: &Connection,
    block: Block,
    from: usize,
    limit: usize,
) -> Result<Option<CordList>, ReadFailure> {
    let Some(of) = end(c, block)? else {
        return Ok(None);
    };
    let edges = edges(c, block)?;
    let total = edges.len();
    // An authority is shown by the family of the first Work that names it.
    let family = match (block, edges.first()) {
        (Block::Agent(_) | Block::Subject(_), Some(Edge::To(_, first))) => family(c, *first)?,
        _ => family(c, block)?,
    };
    let mut cords = Vec::new();
    for edge in edges.into_iter().skip(from).take(limit) {
        match edge {
            Edge::Whole(cord) => cords.push(*cord),
            Edge::Link(link) => cords.push(linked(c, block, link)?),
            Edge::To(relation, other) => {
                if let Some(to) = end(c, other)? {
                    // An authority has no family of its own: it is in the one of the list.
                    let own = match other {
                        Block::Agent(_) | Block::Subject(_) => family.clone(),
                        _ => self::family(c, other)?,
                    };
                    let mut cord = Cord::new(relation, to, own);
                    complete(c, block, other, &mut cord)?;
                    cords.push(cord);
                }
            }
        }
    }
    Ok(Some(CordList {
        of,
        family,
        total,
        cords,
    }))
}

/// Adds the roles of a contribution and the place of a part.
fn complete(
    c: &Connection,
    block: Block,
    other: Block,
    cord: &mut Cord,
) -> Result<(), ReadFailure> {
    match (block, other) {
        (Block::Work(work), Block::Agent(agent)) | (Block::Agent(agent), Block::Work(work)) => {
            let (roles, contributions) = roles(c, work, agent)?;
            cord.roles = roles;
            // One of several contributions is not told apart by the line (item 19).
            if contributions == 1 {
                cord.contribution = version(c, work)?.map(|version| CordContribution {
                    work,
                    agent,
                    version,
                });
            }
        }
        (Block::Instance(edition), Block::Agent(agent))
        | (Block::Agent(agent), Block::Instance(edition)) => {
            cord.roles = edition_roles(c, edition, agent)?;
        }
        (Block::Instance(host), Block::Instance(part)) => {
            cord.place = crate::host_view::place_in(c, host, part)?;
        }
        _ => {}
    }
    Ok(())
}

/// The relations of `block`, in the order of item 2.
fn edges(c: &Connection, block: Block) -> Result<Vec<Edge>, ReadFailure> {
    match block {
        Block::Hub(hub) => Ok(to(
            Relation::HasExpression,
            ids(
                c,
                "SELECT id FROM works WHERE hub_id = ?1 ORDER BY id",
                hub.0,
            )?,
            |id| Block::Work(WorkId(id)),
        )),
        Block::Work(work) => work_edges(c, work),
        Block::Instance(instance) => instance_edges(c, instance),
        Block::Item(item) => Ok(to(
            Relation::ItemOf,
            ids(c, "SELECT instance_id FROM items WHERE id = ?1", item.0)?,
            |id| Block::Instance(InstanceId(id)),
        )),
        Block::Agent(agent) => {
            let mut statement = c.prepare_cached(
                "SELECT w.id, max(k.is_primary) FROM contributions k
                 JOIN works w ON w.id = k.work_id
                 WHERE k.agent_id = ?1 GROUP BY w.id ORDER BY w.sort_key, w.id",
            )?;
            let mut edges: Vec<Edge> = statement
                .query_map(params![agent.0], |row| {
                    let relation = if row.get(1)? {
                        Relation::MainEntryOf
                    } else {
                        Relation::ContributesTo
                    };
                    Ok(Edge::To(relation, Block::Work(WorkId(row.get(0)?))))
                })?
                .collect::<Result<_, _>>()?;
            // Then the editions that name it themselves (authorities.md, item 93).
            edges.extend(to(
                Relation::ContributesTo,
                ids(
                    c,
                    "SELECT i.id FROM instances i JOIN works w ON w.id = i.work_id
                     WHERE i.id IN (SELECT instance_id FROM instance_contributions
                                    WHERE agent_id = ?1)
                     ORDER BY w.sort_key, w.id, i.id",
                    agent.0,
                )?,
                |id| Block::Instance(InstanceId(id)),
            ));
            Ok(edges)
        }
        Block::Subject(subject) => {
            let mut edges = to(
                Relation::SubjectOf,
                ids(
                    c,
                    "SELECT id FROM works
                     WHERE id IN (SELECT work_id FROM work_subjects WHERE subject_id = ?1)
                     ORDER BY sort_key, id",
                    subject.0,
                )?,
                |id| Block::Work(WorkId(id)),
            );
            // Then the editions published there (authorities.md, item 101).
            edges.extend(to(
                Relation::PlaceOfPublicationOf,
                ids(
                    c,
                    "SELECT i.id FROM instances i JOIN works w ON w.id = i.work_id
                     WHERE i.id IN (SELECT instance_id FROM instance_places
                                    WHERE subject_id = ?1)
                     ORDER BY w.sort_key, w.id, i.id",
                    subject.0,
                )?,
                |id| Block::Instance(InstanceId(id)),
            ));
            Ok(edges)
        }
    }
}

fn work_edges(c: &Connection, work: WorkId) -> Result<Vec<Edge>, ReadFailure> {
    let mut edges = to(
        Relation::ExpressionOf,
        ids(
            c,
            "SELECT hub_id FROM works WHERE id = ?1 AND hub_id IS NOT NULL",
            work.0,
        )?,
        |id| Block::Hub(HubId(id)),
    );
    // Each agent once, the main entry first, as the canvas gives it one block.
    let contributors: Vec<(i64, bool)> = c
        .prepare_cached(
            "SELECT agent_id, max(is_primary) FROM contributions WHERE work_id = ?1
             GROUP BY agent_id ORDER BY max(is_primary) DESC, min(position)",
        )?
        .query_map(params![work.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    edges.extend(contributors.into_iter().map(|(agent, main)| {
        let relation = if main {
            Relation::WrittenBy
        } else {
            Relation::Contribution
        };
        Edge::To(relation, Block::Agent(AgentId(agent)))
    }));
    edges.extend(to(
        Relation::About,
        ids(
            c,
            "SELECT subject_id FROM work_subjects WHERE work_id = ?1
             GROUP BY subject_id ORDER BY min(position)",
            work.0,
        )?,
        |id| Block::Subject(SubjectId(id)),
    ));
    edges.extend(to(
        Relation::HasInstance,
        ids(
            c,
            "SELECT id FROM instances WHERE work_id = ?1 ORDER BY id",
            work.0,
        )?,
        |id| Block::Instance(InstanceId(id)),
    ));
    edges.extend(related(
        c,
        "SELECT kind, related_work_id FROM work_relations WHERE work_id = ?1
         GROUP BY kind, related_work_id ORDER BY min(position)",
        work,
        Relation::Work,
    )?);
    edges.extend(related(
        c,
        "SELECT DISTINCT r.kind, w.id FROM work_relations r JOIN works w ON w.id = r.work_id
         WHERE r.related_work_id = ?1 ORDER BY r.kind, w.sort_key, w.id",
        work,
        Relation::WorkInverse,
    )?);
    let description = read_description(
        c,
        EntityRef {
            entity: EntityKind::Work,
            id: work.0,
        },
    )?;
    edges.extend(links(c, Owner::Work(work.0))?);
    edges.extend(
        series_titles(&description)
            .into_iter()
            .map(|title| described(Relation::InSeries, title)),
    );
    Ok(edges)
}

fn instance_edges(c: &Connection, instance: InstanceId) -> Result<Vec<Edge>, ReadFailure> {
    let mut edges = to(
        Relation::InstanceOf,
        ids(c, "SELECT work_id FROM instances WHERE id = ?1", instance.0)?,
        |id| Block::Work(WorkId(id)),
    );
    edges.extend(to(
        Relation::Contribution,
        ids(
            c,
            "SELECT agent_id FROM instance_contributions WHERE instance_id = ?1
             GROUP BY agent_id ORDER BY min(position)",
            instance.0,
        )?,
        |id| Block::Agent(AgentId(id)),
    ));
    edges.extend(to(
        Relation::PublishedIn,
        ids(
            c,
            "SELECT subject_id FROM instance_places WHERE instance_id = ?1 ORDER BY position",
            instance.0,
        )?,
        |id| Block::Subject(SubjectId(id)),
    ));
    for entry in crate::host_view::hosts(c, instance)?.entries {
        edges.push(host_edge(c, entry)?);
    }
    edges.extend(to(
        Relation::HasItem,
        ids(
            c,
            "SELECT id FROM items WHERE instance_id = ?1 ORDER BY id",
            instance.0,
        )?,
        |id| Block::Item(ItemId(id)),
    ));
    edges.extend(
        crate::host_view::parts_in_order(c, instance)?
            .into_iter()
            .map(|part| Edge::To(Relation::HasPart, Block::Instance(part))),
    );
    edges.extend(links(c, Owner::Instance(instance.0))?);
    Ok(edges)
}

/// The linking entries of a Work or an Instance, and those that name it.
fn links(c: &Connection, owner: Owner) -> Result<Vec<Edge>, ReadFailure> {
    let links = crate::links::edges(c, owner, None)?;
    Ok(links.into_iter().map(Edge::Link).collect())
}

/// A linking entry of `block`: to the block at the other end when it is in the catalog,
/// else to its description.
fn linked(c: &Connection, block: Block, link: crate::links::Edge) -> Result<Cord, ReadFailure> {
    let other = match (block, link.to) {
        (Block::Work(_), Some(to)) => ids(c, "SELECT work_id FROM instances WHERE id = ?1", to.0)?
            .first()
            .map(|&work| Block::Work(WorkId(work))),
        (_, to) => to.map(Block::Instance),
    };
    let (to, family) = match other {
        Some(other) => (end(c, other)?, family(c, other)?),
        None => (None, None),
    };
    let (text, place, described) = link.entry.map_or_else(Default::default, |entry| {
        (entry.text, entry.place, entry.described)
    });
    Ok(Cord {
        relationship: text,
        place,
        ..Cord::new(
            Relation::Linked(link.relationship),
            to.unwrap_or_else(|| CordEnd::Described(name(described))),
            family,
        )
    })
}

/// A described resource by its title, else by its control numbers.
fn name(described: DescribedHost) -> String {
    described
        .title
        .unwrap_or_else(|| described.numbers.join(", "))
}

/// A host entry: the host's Instance when it is linked, else its description.
fn host_edge(c: &Connection, entry: HostEntry) -> Result<Edge, ReadFailure> {
    let HostEntry {
        relationship,
        host,
        place,
    } = entry;
    let (to, family) = match host {
        ShownHost::Linked(linked) => {
            let block = Block::Instance(linked.instance);
            let to = end(c, block)?.unwrap_or(CordEnd::Described(linked.title));
            (to, family(c, block)?)
        }
        ShownHost::Described(host) => (CordEnd::Described(name(host)), None),
    };
    Ok(Edge::Whole(Box::new(Cord {
        relationship,
        place,
        ..Cord::new(Relation::ContainedIn, to, family)
    })))
}

fn described(relation: Relation, title: String) -> Edge {
    Edge::Whole(Box::new(Cord::new(
        relation,
        CordEnd::Described(title),
        None,
    )))
}

fn to(relation: Relation, ids: Vec<i64>, block: fn(i64) -> Block) -> Vec<Edge> {
    ids.into_iter()
        .map(|id| Edge::To(relation, block(id)))
        .collect()
}

fn ids(c: &Connection, sql: &str, id: i64) -> Result<Vec<i64>, ReadFailure> {
    Ok(c.prepare_cached(sql)?
        .query_map(params![id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

fn related(
    c: &Connection,
    sql: &str,
    work: WorkId,
    relation: fn(WorkRelationKind) -> Relation,
) -> Result<Vec<Edge>, ReadFailure> {
    let rows: Vec<(u8, i64)> = c
        .prepare_cached(sql)?
        .query_map(params![work.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(code, other)| {
            let kind = WorkRelationKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "work relation",
                code,
            })?;
            Ok(Edge::To(relation(kind), Block::Work(WorkId(other))))
        })
        .collect()
}

/// The relator terms of `agent` in `work`, as catalogued, each once, in order; and how many
/// contributions it has there.
fn roles(
    c: &Connection,
    work: WorkId,
    agent: AgentId,
) -> Result<(Vec<String>, usize), ReadFailure> {
    let rows: Vec<Option<String>> = c
        .prepare_cached(concat!(
            "SELECT ",
            role_said!("c", "t"),
            "
             FROM contributions c LEFT JOIN terms t ON t.id = c.role
             WHERE c.work_id = ?1 AND c.agent_id = ?2 ORDER BY c.position"
        ))?
        .query_map(params![work.0, agent.0], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let contributions = rows.len();
    Ok((each_once(rows), contributions))
}

/// The same of `agent` in the edition `edition`.
fn edition_roles(
    c: &Connection,
    edition: InstanceId,
    agent: AgentId,
) -> Result<Vec<String>, ReadFailure> {
    let rows = c
        .prepare_cached(concat!(
            "SELECT ",
            role_said!("c", "t"),
            "
             FROM instance_contributions c LEFT JOIN terms t ON t.id = c.role
             WHERE c.instance_id = ?1 AND c.agent_id = ?2 ORDER BY c.position"
        ))?
        .query_map(params![edition.0, agent.0], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(each_once(rows))
}

fn each_once(said: Vec<Option<String>>) -> Vec<String> {
    let mut roles: Vec<String> = Vec::new();
    for role in said.into_iter().flatten() {
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}

/// The family that shows `block`: its Hub's, else its Work's. An authority has none.
fn family(c: &Connection, block: Block) -> Result<Option<CordFamily>, ReadFailure> {
    const OF_WORK: &str = "SELECT w.id, w.title, h.id, h.title FROM works w
         LEFT JOIN hubs h ON h.id = w.hub_id WHERE w.id = ";
    let (sql, id) = match block {
        Block::Hub(hub) => (
            "SELECT 0, '', id, title FROM hubs WHERE id = ?1".to_owned(),
            hub.0,
        ),
        Block::Work(work) => (format!("{OF_WORK}?1"), work.0),
        Block::Instance(instance) => (
            format!("{OF_WORK}(SELECT work_id FROM instances WHERE id = ?1)"),
            instance.0,
        ),
        Block::Item(item) => (
            format!(
                "{OF_WORK}(SELECT work_id FROM instances
                 WHERE id = (SELECT instance_id FROM items WHERE id = ?1))"
            ),
            item.0,
        ),
        Block::Agent(_) | Block::Subject(_) => return Ok(None),
    };
    Ok(c.prepare_cached(&sql)?
        .query_row(params![id], |row| {
            Ok(match row.get::<_, Option<i64>>(2)? {
                Some(hub) => CordFamily {
                    head: FamilyHead::Hub(HubId(hub)),
                    title: row.get(3)?,
                },
                None => CordFamily {
                    head: FamilyHead::Work(WorkId(row.get(0)?)),
                    title: row.get(1)?,
                },
            })
        })
        .optional()?)
}

/// What the list says of a block; `None` when there is no such block.
fn end(c: &Connection, block: Block) -> Result<Option<CordEnd>, ReadFailure> {
    let title = |sql: &str, id: i64| {
        c.prepare_cached(sql)?
            .query_row(params![id], |row| row.get::<_, String>(0))
            .optional()
    };
    let heading = |sql: &str, id: i64| {
        c.prepare_cached(sql)?
            .query_row(params![id], |row| {
                Ok((row.get::<_, u8>(0)?, row.get::<_, String>(1)?))
            })
            .optional()
    };
    Ok(match block {
        Block::Hub(id) => {
            title("SELECT title FROM hubs WHERE id = ?1", id.0)?.map(|t| CordEnd::Hub(id, t))
        }
        Block::Work(id) => {
            title("SELECT title FROM works WHERE id = ?1", id.0)?.map(|t| CordEnd::Work(id, t))
        }
        Block::Instance(id) => c
            .prepare_cached("SELECT title, edition, date FROM instances WHERE id = ?1")?
            .query_row(params![id.0], |row| {
                Ok(CordEnd::Instance {
                    id,
                    title: row.get(0)?,
                    edition: row.get(1)?,
                    date: row.get(2)?,
                })
            })
            .optional()?,
        Block::Item(id) => crate::listing::item_view(c, id)?.map(|item| CordEnd::Item {
            id,
            signal: item.signal(),
            barcode: item.barcode,
            inventory_number: item.inventory_number,
            call_number: item.call_number,
        }),
        Block::Agent(id) => {
            match heading("SELECT kind, heading FROM agents WHERE id = ?1", id.0)? {
                Some((code, heading)) => {
                    let kind = AgentKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                        what: "agent kind",
                        code,
                    })?;
                    Some(CordEnd::Agent(id, kind, heading))
                }
                None => None,
            }
        }
        Block::Subject(id) => {
            match heading("SELECT kind, heading FROM subjects WHERE id = ?1", id.0)? {
                Some((code, heading)) => {
                    let kind = SubjectKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                        what: "subject kind",
                        code,
                    })?;
                    Some(CordEnd::Subject(id, kind, heading))
                }
                None => None,
            }
        }
    })
}
