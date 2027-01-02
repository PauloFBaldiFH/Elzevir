// SPDX-License-Identifier: GPL-3.0-or-later
//! A record as RDF for anyone who asks (docs/specs/opac/record-as-data.md): what the OPAC
//! shows of it, in the words of BIBFRAME, without what the library writes for itself. What
//! that is goes for every public BIBFRAME, OAI-PMH's too ([`keep_public`]).

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::item_note::STAFF_NOTE_TYPE;

use super::items::HeldItem;
use super::{BF, IriBase, Node, Object, RdfFormat, record_graph, write_rdf_xml, write_turtle};
use crate::catalog::{CatalogReadError, ItemStatus};
use crate::export::{InstanceLinks, stored_record};
use crate::oai::{OaiCatalog, OaiUnavailable};

/// How a resource came to the library, from whom and at what price, and who had it before.
const OF_THE_LIBRARY: [&str; 3] = ["acquisitionSource", "acquisitionTerms", "custodialHistory"];

/// How an Item came: of it, only the date goes out.
const ACQUISITION: &str = "immediateAcquisition";

/// The name `mnotetype` gives the type of the staff's notes.
const STAFF_NOTE_IRI: &str = "http://id.loc.gov/vocabulary/mnotetype/internal";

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
    keep_public(&mut graph);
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
        came_from: None,
        policy: None,
        status: ItemStatus::default(),
        // One of them may be hidden from the public.
        kept: Vec::new(),
        ..item
    }
}

/// Leaves in `graph` what the public may read (docs/specs/catalog/opac-visibility.md, item
/// 11b): the rule of [`crate::export::public_marc_record`], in the words of BIBFRAME.
pub(crate) fn keep_public(graph: &mut [Node]) {
    for node in graph {
        keep_public_of(node);
    }
}

/// Takes from `node`, at any depth, the notes for the staff and how the resource came to
/// the library.
fn keep_public_of(node: &mut Node) {
    node.properties.retain_mut(|(property, value)| {
        let name = property.strip_prefix(BF).unwrap_or_default();
        if name == ACQUISITION {
            return only_the_date(value);
        }
        !OF_THE_LIBRARY.contains(&name)
            && (name != "note" || !value.nodes().iter().any(is_for_staff))
    });
    for (_, value) in &mut node.properties {
        match value {
            Object::Node(inner) => keep_public_of(inner),
            Object::List(nodes) => keep_public(nodes),
            Object::Iri(_) | Object::Literal { .. } => {}
        }
    }
}

/// Leaves of an acquisition its date; whether it has one.
fn only_the_date(acquisition: &mut Object) -> bool {
    let Object::Node(node) = acquisition else {
        return false;
    };
    node.iri = None;
    node.properties
        .retain(|(property, _)| property.strip_prefix(BF) == Some("date"));
    !node.properties.is_empty()
}

/// Whether `note` has the type the staff's notes have.
fn is_for_staff(note: &Node) -> bool {
    note.properties.iter().any(|(property, value)| {
        property.strip_prefix(BF) == Some("noteType")
            && match value {
                Object::Literal { text, .. } => text == STAFF_NOTE_TYPE,
                Object::Iri(iri) => iri == STAFF_NOTE_IRI,
                Object::Node(_) | Object::List(_) => false,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// docs/specs/catalog/opac-visibility.md, item 11b.
    #[test]
    fn the_staffs_notes_and_how_the_resource_came_are_taken_out_at_any_depth() {
        let typed = |kind: Object| {
            let mut note = Node::labelled("Note", "Recado");
            note.add("noteType", kind);
            note
        };
        let words = |text: &str| Object::Literal {
            text: text.to_owned(),
            language: None,
        };
        let mut acquisition = Node::labelled("ImmediateAcquisition", "Doadora");
        acquisition.text("date", "2024-05-06");
        acquisition.node("note", Node::labelled("Note", "Outra doadora"));
        let mut item = Node::blank("Item");
        item.node("immediateAcquisition", acquisition);
        item.node("note", typed(words("internal")));
        let mut instance = Node::blank("Instance");
        for (property, text) in [
            ("custodialHistory", "Antiga dona"),
            ("acquisitionSource", "Livraria"),
            ("acquisitionTerms", "12,34"),
            ("responsibilityStatement", "Autora"),
        ] {
            instance.text(property, text);
        }
        instance.node("note", typed(Object::Iri(STAFF_NOTE_IRI.to_owned())));
        instance.node("note", typed(words("bibliography")));
        instance.node("immediateAcquisition", Node::labelled("Source", "Doadora"));
        instance.node("hasItem", item);

        let mut dated = Node::blank("ImmediateAcquisition");
        dated.text("date", "2024-05-06");
        let mut shown_item = Node::blank("Item");
        shown_item.node("immediateAcquisition", dated);
        let mut shown = Node::blank("Instance");
        shown.text("responsibilityStatement", "Autora");
        shown.node("note", typed(words("bibliography")));
        shown.node("hasItem", shown_item);

        let mut graph = vec![instance];
        keep_public(&mut graph);
        assert_eq!(write_turtle(&graph), write_turtle(&[shown]));
    }
}
