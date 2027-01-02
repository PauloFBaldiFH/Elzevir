// SPDX-License-Identifier: GPL-3.0-or-later
//! Confirm independent authority forms and directed links against native catalog identities.
use crate::next_id::next_id;
use crate::{CommandFailed, ReadPool, StoreError, WriteTx, catalog};
use elzevir_app::import::authority::Reference;
use elzevir_app::{
    catalog::NewSubject,
    commands::{WriteOutput, WriteRefusal},
    import::{
        authority::{Command, ControlKey, Document, Unit, digest},
        independent::{Review, fingerprint},
    },
};
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::Vocabulary;
use elzevir_domain::heading_use::HeadingUse;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::Path,
};

use crate::authority_occurrences::{self, Occurrence};

#[path = "authority_import_local.rs"]
mod local;

type Failure = CommandFailed<WriteRefusal>;
const UNAVAILABLE: &str = "authority catalog unavailable";

/// Observe an existing catalog without initializing a data directory.
/// # Errors
/// Access, malformed identities or incompatible catalog observations.
pub fn review_authorities(
    path: &Path,
    actor: i64,
    origin: &str,
    document: &Document,
) -> Result<Review, String> {
    ReadPool::open(path, NonZeroUsize::MIN)
        .map_err(|_| UNAVAILABLE)?
        .review_authorities(actor, origin, document)
}

impl ReadPool {
    /// Review native identities, versions and related entities within one snapshot.
    /// # Errors
    /// Reports a position and reason, without private source values.
    pub fn review_authorities(
        &self,
        actor: i64,
        origin: &str,
        document: &Document,
    ) -> Result<Review, String> {
        self.read(|c| {
            let tx = c.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
            observe(&tx, actor, origin, document).map(|(review, _)| review)
        })
    }
}

struct Observed<'a> {
    key: &'a ControlKey,
    projection: String,
    id: Option<i64>,
    /// Whether a merge set its record aside for the one `id` names.
    aside: bool,
    occurrences: BTreeSet<Occurrence>,
}

fn can_review(c: &Connection, actor: i64, doc: &Document) -> Result<bool, String> {
    if doc.plan().is_mixed_source() {
        return crate::elzevir::mixed_permissions(c, actor).map_err(|_| UNAVAILABLE.into());
    }
    c.query_row(
        "SELECT count(*)=2 FROM staff_permissions WHERE staff_id=?1 AND permission IN ('cataloguing','staff_interface')",
        [actor], |r| r.get(0),
    ).map_err(|_| UNAVAILABLE.into())
}

