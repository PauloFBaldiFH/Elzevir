// SPDX-License-Identifier: GPL-3.0-or-later
//! What an image names and may no longer be the same (docs/specs/catalog/record-bin.md,
//! item 13). A number of an authority or of a registry row is trusted only while the audit
//! log says it still names the same thing: once deleted or merged, SQLite may have given it
//! to another.

use elzevir_app::catalog::NewWorkRelation;
use elzevir_app::entity_image::{AgentImage, Named, SubjectImage};
use elzevir_app::record_bin::{MissingLink, Unfit};
use elzevir_domain::catalog::{Vocabulary, WorkId};
use elzevir_domain::statement::{self, Description, EntityKind, Statement, Value};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::catalog::{name_parts_column, optional_term, subdivisions_column};
use crate::next_id::next_id;
use crate::statements::current_version;

/// What no longer fits, in the order it is found, each once.
#[derive(Default)]
pub(super) struct Unfits(Vec<Unfit>);

impl Unfits {
    pub(super) fn add(&mut self, unfit: Unfit) {
        if !self.0.contains(&unfit) {
            self.0.push(unfit);
        }
    }

    pub(super) fn link(&mut self, link: MissingLink) {
        self.add(Unfit::LinkMissing(link));
    }

    pub(super) fn into_vec(self) -> Vec<Unfit> {
        self.0
    }
}

/// The two classes of authority, as the audit log and `authority_merges` name them.
#[derive(Clone, Copy)]
enum Class {
    Agent,
    Subject,
}

impl Class {
    const fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Subject => "subject",
        }
    }

    const fn heading(self) -> &'static str {
        match self {
            Self::Agent => "SELECT heading FROM agents WHERE id = ?1",
            Self::Subject => "SELECT heading FROM subjects WHERE id = ?1",
        }
    }

    /// Whether a command after `?2` deleted authority `?1` or merged it into another, and it
    /// did not come back by its number since.
    const fn gone_since(self) -> &'static str {
        match self {
            Self::Agent => {
                "SELECT EXISTS (
                     SELECT 1 FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                     WHERE e.entity_kind = 8 AND e.entity_id = ?1 AND e.audit_seq > ?2
                       AND NOT EXISTS (SELECT 1 FROM authority_merge_undo m
                                       WHERE m.audit_seq = l.seq AND m.class = 'agent'
                                         AND m.removed = ?1 AND m.returned_as = ?1)
                       AND (l.kind = 'catalog.delete_authorities'
                            OR (l.kind = 'catalog.merge_authorities'
                                AND json_extract(l.command,
                                    '$.Catalog.MergeAuthorities.pair.Agents.from') = ?1)
                            OR (l.kind = 'catalog.link_to_authority_records'
                                AND EXISTS (SELECT 1 FROM json_each(l.command,
                                                '$.Catalog.LinkToRecords.links') k
                                            WHERE json_extract(k.value, '$.from.Agent') = ?1))))
                 OR EXISTS (SELECT 1 FROM import_batch_made
                            WHERE kind = 'agent' AND made_id = ?1 AND gone_seq > ?2)"
            }
            Self::Subject => {
                "SELECT EXISTS (
                     SELECT 1 FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                     WHERE e.entity_kind = 9 AND e.entity_id = ?1 AND e.audit_seq > ?2
                       AND NOT EXISTS (SELECT 1 FROM authority_merge_undo m
                                       WHERE m.audit_seq = l.seq AND m.class = 'subject'
                                         AND m.removed = ?1 AND m.returned_as = ?1)
                       AND (l.kind = 'catalog.delete_authorities'
                            OR (l.kind = 'catalog.merge_authorities'
                                AND json_extract(l.command,
                                    '$.Catalog.MergeAuthorities.pair.Subjects.from') = ?1)
                            OR (l.kind = 'catalog.link_to_authority_records'
                                AND EXISTS (SELECT 1 FROM json_each(l.command,
                                                '$.Catalog.LinkToRecords.links') k
                                            WHERE json_extract(k.value, '$.from.Subject') = ?1))))
                 OR EXISTS (SELECT 1 FROM import_batch_made
                            WHERE kind = 'subject' AND made_id = ?1 AND gone_seq > ?2)"
            }
        }
    }
}

