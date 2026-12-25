// SPDX-License-Identifier: GPL-3.0-or-later
//! A record as RDF for anyone who asks (docs/specs/opac/record-as-data.md): what the OPAC
//! shows of it, in the words of BIBFRAME, without what the library writes for itself.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::item_note::STAFF_NOTE_TYPE;

use super::items::HeldItem;
use super::{BF, IriBase, Node, Object, RdfFormat, record_graph, write_rdf_xml, write_turtle};
use crate::catalog::{CatalogReadError, ItemStatus};
use crate::export::{InstanceLinks, stored_record};
use crate::oai::{OaiCatalog, OaiUnavailable};

/// How a resource came to the library, and from whom.
const OF_THE_LIBRARY: [&str; 3] = [
    "immediateAcquisition",
    "acquisitionSource",
    "acquisitionTerms",
];

/// The Work, the Instance and the Items of `instance` that everyone sees, in `format`;
/// `None` when the public does not see it, or it does not exist.
///
/// # Errors
///
/// When the catalog cannot be read.
pub fn public_rdf(
    catalog: &dyn OaiCatalog,
    instance: InstanceId,
    format: RdfFormat,
    base: &IriBase,
) -> Result<Option<String>, CatalogReadError> {
    if !is_seen(catalog, instance)? {
        return Ok(None);
    }
    let Some(stored) = stored_record(catalog, instance)? else {
        return Ok(None);
    };
    let hidden = catalog.hidden_items(instance)?;
    let items: Vec<HeldItem> = (catalog.held_items(instance)?.into_iter().enumerate())
        .filter(|(position, _)| !hidden.contains(position))
        .map(|(_, item)| shown(item))
        .collect();
    let links = catalog.instance_links(instance)?;
    let links = InstanceLinks {
        hosts: seen(catalog, links.hosts)?,
        parts: seen(catalog, links.parts)?,
    };
    let covers = catalog.cover_ids(instance)?;
    let deposit = catalog.deposit(instance)?;
    // The summary holdings of subscriptions stay out: their received list is the staff's.
    let mut graph = record_graph(&stored, &items, &covers, deposit.as_ref(), &links, base);
    for node in &mut graph {
        without_staff_notes(node);
    }
    Ok(Some(match format {
        RdfFormat::Turtle => write_turtle(&graph),
        RdfFormat::RdfXml => write_rdf_xml(&graph),
    }))
}

/// Whether the public sees `instance`.
fn is_seen(catalog: &dyn OaiCatalog, instance: InstanceId) -> Result<bool, CatalogReadError> {
    let header = catalog
        .header(instance)
        .map_err(|OaiUnavailable(reason)| CatalogReadError(reason))?;
    Ok(header.is_some_and(|header| !header.deleted))
}

/// The ones of `instances` the public sees.
fn seen(
    catalog: &dyn OaiCatalog,
    instances: Vec<InstanceId>,
) -> Result<Vec<InstanceId>, CatalogReadError> {
    let mut kept = Vec::with_capacity(instances.len());
    for instance in instances {
        if is_seen(catalog, instance)? {
            kept.push(instance);
        }
    }
    Ok(kept)
}

/// `item` as the record page shows it: where it is and which copy or issue it is. Its
/// barcode, its inventory number and its condition are the library's, and whether it is
/// available is true for an hour.
fn shown(item: HeldItem) -> HeldItem {
    HeldItem {
        barcode: None,
        inventory_number: None,
        acquired_on: None,
        policy: None,
        status: ItemStatus::default(),
        ..item
    }
}

/// Takes from `node`, at any depth, the notes for the staff and how the resource came to
/// the library.
fn without_staff_notes(node: &mut Node) {
    node.properties.retain(|(property, value)| {
        let name = property.strip_prefix(BF).unwrap_or_default();
        !OF_THE_LIBRARY.contains(&name)
            && (name != "note" || !value.nodes().iter().any(is_for_staff))
    });
    for (_, value) in &mut node.properties {
        match value {
            Object::Node(inner) => without_staff_notes(inner),
            Object::List(nodes) => nodes.iter_mut().for_each(without_staff_notes),
            Object::Iri(_) | Object::Literal { .. } => {}
        }
    }
}

/// Whether `note` has the type the staff's notes have.
fn is_for_staff(note: &Node) -> bool {
    note.properties.iter().any(|(property, value)| {
        property.strip_prefix(BF) == Some("noteType")
            && matches!(value, Object::Literal { text, .. } if text == STAFF_NOTE_TYPE)
    })
}
