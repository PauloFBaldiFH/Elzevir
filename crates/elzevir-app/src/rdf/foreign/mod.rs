// SPDX-License-Identifier: GPL-3.0-or-later
//! A record of another catalog from its BIBFRAME document (docs/specs/catalog/
//! copy-cataloging.md, items 33 to 33c). The document is first given the shape this
//! catalog's export writes ([`shape`]), and then read as one of them.

mod shape;

use std::collections::BTreeSet;

use elzevir_domain::statement::{Description, EntityKind, MAX_CLASSES, check, check_description};

use super::parse::OWN_BASE;
use super::read::Reader;
use super::{BF, IriBase, Node, Object};
use crate::catalog::{HubLink, NewRecord};
use crate::marc_mapping::{classification, key_name_parts};
use shape::{Document, Shaped};

/// A record of another catalog, as the model holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignRecord {
    /// The model, without Items and without a source record.
    pub record: NewRecord,
    /// The address the source gives the Work.
    pub work: Option<String>,
    /// The code of the agency and its number for the record.
    pub control: Option<(String, String)>,
    /// Whether the record names the rules it follows.
    pub says_its_rules: bool,
    /// The BIBFRAME properties that have no place in the model, by local name, in order.
    pub left_out: Vec<String>,
}

/// The record `nodes` describe; `None` when they describe no Instance, when it has no title,
/// or when it says more than one record may.
#[must_use]
pub fn foreign_record(nodes: &[Node]) -> Option<ForeignRecord> {
    let (instance, work) = the_record(nodes)?;
    let document = Document::new(
        nodes,
        [
            work.and_then(|work| work.iri.as_deref()),
            instance.iri.as_deref(),
        ],
    );
    let shaped = Shaped::of(&document, work, instance)?;
    // Nothing the document names is of this catalog, so no address of it is an entity.
    let base = IriBase::new("urn:elzevir:none");
    let reader = Reader::over(&base);
    let mut record = reader.work(&shaped.work);
    let of_work = record.instance.nonsort.work;
    record.instance = reader.instance(&shaped.instance);
    record.instance.nonsort.work = of_work;
    record.hub = shaped.hub.map(HubLink::Titled);

    let classified: Vec<_> = {
        let mut held = Description::default();
        for object in &shaped.classifications {
            reader.statement(&mut held, "classification", object);
        }
        held.statements
    };
    (record.classification, record.classification_scheme) = classification::main_of(&classified);
    record
        .work_description
        .statements
        .extend(classification::without_main(classified));

    titled(&mut record)?;
    for contribution in &mut record.contributions {
        // A role that is a term and no code, as the MARC mapping keeps one.
        if contribution.role_term.is_none()
            && let Some(term) = contribution
                .role
                .as_ref()
                .filter(|role| !shape::is_relator(role))
        {
            contribution.role_term = Some(term.clone());
            contribution.role = Some(term.to_lowercase());
        }
        if contribution.name_parts.is_empty()
            && let Some(key) = shaped.keys.get(&contribution.heading)
        {
            contribution.name_parts = key_name_parts(key, &contribution.heading);
        }
    }
    for subject in &mut record.subjects {
        if subject.name_parts.is_empty()
            && subject.kind.agent().is_some()
            && let Some(key) = shaped.keys.get(&subject.heading)
        {
            subject.name_parts = key_name_parts(key, &subject.heading);
        }
    }
    let mut left_out = shaped.left_out;
    sift(
        EntityKind::Work,
        &mut record.work_description,
        &mut left_out,
    );
    sift(
        EntityKind::Instance,
        &mut record.instance.description,
        &mut left_out,
    );
    check_description(EntityKind::Work, &record.work_description).ok()?;
    check_description(EntityKind::Instance, &record.instance.description).ok()?;
    Some(ForeignRecord {
        record,
        work: work
            .and_then(|work| work.iri.clone())
            .filter(|iri| !iri.starts_with(OWN_BASE)),
        control: shaped.control,
        says_its_rules: shaped.says_its_rules,
        left_out: left_out.into_iter().collect(),
    })
}

/// What a document names and says is described at an address of its own (items 34a and 34b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Elsewhere {
    /// It describes an Instance with its Work, or neither.
    Nothing,
    /// The address of the Work of its Instance.
    Work(String),
    /// The addresses of the Instances of its Work.
    Instances(Vec<String>),
}

