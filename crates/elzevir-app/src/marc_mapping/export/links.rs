// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking entries (`760` to `787`, but `773`, `774` and `775`) written from their relations
//! (docs/specs/catalog/linking-entries.md, items 7 to 10).

use elzevir_domain::statement::{Resource, Value};
use elzevir_marc::Field;

use super::super::links::{IDENTIFIERS, PLAIN, TEXTS};
use super::super::titles::Owner;
use super::fields::data_field;
use crate::linking::{EARLIER, LATER, PRECEDED_BY, SUCCEEDED_BY};

/// The entry `relation` is written as, for the relationship `code` and the resource
/// `related`; `None` when no linking entry says it.
pub(super) fn field_of(
    owner: Owner,
    code: &str,
    relation: &Resource,
    related: &Resource,
) -> Option<Field> {
    let class = match owner {
        Owner::Work => "Work",
        Owner::Instance => "Instance",
    };
    if related.class != class {
        return None;
    }
    let (tag, second) = tag_of(owner, code)?;
    let instance = match owner {
        Owner::Work => related.statements.iter().find_map(|s| match &s.value {
            Value::Resource(r) if s.property == "hasInstance" => Some(r),
            _ => None,
        }),
        Owner::Instance => Some(related),
    };
    let notes = labels(relation, "note", "Note");
    // Of a plain entry, `8` says that the display text is the one of `$i`.
    let second = second.unwrap_or(if notes.is_empty() { b' ' } else { b'8' });

    let mut subfields: Vec<(u8, &str)> = notes.into_iter().map(|text| (b'i', text)).collect();
    subfields.extend(author(owner, related).map(|name| (b'a', name)));
    let titles = resources(related, "title").filter_map(|title| literal(title, "mainTitle"));
    subfields.extend((*b"ts").into_iter().zip(titles));
    if let Some(instance) = instance {
        for (code, property) in TEXTS {
            subfields.extend(texts(instance, property).map(|text| (code, text)));
        }
        for (code, class) in IDENTIFIERS {
            subfields.extend(
                labels(instance, "identifiedBy", class)
                    .into_iter()
                    .map(|number| (code, number)),
            );
        }
        subfields.extend(
            labels(instance, "note", "Note")
                .into_iter()
                .map(|note| (b'n', note)),
        );
    }
    subfields.extend(texts(relation, "part").map(|parts| (b'g', parts)));
    if !subfields
        .iter()
        .any(|(code, _)| b"tsxzyruow".contains(code))
    {
        return None;
    }
    Some(data_field(tag, [b'0', second], &subfields))
}

/// The tag a relationship is written as and, for `780` and `785`, its second indicator.
fn tag_of(owner: Owner, code: &str) -> Option<([u8; 3], Option<u8>)> {
    if owner == Owner::Work {
        for (tag, codes, other) in [
            (*b"780", EARLIER, PRECEDED_BY),
            (*b"785", LATER, SUCCEEDED_BY),
        ] {
            if code == other {
                return Some((tag, Some(b'0')));
            }
            if let Some((_, digit)) = codes.iter().zip(b'0'..).find(|(known, _)| **known == code) {
                return Some((tag, Some(digit)));
            }
        }
    }
    PLAIN
        .iter()
        .find(|(_, known, of)| *known == code && *of == owner)
        .map(|(tag, _, _)| (**tag, None))
}

fn author(owner: Owner, related: &Resource) -> Option<&str> {
    match owner {
        Owner::Work => resources(related, "contribution")
            .flat_map(|contribution| resources(contribution, "agent"))
            .find_map(|agent| agent.label.as_deref()),
        Owner::Instance => literal(related, "responsibilityStatement"),
    }
}

/// The texts of `property`, written as literals or as labelled resources.
fn texts<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a str> {
    of.statements
        .iter()
        .filter(move |s| s.property == property)
        .filter_map(|s| match &s.value {
            Value::Literal { text, .. } => Some(text.as_str()),
            Value::Resource(r) => r.label.as_deref(),
            _ => None,
        })
}

fn labels<'a>(of: &'a Resource, property: &'a str, class: &str) -> Vec<&'a str> {
    resources(of, property)
        .filter(|r| r.class == class)
        .filter_map(|r| r.label.as_deref())
        .collect()
}

fn resources<'a>(of: &'a Resource, property: &'a str) -> impl Iterator<Item = &'a Resource> {
    of.statements
        .iter()
        .filter(move |s| s.property == property)
        .filter_map(|s| match &s.value {
            Value::Resource(r) => Some(r),
            _ => None,
        })
}

fn literal<'a>(of: &'a Resource, property: &'a str) -> Option<&'a str> {
    texts(of, property).next()
}
