// SPDX-License-Identifier: GPL-3.0-or-later
//! Host item entries (`773`) and constituent unit entries (`774`) as relations of the
//! Instance (docs/specs/catalog/parts-and-host.md, items 2, 9, 10 and 12).
//!
//! Each `773` becomes a `bf:relation` of the Instance: a `bf:Relation` with the
//! `bf:relationship` `partof`, the host as a `bf:Instance` described in place, and the place
//! in the host (`$g`) as `bf:part`. A `774` is the same with the relationship `part`
//! ("contains") and the part described in place. The indicators, `$7`, `$6` and `$8` are
//! MARC coding and stay in the original record.

use elzevir_domain::statement::{Resource, Statement, Value};

use super::titles::Owner;
use super::{DataField, Marc, text};
use crate::hosts::{ControlNumber, HAS_PART, PART_OF, RELATIONSHIP_SCHEME};

/// The fields this module reads, in tag order.
pub(super) const TAGS: [&[u8; 3]; 2] = [b"773", b"774"];

/// The host entries and named parts of the Instance, in record order.
pub(super) fn of_instance(marc: &Marc<'_>) -> Vec<Statement> {
    marc.data_in(&TAGS)
        .filter_map(|(tag, field)| of_field(*tag, field))
        .map(|(_, statement)| statement)
        .collect()
}

/// The relations of one of the two fields alone, in record order.
pub(super) fn of_tag(marc: &Marc<'_>, tag: [u8; 3]) -> Vec<Statement> {
    marc.data_in(&TAGS)
        .filter(|(field_tag, _)| **field_tag == tag)
        .filter_map(|(field_tag, field)| of_field(*field_tag, field))
        .map(|(_, statement)| statement)
        .collect()
}

/// The relation one `773` or `774` gives; `None` when it neither names nor identifies
/// the other Instance.
pub(super) fn of_field(tag: [u8; 3], field: DataField<'_>) -> Option<(Owner, Statement)> {
    let relationship = match &tag {
        b"773" => PART_OF,
        b"774" => HAS_PART,
        _ => return None,
    };
    let host = described(field);
    let identifies = host
        .iter()
        .any(|s| matches!(s.property.as_str(), "title" | "identifiedBy"));
    if !identifies {
        return None;
    }
    let mut statements = vec![
        Statement {
            property: "relationship".to_owned(),
            value: Value::Concept {
                scheme: RELATIONSHIP_SCHEME.to_owned(),
                code: relationship.to_owned(),
            },
        },
        resource("associatedResource", "Instance", None, host),
    ];
    let places: Vec<String> = field.values(b'g').filter_map(text::trimmed).collect();
    let places = if places.is_empty() {
        field.values(b'q').filter_map(text::trimmed).collect()
    } else {
        places
    };
    statements.extend(places.into_iter().map(|place| literal("part", place)));
    statements.extend(
        field
            .values(b'i')
            .filter_map(text::clean)
            .map(|text| resource("note", "Note", Some(text), Vec::new())),
    );
    Some((
        Owner::Instance,
        resource("relation", "Relation", None, statements),
    ))
}

/// The other Instance as the field describes it (item 10).
fn described(field: DataField<'_>) -> Vec<Statement> {
    let mut host = Vec::new();
    if let Some(title) = field.text(b't') {
        host.push(resource(
            "title",
            "Title",
            None,
            vec![literal("mainTitle", title)],
        ));
    }
    if let Some(uniform) = field.text(b's') {
        let title = resource("title", "Title", None, vec![literal("mainTitle", uniform)]);
        host.push(resource("instanceOf", "Work", None, vec![title]));
    }
    let texts: [(u8, &str); 5] = [
        (b'a', "responsibilityStatement"),
        (b'b', "editionStatement"),
        (b'd', "provisionActivityStatement"),
        (b'k', "seriesStatement"),
        (b'h', "extent"),
    ];
    for (code, property) in texts {
        for value in field.values(code).filter_map(text::clean) {
            host.push(if property == "extent" {
                resource(property, "Extent", Some(value), Vec::new())
            } else {
                literal(property, value)
            });
        }
    }
    for (code, class) in [(b'x', "Issn"), (b'z', "Isbn"), (b'o', "Identifier")] {
        host.extend(
            field
                .values(code)
                .filter_map(text::trimmed)
                .map(|value| resource("identifiedBy", class, Some(value), Vec::new())),
        );
    }
    host.extend(
        field
            .values(b'w')
            .filter_map(text::trimmed)
            .filter_map(|w| ControlNumber::parse(&w))
            .map(|number| number.statement()),
    );
    host.extend(
        field
            .values(b'n')
            .filter_map(text::clean)
            .map(|note| resource("note", "Note", Some(note), Vec::new())),
    );
    host
}

fn resource(
    property: &str,
    class: &str,
    label: Option<String>,
    statements: Vec<Statement>,
) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label,
            statements,
        }),
    }
}

fn literal(property: &str, text: String) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text,
            language: None,
        },
    }
}