/// What `nodes` leave to be read elsewhere.
pub(crate) fn elsewhere(nodes: &[Node]) -> Elsewhere {
    let cited = |node: &Node, name: &str| -> Vec<String> {
        shape::values(node, name)
            .filter_map(|object| match object {
                Object::Iri(iri) => Some(iri.clone()),
                Object::Node(node) => node.iri.clone(),
                _ => None,
            })
            .collect()
    };
    let titled = |node: &Node| shape::values(node, "title").next().is_some();
    match the_record(nodes) {
        // A Work with no title is only named.
        Some((_, Some(work))) if titled(work) => Elsewhere::Nothing,
        Some((instance, _)) => cited(instance, "instanceOf")
            .into_iter()
            .next()
            .map_or(Elsewhere::Nothing, Elsewhere::Work),
        None => nodes
            .iter()
            .find(|node| shape::is_a(node, "Work"))
            .map(|work| cited(work, "hasInstance"))
            .filter(|instances| !instances.is_empty())
            .map_or(Elsewhere::Nothing, Elsewhere::Instances),
    }
}

/// Whether `node` is an Instance.
pub(crate) fn is_instance(node: &Node) -> bool {
    shape::is_a(node, "Instance")
}

/// The Instance the document is about and its Work (item 33a): the first Instance that no
/// relation cites, nor its Work, or else the first one.
fn the_record(nodes: &[Node]) -> Option<(&Node, Option<&Node>)> {
    let mut cited = BTreeSet::new();
    for node in nodes {
        cite(node, &mut cited);
    }
    let named = |iri: &str| nodes.iter().find(|node| node.iri.as_deref() == Some(iri));
    let work_of = |instance: &Node| {
        let own = shape::values(instance, "instanceOf").find_map(|work| match work {
            Object::Iri(iri) => named(iri),
            _ => None,
        });
        own.or_else(|| {
            let iri = instance.iri.as_deref()?;
            nodes.iter().find(|node| {
                shape::values(node, "hasInstance")
                    .any(|held| matches!(held, Object::Iri(held) if held == iri))
            })
        })
    };
    let is_cited = |node: &Node| node.iri.as_deref().is_some_and(|iri| cited.contains(iri));
    let instances = || {
        nodes
            .iter()
            .filter(|node| shape::is_a(node, "Instance"))
            .map(|instance| (instance, work_of(instance)))
    };
    instances()
        .find(|(instance, work)| !is_cited(instance) && !work.is_some_and(is_cited))
        .or_else(|| instances().next())
}

/// Adds the addresses `node` cites, other than those that tie a Work, its Instances and
/// their Items together.
fn cite<'a>(node: &'a Node, cited: &mut BTreeSet<&'a str>) {
    for (predicate, object) in &node.properties {
        let tie = matches!(
            predicate.strip_prefix(BF),
            Some("instanceOf" | "hasInstance" | "itemOf" | "hasItem")
        );
        match object {
            Object::Iri(iri) if !tie => {
                cited.insert(iri);
            }
            _ => {}
        }
        for inner in object.nodes() {
            cite(inner, cited);
        }
    }
}

/// Gives each of the two a title when only the other has one, and a Work of no Hub the
/// title proper alone (marc21-mapping.md, section 1.5).
fn titled(record: &mut NewRecord) -> Option<()> {
    if record.instance.title.is_empty() {
        record.instance.title.clone_from(&record.work_title);
        record.instance.nonsort.instance = record.instance.nonsort.work;
    }
    if record.work_title.is_empty() {
        record.work_title.clone_from(&record.instance.title);
        record.instance.nonsort.work = record.instance.nonsort.instance;
    }
    if record.hub.is_none()
        && record.work_title == record.instance.title
        && let Some((proper, _)) = record.instance.title.split_once(" : ")
    {
        proper.clone_into(&mut record.work_title);
    }
    (!record.instance.title.is_empty()).then_some(())
}

/// Keeps the classes and statements the model takes, and names the properties of the others.
fn sift(kind: EntityKind, description: &mut Description, left_out: &mut BTreeSet<String>) {
    description.classes.retain(|class| {
        let alone = Description {
            classes: vec![class.clone()],
            statements: Vec::new(),
        };
        check_description(kind, &alone).is_ok()
    });
    description.classes.truncate(MAX_CLASSES);
    description.statements.retain(|statement| {
        let kept = check(kind, std::slice::from_ref(statement)).is_ok();
        if !kept {
            left_out.insert(statement.property.clone());
        }
        kept
    });
}

#[cfg(test)]
mod tests;
