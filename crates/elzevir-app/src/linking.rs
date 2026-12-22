// SPDX-License-Identifier: GPL-3.0-or-later
//! The chain of a resource that changed its title: what came before it and what came after
//! (docs/specs/catalog/linking-entries.md, items 3 and 12).

use elzevir_domain::statement::{Description, Resource, Value};

/// What a resource says of an earlier one, in the order of the second indicator of `780`.
pub const EARLIER: [&str; 8] = [
    "continuationof",
    "continuedinpart",
    "replacementof",
    "replacementinpartof",
    "mergerof",
    "absorptionof",
    "absorptioninpartof",
    "separatedfrom",
];

/// An earlier resource, with no more said.
pub const PRECEDED_BY: &str = "precededby";

/// What a resource says of a later one, in the order of the second indicator of `785`.
pub const LATER: [&str; 8] = [
    "continuedby",
    "continuedinpartby",
    "replacedby",
    "replacedinpartby",
    "absorbedby",
    "absorbedinpartby",
    "splitinto",
    "mergedtoform",
];

/// A later resource, with no more said.
pub const SUCCEEDED_BY: &str = "succeededby";

/// The titles of the resources that come before and after the Work, in order, for search:
/// a title it no longer has still finds it.
#[must_use]
pub fn chain_titles(work: &Description) -> Vec<String> {
    work.statements
        .iter()
        .filter(|statement| statement.property == "relation")
        .filter_map(|statement| match &statement.value {
            Value::Resource(relation) if is_of_chain(relation) => Some(relation),
            _ => None,
        })
        .flat_map(|relation| resources(relation, "associatedResource"))
        .flat_map(|related| resources(related, "title"))
        .flat_map(|title| {
            title.statements.iter().filter_map(|s| match &s.value {
                Value::Literal { text, .. } if s.property == "mainTitle" => Some(text.clone()),
                _ => None,
            })
        })
        .collect()
}

fn is_of_chain(relation: &Resource) -> bool {
    relation.statements.iter().any(|s| match &s.value {
        Value::Concept { code, .. } if s.property == "relationship" => {
            let code = code.as_str();
            EARLIER.contains(&code)
                || LATER.contains(&code)
                || code == PRECEDED_BY
                || code == SUCCEEDED_BY
        }
        _ => false,
    })
}

fn resources<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a Resource> {
    of.statements.iter().filter_map(move |s| match &s.value {
        Value::Resource(resource) if s.property == property => Some(resource),
        _ => None,
    })
}
