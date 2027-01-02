// SPDX-License-Identifier: GPL-3.0-or-later
//! An authority as MADS/RDF, the vocabulary the Library of Congress publishes its own
//! authority file in (docs/specs/catalog/authority-export.md, items 18 to 24): its
//! authorized form, its variant forms, what identifies it elsewhere, the authorities it
//! refers to and its sources. It is written from the model alone.

use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::authority_relation::AuthorityRelation;
use elzevir_domain::catalog::{AuthorityLinkKind, NamePartKind};

use super::mads::{component_class, components, describe_subject, name_elements};
use super::{IriBase, Node, Object, literal};
use crate::authority_export::StoredAuthority;
use crate::catalog::{AuthorityLink, NewSubject};
use crate::import::authority::ControlKey;

/// `authority` as a `madsrdf:Authority`, named after the agent or the subject it is.
#[must_use]
pub fn authority_graph(authority: &StoredAuthority, base: &IriBase) -> Node {
    let mut node = labelled("Authority", "authoritativeLabel", &authority.form);
    node.iri = Some(base.authority(authority.entity));
    for variant in &authority.variants {
        node.add_mads(
            "hasVariant",
            nested(labelled("Variant", "variantLabel", variant)),
        );
    }
    if let Some(key) = &authority.source_key {
        let mut identifier = Node::mads("Identifier");
        identifier.add_mads("idScheme", literal(&key.agency));
        identifier.add_mads("idValue", literal(&key.number));
        node.add_mads("hasIdentifier", nested(identifier));
    }
    let own = authority.source_key.as_ref().map(ControlKey::qualified);
    for link in &authority.form.identifiers {
        // A `$0` with the record's own number says nothing more.
        if own.as_deref() != Some(link.value.trim()) {
            identify(&mut node, link);
        }
    }
    for link in &authority.links {
        node.add_mads(
            match link.relation {
                // A "see also" has no direction Elzevir knows of: the general relation is
                // the one that says nothing it does not know.
                AuthorityRelation::Related => "hasRelatedAuthority",
                AuthorityRelation::Broader => "hasBroaderAuthority",
                AuthorityRelation::Narrower => "hasNarrowerAuthority",
            },
            Object::Iri(base.authority(link.entity)),
        );
    }
    if let Some(thesaurus) = &authority.form.thesaurus {
        let mut scheme = Node::mads("MADSScheme");
        scheme.label(thesaurus);
        node.add_mads("isMemberOfMADSScheme", nested(scheme));
    }
    let written = authority
        .notes
        .iter()
        .filter(|note| note.kind == AuthorityNoteKind::Source)
        .map(|note| &note.text);
    for citation in authority.sources.iter().chain(written) {
        let mut source = Node::mads("Source");
        source.add_mads("citationSource", literal(citation));
        node.add_mads("hasSource", nested(source));
    }
    for note in &authority.notes {
        // `historyNote` is the history of the heading, not of who it names; the facts are
        // not in this format (authorities.md, item 117).
        let property = match note.kind {
            AuthorityNoteKind::Biography => "note",
            AuthorityNoteKind::Scope => "scopeNote",
            AuthorityNoteKind::Staff => "editorialNote",
            AuthorityNoteKind::Source | AuthorityNoteKind::Fact(_) => continue,
        };
        node.add_mads(property, literal(&note.text));
    }
    node
}

fn nested(node: Node) -> Object {
    Object::Node(Box::new(node))
}

/// A heading as a resource of its class and of `role` (`Authority` or `Variant`), with its
/// text as `label` and its parts.
fn labelled(role: &str, label: &str, form: &NewSubject) -> Node {
    let mut node = Node::default();
    node.add_mads(label, literal(&form.heading));
    if components(&form.heading).len() > 1 {
        // The complex subject's class comes with its components.
        describe_subject(form, &mut node);
    } else if let Some((name, title)) = name_and_title(form) {
        node.add_type("NameTitle");
        node.add_mads("componentList", Object::List(vec![name, title]));
    } else {
        node.add_type(component_class(form.kind));
        describe_subject(form, &mut node);
    }
    node.add_type(role);
    node
}

/// The name and the title of a name/title heading, each a component of its own; `None`
/// when the heading has no title, or nothing before it.
fn name_and_title(form: &NewSubject) -> Option<(Node, Node)> {
    let agent = form.kind.agent()?;
    let at = form
        .name_parts
        .iter()
        .position(|part| part.kind == NamePartKind::Title)?;
    let start = form.name_parts.get(at)?.start;
    let (byte, _) = form.heading.char_indices().nth(start)?;
    let name = form.heading.get(..byte)?.trim_end();
    let title = form.heading.get(byte..)?;
    if name.is_empty() {
        return None;
    }
    let mut first = Node::mads(component_class(form.kind));
    first.add_mads("authoritativeLabel", literal(name));
    if let Some(elements) = name_elements(agent, name, form.name_parts.get(..at)?) {
        first.add_mads("elementList", elements);
    }
    let mut second = Node::mads("Title");
    second.add_mads("authoritativeLabel", literal(title));
    Some((first, second))
}

/// What identifies the authority elsewhere: an address is a link, to the thing itself or
/// to another file's authority for it; anything else is an identifier.
fn identify(node: &mut Node, link: &AuthorityLink) {
    let value = link.value.trim();
    if value.starts_with("http://") || value.starts_with("https://") {
        let property = match link.kind {
            AuthorityLinkKind::RealWorldObject => "identifiesRWO",
            AuthorityLinkKind::AuthorityRecord => "hasExactExternalAuthority",
        };
        node.add_mads(property, Object::Iri(value.to_owned()));
        return;
    }
    let qualified = value
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .filter(|(agency, number)| !agency.is_empty() && !number.trim().is_empty());
    let mut identifier = Node::mads("Identifier");
    if let Some((agency, _)) = qualified {
        identifier.add_mads("idScheme", literal(agency));
    }
    let number = qualified.map_or(value, |(_, number)| number.trim());
    identifier.add_mads("idValue", literal(number));
    node.add_mads("hasIdentifier", nested(identifier));
}

#[cfg(test)]
#[path = "authority_tests.rs"]
mod tests;
