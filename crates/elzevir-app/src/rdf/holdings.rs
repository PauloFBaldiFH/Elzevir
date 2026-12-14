// SPDX-License-Identifier: GPL-3.0-or-later
//! The summary holdings of an Instance's subscriptions as BIBFRAME
//! (docs/specs/serials/history-and-alerts.md, item 32): one `bf:Item` per subscription, as
//! LC's `marc2bibframe2` reads an `852`/`866` pair, derived at the boundary and never
//! stored.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::{IriBase, Node, Object};
use crate::export::HoldingsSummary;

/// Adds one `bf:Item` per summary to `graph`, the graph of `instance`, after its other
/// nodes, and links the Instance's node to each. The Item is named under the subscription,
/// not as an Item of the catalog, so reading the RDF back does not make it one.
pub(super) fn add_holdings(
    graph: &mut Vec<Node>,
    instance: InstanceId,
    summaries: &[HoldingsSummary],
    base: &IriBase,
) {
    let instance_iri = base.entity(EntityRef {
        entity: EntityKind::Instance,
        id: instance.0,
    });
    let items = summaries
        .iter()
        .map(|summary| holdings_node(summary, &instance_iri, base))
        .collect::<Vec<_>>();
    if let Some(node) = graph
        .iter_mut()
        .find(|node| node.iri.as_deref() == Some(instance_iri.as_str()))
    {
        for item in &items {
            if let Some(iri) = &item.iri {
                node.add("hasItem", Object::Iri(iri.clone()));
            }
        }
    }
    graph.extend(items);
}

/// The `bf:Item` of one summary: the branch, the shelving place and the call number of the
/// `852`, then the received list and the notes of the `866`, the staff one with the note
/// type "internal" as Items' staff notes (item-batches.md, item 19).
fn holdings_node(summary: &HoldingsSummary, instance: &str, base: &IriBase) -> Node {
    let mut node = Node::blank("Item");
    node.iri = Some(base.subscription_holdings(summary.subscription));
    node.add("itemOf", Object::Iri(instance.to_owned()));
    let mut unit = Node::labelled("Organization", &summary.branch);
    unit.iri = Some(base.organization(summary.branch_id));
    node.add("heldBy", Object::Node(Box::new(unit)));
    if let Some(shelving) = &summary.shelving {
        node.node("sublocation", Node::labelled("Sublocation", shelving));
    }
    if let Some(call_number) = &summary.call_number {
        node.node("shelfMark", Node::labelled("ShelfMark", call_number));
    }
    node.node(
        "enumerationAndChronology",
        Node::labelled("EnumerationAndChronology", &summary.received),
    );
    if let Some(note) = &summary.public_note {
        node.node("note", Node::labelled("Note", note));
    }
    if let Some(note) = &summary.staff_note {
        let mut staff = Node::labelled("Note", note);
        staff.text("noteType", "internal");
        node.node("note", staff);
    }
    node
}

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::BranchId;

    use super::*;
    use crate::export::InstanceLinks;
    use crate::rdf::record::tests::{items, record};
    use crate::rdf::{foreign_terms, read_turtle, record_graph, records_from, write_turtle};
    use crate::subscriptions::SubscriptionId;

    fn summaries() -> Vec<HoldingsSummary> {
        vec![
            HoldingsSummary {
                subscription: SubscriptionId(3),
                branch_id: BranchId(1),
                branch: "Biblioteca Central".to_owned(),
                shelving: Some("Hemeroteca".to_owned()),
                call_number: Some("050 R454".to_owned()),
                received: "No. 1; No. 2".to_owned(),
                public_note: Some("Falta o n. 3".to_owned()),
                staff_note: Some("Doacao".to_owned()),
            },
            HoldingsSummary {
                subscription: SubscriptionId(8),
                branch_id: BranchId(2),
                branch: "Anexo".to_owned(),
                shelving: None,
                call_number: None,
                received: "v. 1".to_owned(),
                public_note: None,
                staff_note: None,
            },
        ]
    }

    fn graph(base: &IriBase) -> Vec<Node> {
        let stored = record();
        let mut graph = record_graph(
            &stored,
            &items(),
            &[],
            None,
            &InstanceLinks::default(),
            base,
        );
        add_holdings(&mut graph, stored.instance, &summaries(), base);
        graph
    }

    #[test]
    fn each_summary_is_an_item_of_the_instance_named_under_its_subscription() {
        let base = IriBase::new("https://biblioteca.example/bf");
        let graph = graph(&base);
        assert_eq!(foreign_terms(&graph), Vec::<String>::new());
        insta::assert_snapshot!(write_turtle(&graph));
    }

    #[test]
    fn reading_the_rdf_back_leaves_the_summaries_out() {
        let base = IriBase::new("https://biblioteca.example/bf");
        let with = write_turtle(&graph(&base));
        let stored = record();
        let without = write_turtle(&record_graph(
            &stored,
            &items(),
            &[],
            None,
            &InstanceLinks::default(),
            &base,
        ));
        assert_ne!(with, without);
        assert_eq!(
            records_from(&read_turtle(&with).unwrap(), &base),
            records_from(&read_turtle(&without).unwrap(), &base)
        );
    }
}
