// SPDX-License-Identifier: GPL-3.0-or-later
//! Host entries back to `773` and named parts back to `774`
//! (docs/specs/catalog/parts-and-host.md, items 14 to 17).

use elzevir_domain::statement::{Description, Resource, Statement, Value};
use elzevir_marc::{Field, Record, Subfield};

use super::super::hosts::{TAGS, of_field};
use super::fields::data_field;
use super::{mapped, rebuild};
use crate::hosts::{described_host, described_part};

/// Rewrites the `773` and `774` fields when the relations differ from those of `before`: an
/// unchanged entry keeps its original field (item 14), an entry whose place alone changed
/// keeps its original field with the new `$g` (item 15), any other is written anew
/// (item 16).
pub(super) fn write(out: &mut Record, instance: &Description, before: Option<&Description>) {
    let wanted = entries(instance);
    if before.is_some_and(|before| entries(before) == wanted) {
        return;
    }
    let current = mapped(out, &TAGS, |tag, field| {
        of_field(tag, field).map(|(_, statement)| statement)
    });
    rebuild(out, &current, &wanted, field_of, |entry, current| {
        let (_, _, field) = current
            .iter()
            .find(|(_, original, _)| without_place(original) == without_place(entry))?;
        Some(with_places(field, &places(entry)))
    });
}

fn entries(description: &Description) -> Vec<Statement> {
    description
        .statements
        .iter()
        .filter(|statement| {
            described_host(statement).is_some() || described_part(statement).is_some()
        })
        .cloned()
        .collect()
}

/// The entry without its `bf:part`, to tell a change of place from any other.
fn without_place(entry: &Statement) -> Statement {
    let mut entry = entry.clone();
    if let Value::Resource(relation) = &mut entry.value {
        relation.statements.retain(|s| s.property != "part");
    }
    entry
}

fn places(entry: &Statement) -> Vec<&str> {
    match &entry.value {
        Value::Resource(relation) => relation
            .statements
            .iter()
            .filter(|s| s.property == "part")
            .filter_map(|s| literal_of(s))
            .collect(),
        _ => Vec::new(),
    }
}

/// `field` with its `$g` replaced by `places`, where the first `$g` stood or last.
fn with_places(field: &Field, places: &[&str]) -> Field {
    let mut field = field.clone();
    if let Field::Data { subfields, .. } = &mut field {
        let at = subfields
            .iter()
            .position(|s| s.code == b'g')
            .unwrap_or(subfields.len());
        subfields.retain(|s| s.code != b'g');
        let at = at.min(subfields.len());
        subfields.splice(
            at..at,
            places.iter().map(|place| Subfield {
                code: b'g',
                value: place.as_bytes().to_vec(),
            }),
        );
    }
    field
}

/// The `773` of a host entry or the `774` of a named part, in the order of Koha's
/// `generate_marc_host_field` (items 16 and 17), with the relationship text first and the
/// place last.
fn field_of(entry: &Statement) -> Field {
    let (tag, host) = match described_host(entry) {
        Some(host) => (*b"773", Some(host)),
        None => (*b"774", described_part(entry)),
    };
    let Value::Resource(relation) = &entry.value else {
        return data_field(tag, *b"0 ", &[]);
    };
    let host_statements = host.map_or(&[][..], |h| h.statements.as_slice());
    let labels = |property: &str, of: &[Statement]| -> Vec<String> {
        of.iter()
            .filter(|s| s.property == property)
            .filter_map(|s| match &s.value {
                Value::Resource(r) => r.label.clone(),
                Value::Literal { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    let mut subfields: Vec<(u8, String)> = Vec::new();
    let relationship = labels("note", &relation.statements);
    subfields.extend(relationship.iter().map(|text| (b'i', text.clone())));
    let literals = |property: &str| labels(property, host_statements);
    subfields.extend(
        literals("responsibilityStatement")
            .into_iter()
            .map(|v| (b'a', v)),
    );
    subfields.extend(titles(host_statements).into_iter().map(|v| (b't', v)));
    subfields.extend(literals("editionStatement").into_iter().map(|v| (b'b', v)));
    let uniform = host_statements
        .iter()
        .filter(|s| s.property == "instanceOf")
        .filter_map(|s| match &s.value {
            Value::Resource(work) => Some(titles(&work.statements)),
            _ => None,
        })
        .flatten();
    subfields.extend(uniform.map(|v| (b's', v)));
    subfields.extend(
        literals("provisionActivityStatement")
            .into_iter()
            .map(|v| (b'd', v)),
    );
    subfields.extend(literals("seriesStatement").into_iter().map(|v| (b'k', v)));
    subfields.extend(literals("extent").into_iter().map(|v| (b'h', v)));
    for (class, code) in [("Issn", b'x'), ("Isbn", b'z'), ("Identifier", b'o')] {
        subfields.extend(identifiers(host_statements, class).map(|v| (code, v)));
    }
    let keys = host.map(crate::hosts::keys_of).unwrap_or_default();
    subfields.extend(keys.into_iter().map(|key| (b'w', key.written())));
    subfields.extend(literals("note").into_iter().map(|v| (b'n', v)));
    subfields.extend(places(entry).into_iter().map(|v| (b'g', v.to_owned())));
    let second = if relationship.is_empty() { b' ' } else { b'8' };
    let pairs: Vec<(u8, &str)> = subfields.iter().map(|(c, v)| (*c, v.as_str())).collect();
    data_field(tag, [b'0', second], &pairs)
}

/// The main titles of the `bf:title` resources among `statements`.
fn titles(statements: &[Statement]) -> Vec<String> {
    statements
        .iter()
        .filter(|s| s.property == "title")
        .filter_map(|s| match &s.value {
            Value::Resource(title) => title
                .statements
                .iter()
                .find(|t| t.property == "mainTitle")
                .and_then(literal_of)
                .map(str::to_owned),
            _ => None,
        })
        .collect()
}

fn identifiers<'a>(
    statements: &'a [Statement],
    class: &'a str,
) -> impl Iterator<Item = String> + 'a {
    statements
        .iter()
        .filter(|s| s.property == "identifiedBy")
        .filter_map(move |s| match &s.value {
            Value::Resource(Resource {
                class: c, label, ..
            }) if c == class => label.clone(),
            _ => None,
        })
}

fn literal_of(statement: &Statement) -> Option<&str> {
    match &statement.value {
        Value::Literal { text, .. } => Some(text),
        _ => None,
    }
}