/// The authority `id` of `class` named `heading` when the entity went at `since`: itself,
/// or the one it was merged into; `None` when it was deleted.
fn standing(
    connection: &Connection,
    class: Class,
    (id, heading): (i64, &str),
    since: i64,
    unfits: &mut Unfits,
) -> Result<Option<i64>, StoreError> {
    let heading_of = |id: i64| -> rusqlite::Result<Option<String>> {
        connection
            .query_row_cached(class.heading(), params![id], |row| row.get(0))
            .optional()
    };
    let gone: bool =
        connection.query_row_cached(class.gone_since(), params![id, since], |row| row.get(0))?;
    if !gone && heading_of(id)?.is_some() {
        return Ok(Some(id));
    }
    // A later merge of the one that stayed moves this row along with it.
    let kept: Option<i64> = connection
        .query_row_cached(
            "SELECT kept FROM authority_merges
             WHERE class = ?1 AND removed = ?2 AND audit_seq > ?3",
            params![class.name(), id, since],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(kept) = kept
        && let Some(now) = heading_of(kept)?
    {
        unfits.add(Unfit::AuthorityMerged {
            was: heading.to_owned(),
            now,
        });
        return Ok(Some(kept));
    }
    unfits.add(Unfit::AuthorityDeleted(heading.to_owned()));
    Ok(None)
}

/// The agent an image names, found by its number, by the merge that removed it, or by its
/// class, heading and identity, created if there is none.
pub(super) fn agent(
    connection: &Connection,
    was: &AgentImage,
    since: i64,
    unfits: &mut Unfits,
) -> Result<i64, StoreError> {
    let found = standing(
        connection,
        Class::Agent,
        (was.id.0, &was.heading),
        since,
        unfits,
    )?;
    if let Some(found) = found {
        return Ok(found);
    }
    connection.execute_cached(
        concat!(
            "INSERT INTO agents (id, kind, heading, identity, name_parts) VALUES (",
            next_id!(agents),
            ", ?1, ?2, ?3, ?4)
         ON CONFLICT DO NOTHING"
        ),
        params![
            was.kind.code(),
            was.heading,
            was.identity,
            name_parts_column(&was.name_parts)
        ],
    )?;
    Ok(connection.query_row_cached(
        "SELECT id FROM agents WHERE kind = ?1 AND heading = ?2 AND identity = ?3",
        params![was.kind.code(), was.heading, was.identity],
        |row| row.get(0),
    )?)
}

/// The subject an image names, found as [`agent`] finds an agent.
pub(super) fn subject(
    connection: &Connection,
    was: &SubjectImage,
    since: i64,
    unfits: &mut Unfits,
) -> Result<i64, StoreError> {
    let found = standing(
        connection,
        Class::Subject,
        (was.id.0, &was.heading),
        since,
        unfits,
    )?;
    if let Some(found) = found {
        return Ok(found);
    }
    let thesaurus = optional_term(connection, Vocabulary::Thesaurus, was.thesaurus.as_deref())?;
    let subdivisions = subdivisions_column(&was.subdivisions);
    connection.execute_cached(
        concat!(
            "INSERT INTO subjects (id, kind, heading, thesaurus, subdivisions, identity,
                                   uncontrolled, name_parts)
             VALUES (",
            next_id!(subjects),
            ", ?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING"
        ),
        params![
            was.kind.code(),
            was.heading,
            thesaurus,
            subdivisions,
            was.identity,
            was.uncontrolled,
            name_parts_column(&was.name_parts)
        ],
    )?;
    Ok(connection.query_row_cached(
        "SELECT id FROM subjects WHERE kind = ?1 AND heading = ?2 AND thesaurus IS ?3
           AND subdivisions = ?4 AND identity = ?5 AND uncontrolled = ?6",
        params![
            was.kind.code(),
            was.heading,
            thesaurus,
            subdivisions,
            was.identity,
            was.uncontrolled
        ],
        |row| row.get(0),
    )?)
}

/// A registry an Item names.
#[derive(Clone, Copy)]
pub(super) enum Registry {
    Branch,
    Policy,
    /// A shelving place of this branch.
    Sublocation(i64),
    /// A collection of this branch.
    Collection(i64),
}

impl Registry {
    /// The number of a deletion in the command that changes registries.
    const fn deleted(self) -> &'static str {
        match self {
            Self::Branch => "$.Catalog.ChangeRegistry.Delete.Branch",
            Self::Policy => "$.Catalog.ChangeRegistry.Delete.Policy",
            Self::Sublocation(_) => "$.Catalog.ChangeRegistry.Delete.Sublocation",
            Self::Collection(_) => "$.Catalog.ChangeRegistry.Delete.Collection",
        }
    }

    /// What the undoing of an import calls it, of the ones an import creates.
    const fn made(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Policy => "policy",
            Self::Sublocation(_) => "sublocation",
            Self::Collection(_) => "collection",
        }
    }

    /// The row numbered `?1`, of branch `?2` when the registry has one per branch.
    const fn by_number(self) -> &'static str {
        match self {
            Self::Branch => "SELECT id FROM branches WHERE id = ?1 AND ?2 IS NULL",
            Self::Policy => "SELECT id FROM circulation_policies WHERE id = ?1 AND ?2 IS NULL",
            Self::Sublocation(_) => "SELECT id FROM sublocations WHERE id = ?1 AND branch_id = ?2",
            Self::Collection(_) => "SELECT id FROM collections WHERE id = ?1 AND branch_id = ?2",
        }
    }

    /// The first row named `?1`, of branch `?2` when the registry has one per branch.
    const fn by_name(self) -> &'static str {
        match self {
            Self::Branch => {
                "SELECT id FROM branches WHERE name = ?1 AND ?2 IS NULL ORDER BY id LIMIT 1"
            }
            Self::Policy => {
                "SELECT id FROM circulation_policies WHERE name = ?1 AND ?2 IS NULL
                 ORDER BY id LIMIT 1"
            }
            Self::Sublocation(_) => {
                "SELECT id FROM sublocations WHERE name = ?1 AND branch_id = ?2"
            }
            Self::Collection(_) => "SELECT id FROM collections WHERE name = ?1 AND branch_id = ?2",
        }
    }

    const fn branch(self) -> Option<i64> {
        match self {
            Self::Branch | Self::Policy => None,
            Self::Sublocation(branch) | Self::Collection(branch) => Some(branch),
        }
    }
}

