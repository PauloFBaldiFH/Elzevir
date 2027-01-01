// SPDX-License-Identifier: GPL-3.0-or-later
//! A published deposit as BIBFRAME (deposit.md, stage 5, items 23 to 25): derived at the
//! boundary from the repository, never stored in the Instance's statements.

use super::{IriBase, Node, Object, literal};
use crate::export::{ExportedDeposit, ExportedFile};

/// The deposit's `bf:Item`, then one `bf:Collection` per digital collection it belongs to;
/// `instance` is the Instance's IRI, whose node gains the link to the Item and the
/// supplements.
pub(super) fn deposit_nodes(
    deposit: &ExportedDeposit,
    instance: &mut Node,
    instance_iri: &str,
    base: &IriBase,
) -> Vec<Node> {
    let item_iri = base.deposit(deposit.id);
    let mut item = Node::blank("Item");
    item.iri = Some(item_iri.clone());
    item.add("itemOf", Object::Iri(instance_iri.to_owned()));
    if let Some(page) = base.served(&deposit.page_path()) {
        item.add("electronicLocator", Object::Iri(page));
    }
    if let Some(primary) = &deposit.primary {
        if let Some(download) = base.served(&deposit.download_path(primary)) {
            item.add("electronicLocator", Object::Iri(download));
        }
        item.node(
            "digitalCharacteristic",
            Node::labelled("FileType", &primary.media_type),
        );
        item.node(
            "digitalCharacteristic",
            Node::labelled("FileSize", &primary.bytes.to_string()),
        );
    }
    item.node(
        "usageAndAccessPolicy",
        Node::labelled("AccessPolicy", "open access"),
    );
    if let Some(licence) = deposit.licence {
        let mut policy = Node::labelled("UsePolicy", licence.code());
        policy.iri = licence.address().map(str::to_owned);
        item.node("usageAndAccessPolicy", policy);
    }
    instance.add("hasItem", Object::Iri(item_iri.clone()));
    for file in &deposit.supplements {
        instance.node("supplementaryContent", supplement(deposit, file, base));
    }
    let mut nodes = vec![item];
    for (id, name) in &deposit.collections {
        let mut collection = Node::blank("Collection");
        collection.iri = Some(base.digital_collection(*id));
        collection.label(name);
        collection.add("hasPart", Object::Iri(item_iri.clone()));
        nodes.push(collection);
    }
    nodes
}

/// A supplement as a named `bf:SupplementaryContent` with its label and download address.
/// The IRI marks it as the deposit's, so reading the RDF back does not keep it as a
/// statement of the Instance.
fn supplement(deposit: &ExportedDeposit, file: &ExportedFile, base: &IriBase) -> Node {
    let mut node = Node::blank("SupplementaryContent");
    node.iri = Some(base.deposit_file(deposit.id, file.file));
    node.properties
        .push((format!("{}label", super::RDFS), literal(&file.label)));
    if let Some(download) = base.served(&deposit.download_path(file)) {
        node.add("electronicLocator", Object::Iri(download));
    }
    node
}