/// The record `key` names, if the catalog has it as `projection` says, and whether a merge
/// set it aside for another, which is then the one named (authority-merge.md, item 73).
fn existing_node(
    c: &Connection,
    origin: &str,
    key: &ControlKey,
    projection: &str,
    position: usize,
) -> Result<Option<(i64, bool)>, String> {
    let existing = c
        .query_row(
            "SELECT n.id,k.projection,k.aside OR (n.subject_version=s.row_version AND n.agent_version IS a.row_version),k.aside
             FROM authority_record_keys k JOIN authority_nodes n ON n.id=k.node JOIN subjects s ON s.id=n.subject_id LEFT JOIN agents a ON a.id=n.agent_id
             WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3",
            params![origin, key.agency, key.number],
            |r| Ok(((r.get(0)?, r.get(3)?), r.get::<_, String>(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?;
    match existing {
        Some((found, hash, true)) if hash == projection => Ok(Some(found)),
        Some(_) => Err(format!(
            "record {}: changed authority requires reconciliation",
            position + 1
        )),
        None => Ok(None),
    }
}

/// The identifiers more than one record of the document carries: they say the records are
/// likely one, and name neither (authority-export.md, item 34).
fn shared_identifiers(doc: &Document) -> BTreeSet<(u8, &str)> {
    let mut seen = BTreeSet::new();
    let mut shared = BTreeSet::new();
    for unit in &doc.prepared().units {
        let links = unit.authorized.identifiers.iter();
        let own: BTreeSet<_> = links
            .chain(unit.further_identifiers())
            .map(|link| (link.kind.code(), link.value.as_str()))
            .collect();
        shared.extend(own.into_iter().filter(|link| !seen.insert(*link)));
    }
    shared
}

fn observe<'a>(
    c: &Connection,
    actor: i64,
    origin: &str,
    doc: &'a Document,
) -> Result<(Review, Vec<Observed<'a>>), String> {
    if origin.trim().is_empty() || !can_review(c, actor, doc)? {
        return Err("authority review unavailable for this operator or scope".into());
    }
    let mut seen = BTreeMap::new();
    let mut states = Vec::new();
    let mut budget = 16384;
    let mut unprojected_fields = 0;
    let shared = shared_identifiers(doc);
    let mut evidence = Vec::new();
    for (position, unit) in doc.prepared().units.iter().enumerate() {
        let key = unit
            .key
            .as_ref()
            .ok_or_else(|| format!("record {}: missing qualified control", position + 1))?;
        if seen.insert(key, unit.authorized.kind).is_some() {
            return Err(format!(
                "record {}: ambiguous qualified control",
                position + 1
            ));
        }
        unprojected_fields += unit.unprojected.len();
        let projection = projection(unit).map_err(|_| UNAVAILABLE)?;
        let found = existing_node(c, origin, key, &projection, position)?;
        let id = found.map(|(id, _)| id);
        let occurrences =
            authority_occurrences::find(c, origin, (key, id), unit, &shared, &mut budget)?;
        evidence.push((
            key,
            projection.clone(),
            id,
            fingerprint(&occurrences).map_err(|_| UNAVAILABLE)?,
        ));
        states.push(Observed {
            key,
            projection,
            id,
            aside: found.is_some_and(|(_, aside)| aside),
            occurrences,
        });
    }
    let targets = related_observations(c, origin, doc, &seen)?;
    let mut reconciliation = authority_occurrences::reconciliation(
        c,
        origin,
        states.iter().flat_map(|state| &state.occurrences),
    )?;
    let stamp = fingerprint(&(
        2,
        actor,
        origin,
        doc.plan(),
        evidence,
        targets,
        reconciliation,
    ))
    .map_err(|_| UNAVAILABLE)?;
    let stamp = if let Some(source) = doc.local_reference_source() {
        let observed = local::review(
            c,
            origin,
            doc,
            source,
            &mut states,
            &mut budget,
            &mut reconciliation,
        )?;
        fingerprint(&(stamp, observed, reconciliation)).map_err(|_| UNAVAILABLE)?
    } else {
        stamp
    };
    let create = states.iter().filter(|s| s.id.is_none()).count();
    Ok((
        Review {
            create,
            unchanged: states.len() - create,
            linked: reconciliation.linked_contributions + reconciliation.linked_subjects,
            reconciliation: Some(Box::new(reconciliation)),
            unprojected_fields,
            stamp,
        },
        states,
    ))
}

/// The fingerprint of what a record projects, so a later import of the same record can
/// tell whether it changed.
pub(crate) fn projection(unit: &Unit) -> Result<String, String> {
    // The original's digest already covers the thesaurus, read only since
    // authority-export.md, item 15: leaving it out keeps earlier imports recognized.
    let authorized = NewSubject {
        thesaurus: None,
        ..unit.authorized.clone()
    };
    // The same goes for the fields whose identifiers are read since its item 31.
    let mut unprojected = unit.unprojected.clone();
    unprojected.extend(unit.identifiers.iter().map(|found| found.field));
    // For what it says of a person, read since authorities.md, item 85.
    unprojected.extend(unit.facts.iter().map(|(field, _)| *field));
    // And for its notes, read since its item 116.
    unprojected.extend(unit.notes.iter().map(|(field, _)| *field));
    // And for the broader and narrower terms, read since authorities.md, item 74: they were
    // left for review, in the original only.
    let directed = |link: &&Reference| link.relation != AuthorityRelation::Related;
    unprojected.extend(
        unit.relations
            .iter()
            .filter(directed)
            .map(|link| link.field),
    );
    unprojected.sort_unstable();
    unprojected.dedup();
    let relations: Vec<Reference> = unit
        .relations
        .iter()
        .map(Reference::as_first_read)
        .collect();
    fingerprint(&(
        1,
        &authorized,
        unit.compound,
        &unit.variants,
        &relations,
        &unit.sources,
        &unprojected,
        digest(&unit.original),
    ))
    .map_err(|e| e.to_string())
}

/// Writes the agent or subject a record names and its node, variants, identifiers and
/// sources; the evidence and the relations are the caller's.
pub(crate) fn create_node(
    c: &Connection,
    origin: &str,
    unit: &Unit,
    (key, projection): (&ControlKey, &str),
) -> Result<i64, Failure> {
    let form = &unit.authorized;
    let identity = serde_json::to_string(&("authority", origin, key)).map_err(StoreError::from)?;
    let name_parts = catalog::name_parts_column(&form.name_parts);
    let thesaurus = catalog::optional_term(c, Vocabulary::Thesaurus, form.thesaurus.as_deref())?;
    c.execute(
        concat!(
            "INSERT INTO subjects (id, kind, heading, identity, thesaurus, subdivisions, name_parts)
             VALUES (",
            next_id!(subjects),
            ", ?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            form.kind.code(),
            form.heading,
            identity,
            thesaurus,
            catalog::subdivisions_column(&form.subdivisions),
            name_parts
        ],
    )
    .map_err(StoreError::from)?;
    let subject = c.last_insert_rowid();
    let mut agent = None;
    if let Some(kind) = form.kind.agent().filter(|_| !unit.compound) {
        c.execute(
            concat!(
                "INSERT INTO agents (id, kind, heading, identity, name_parts) VALUES (",
                next_id!(agents),
                ", ?1, ?2, ?3, ?4)"
            ),
            params![kind.code(), form.heading, identity, name_parts],
        )
        .map_err(StoreError::from)?;
        agent = Some(c.last_insert_rowid());
    }
    c.execute("INSERT INTO authority_nodes(origin,agency,external_id,subject_id,agent_id,projection,subject_version,agent_version,heading_use)
        VALUES(?1,?2,?3,?4,?5,?6,1,?7,?8)",params![origin,key.agency,key.number,subject,agent,projection,agent.map(|_|1),unit.heading_use.map(HeadingUse::code)]).map_err(StoreError::from)?;
    let node = c.last_insert_rowid();
    for (i, variant) in (0_i64..).zip(&unit.variants) {
        c.execute("INSERT INTO authority_variants(node_id,position,kind,heading,form) VALUES(?1,?2,?3,?4,?5)",
            params![node,i,variant.kind.code(),variant.heading,serde_json::to_string(variant).map_err(StoreError::from)?]).map_err(StoreError::from)?;
    }
    let identifiers = form.identifiers.iter().chain(unit.further_identifiers());
    for (i, link) in (0_i64..).zip(identifiers) {
        c.execute(
            "INSERT INTO authority_identifiers(node_id,position,kind,value) VALUES(?1,?2,?3,?4)",
            params![node, i, link.kind.code(), link.value],
        )
        .map_err(StoreError::from)?;
    }
    crate::author_facts::write(c, node, unit.facts.iter().map(|(_, fact)| fact))
        .map_err(StoreError::from)?;
    crate::authority_notes::write_record(c, node, unit.notes.iter().map(|(_, note)| note))
        .map_err(StoreError::from)?;
    for (i, citation) in (0_i64..).zip(&unit.sources) {
        c.execute(
            "INSERT INTO authority_sources(node_id,position,citation) VALUES(?1,?2,?3)",
            params![node, i, citation],
        )
        .map_err(StoreError::from)?;
    }
    Ok(node)
}

pub(crate) fn apply(tx: &WriteTx<'_>, cmd: &Command) -> Result<WriteOutput, Failure> {
    let conflict = || CommandFailed::Rejected(WriteRefusal::AuthorityImport);
    let c = tx.connection();
    let actor: Option<i64> = c
        .query_row(
            "SELECT actor FROM audit_log WHERE seq=?1",
            [tx.audit_seq()],
            |r| r.get(0),
        )
        .map_err(StoreError::from)?;
    let doc = &cmd.document;
    let (review, states) =
        observe(c, actor.ok_or_else(conflict)?, &cmd.origin, doc).map_err(|_| conflict())?;
    if cmd.stamp != review.stamp {
        return Err(conflict());
    }
    let sha = if doc.plan().is_mixed_source() {
        digest(doc.original())
    } else {
        doc.plan().source_sha256.clone()
    };
    let mapping = serde_json::to_string(doc.plan()).map_err(StoreError::from)?;
    c.execute("INSERT INTO authority_documents(sha256,original) VALUES(?1,?2) ON CONFLICT(sha256) DO NOTHING",params![sha,doc.original()]).map_err(StoreError::from)?;
    let mut created = Vec::new();
    let mut links = BTreeMap::new();
    for (unit, state) in doc.prepared().units.iter().zip(&states) {
        let node = if let Some(id) = state.id {
            id
        } else {
            let id = create_node(c, &cmd.origin, unit, (state.key, &state.projection))?;
            created.push((id, unit));
            id
        };
        links.extend(state.occurrences.iter().map(|o| (*o, node)));
        // Its evidence is with it, and the record that stands for it has its own.
        if state.aside {
            continue;
        }
        c.execute("INSERT INTO authority_evidence(node_id,document,mapping,offset,original_length,encoding,unprojected)
            VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(node_id,document,mapping) DO NOTHING",
            params![node,sha,mapping,i64::try_from(unit.offset).map_err(|_|conflict())?,i64::try_from(unit.original.len()).map_err(|_|conflict())?,unit.decoded,serde_json::to_string(&unit.unprojected).map_err(StoreError::from)?]).map_err(StoreError::from)?;
    }
    for (node, unit) in created {
        for link in &unit.relations {
            let Some(target) = link.followed() else {
                continue;
            };
            let id:i64=c.query_row("SELECT node FROM authority_record_keys WHERE origin=?1 AND agency=?2 AND external_id=?3",params![cmd.origin,target.agency,target.number],|r|r.get(0)).map_err(StoreError::from)?;
            c.execute("INSERT INTO authority_relations(source,position,target,kind,form) VALUES(?1,?2,?3,?5,?4)",
                params![node,i64::try_from(link.field).map_err(|_|conflict())?,id,link.form.as_ref().map(serde_json::to_string).transpose().map_err(StoreError::from)?,link.relation.name()]).map_err(StoreError::from)?;
        }
    }
    authority_occurrences::apply(tx, &links)?;
    Ok(WriteOutput::AuthoritiesImported(review))
}

fn related_observations(
    c: &Connection,
    origin: &str,
    doc: &Document,
    seen: &BTreeMap<&ControlKey, elzevir_domain::catalog::SubjectKind>,
) -> Result<Vec<(i64, i64, i64)>, String> {
    let mut targets = Vec::new();
    for (position, unit) in doc.prepared().units.iter().enumerate() {
        for reference in &unit.relations {
            let pending = || {
                format!(
                    "record {}, field {}: unresolved authority relation",
                    position + 1,
                    reference.field
                )
            };
            let Some(target) = reference.followed() else {
                continue;
            };
            if let Some(kind) = seen.get(target) {
                if reference.form.as_ref().is_some_and(|f| f.kind != *kind) {
                    return Err(pending());
                }
            } else {
                let peer = c
                    .query_row(
                        "SELECT n.id,s.kind,s.row_version FROM authority_record_keys k
                      JOIN authority_nodes n ON n.id=k.node JOIN subjects s ON s.id=n.subject_id
                      WHERE k.origin=?1 AND k.agency=?2 AND k.external_id=?3",
                        params![origin, target.agency, target.number],
                        |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, i64>(1)?,
                                r.get::<_, i64>(2)?,
                            ))
                        },
                    )
                    .optional()
                    .map_err(|_| UNAVAILABLE)?
                    .ok_or_else(pending)?;
                if reference
                    .form
                    .as_ref()
                    .is_some_and(|f| i64::from(f.kind.code()) != peer.1)
                {
                    return Err(pending());
                }
                targets.push(peer);
            }
        }
    }
    Ok(targets)
}