/// The row of `registry` an image names: by its number unless it was deleted since, else
/// one created since with the same name.
pub(super) fn place<Id>(
    connection: &Connection,
    registry: Registry,
    was: &Named<Id>,
    number: impl Fn(&Id) -> i64,
    since: i64,
) -> Result<Option<i64>, StoreError> {
    let id = number(&was.id);
    let deleted: bool = connection.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM audit_log
                        WHERE kind = 'catalog.change_registry' AND seq > ?1
                          AND json_extract(command, ?2) = ?3)
             OR EXISTS (SELECT 1 FROM import_batch_made
                        WHERE kind = ?4 AND made_id = ?3 AND gone_seq > ?1)",
        params![since, registry.deleted(), id, registry.made()],
        |row| row.get(0),
    )?;
    if !deleted {
        let found = connection
            .query_row_cached(
                registry.by_number(),
                params![id, registry.branch()],
                |row| row.get(0),
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(connection
        .query_row_cached(
            registry.by_name(),
            params![was.name, registry.branch()],
            |row| row.get(0),
        )
        .optional()?)
}

/// `description` as it can be stored now: without the statements, nested or not, that name
/// an entity that is gone, and without those the ontology of this build no longer takes.
pub(super) fn description(
    connection: &Connection,
    kind: EntityKind,
    was: &Description,
    unfits: &mut Unfits,
) -> Result<Description, StoreError> {
    let mut kept = Description {
        classes: Vec::with_capacity(was.classes.len()),
        statements: Vec::with_capacity(was.statements.len()),
    };
    for class in &was.classes {
        let alone = Description {
            classes: vec![class.clone()],
            statements: Vec::new(),
        };
        if statement::check_description(kind, &alone).is_ok() {
            kept.classes.push(class.clone());
        } else {
            unfits.add(Unfit::ClassDropped(class.clone()));
        }
    }
    for statement in standing_statements(connection, &was.statements, unfits)? {
        if statement::check(kind, std::slice::from_ref(&statement)).is_ok() {
            kept.statements.push(statement);
        } else {
            unfits.add(Unfit::StatementDropped(statement.property));
        }
    }
    Ok(kept)
}

fn standing_statements(
    connection: &Connection,
    statements: &[Statement],
    unfits: &mut Unfits,
) -> Result<Vec<Statement>, StoreError> {
    let mut kept = Vec::with_capacity(statements.len());
    for statement in statements {
        let mut statement = statement.clone();
        match &mut statement.value {
            Value::Entity(entity) => {
                // One that was merged since is the one that stayed (record-merge.md, item 5).
                *entity = crate::record_merge::standing(connection, *entity)?;
                if current_version(connection, *entity)?.is_none() {
                    unfits.add(Unfit::StatementDropped(statement.property));
                    continue;
                }
            }
            Value::Resource(resource) => {
                resource.statements =
                    standing_statements(connection, &resource.statements, unfits)?;
            }
            Value::Literal { .. } | Value::Concept { .. } | Value::Iri(_) => {}
        }
        kept.push(statement);
    }
    Ok(kept)
}

/// The relations of `of` that still name a Work of the catalog. One that was merged since is
/// the one that stayed (record-merge.md, item 25).
pub(super) fn relations(
    connection: &Connection,
    of: WorkId,
    was: &[NewWorkRelation],
    unfits: &mut Unfits,
) -> Result<Vec<NewWorkRelation>, StoreError> {
    let mut kept = Vec::with_capacity(was.len());
    for relation in was {
        let named = super::entity(EntityKind::Work, relation.work.0);
        let stands = crate::record_merge::standing(connection, named)?;
        if current_version(connection, stands)?.is_none() {
            unfits.add(Unfit::RelatedWorkMissing(relation.work));
            continue;
        }
        let relation = NewWorkRelation {
            work: WorkId(stands.id),
            ..*relation
        };
        // It went into the very Work that named it, or into another it names too.
        if relation.work != of && !kept.contains(&relation) {
            kept.push(relation);
        }
    }
    Ok(kept)
}
