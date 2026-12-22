// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking entries (`760` to `787`, but `773`, `774` and `775`) as relations
//! (docs/specs/catalog/linking-entries.md), after the Library of Congress conversion
//! (`marc2bibframe2`: `ConvSpec-760-788-Links.xsl`).
//!
//! Each becomes a `bf:relation` with its `bf:relationship` from the `relationship` list and
//! the other resource described in place: a `bf:Work` with its Instance, or for `776` and
//! `777`, which relate manifestations, a `bf:Instance`. The first indicator, `$7`, `$6`
//! and `$8` are MARC coding and stay in the original record.

use elzevir_domain::statement::{Resource, Statement, Value};

use super::titles::Owner;
use super::{DataField, Marc, text};
use crate::linking::{EARLIER, LATER, PRECEDED_BY, SUCCEEDED_BY};

/// The linking entries with one relationship each, and what they relate (item 2).
pub(super) const PLAIN: [(&[u8; 3], &str, Owner); 10] = [
    (b"760", "series", Owner::Work),
    (b"762", "subseries", Owner::Work),
    (b"765", "translationof", Owner::Work),
    (b"767", "translatedas", Owner::Work),
    (b"770", "supplement", Owner::Work),
    (b"772", "supplementto", Owner::Work),
    (b"776", "otherphysicalformat", Owner::Instance),
    (b"777", "issuedwith", Owner::Instance),
    (b"786", "datasource", Owner::Work),
    (b"787", "relatedwork", Owner::Work),
];

/// The texts of the related Instance, in the order they are written (item 5).
pub(super) const TEXTS: [(u8, &str); 4] = [
    (b'b', "editionStatement"),
    (b'd', "provisionActivityStatement"),
    (b'k', "seriesStatement"),
    (b'h', "extent"),
];

/// The identifiers of the related Instance, in the order they are written. `$w` keeps its
/// agency in the text, `(AGENCY)NUMBER`, as in `775`.
pub(super) const IDENTIFIERS: [(u8, &str); 7] = [
    (b'x', "Issn"),
    (b'z', "Isbn"),
    (b'y', "Coden"),
    (b'r', "ReportNumber"),
    (b'u', "Strn"),
    (b'o', "Identifier"),
    (b'w', "Local"),
];

/// The relations every linking entry of a record gives, in record order: those of the Work,
/// then those of the Instance.
pub(super) fn of_record(marc: &Marc<'_>) -> (Vec<Statement>, Vec<Statement>) {
    let (work, instance): (Vec<_>, Vec<_>) = marc
        .data_in(&super::relations::TAGS)
        .filter_map(|(tag, field)| of_field(*tag, field))
        .partition(|(owner, _)| *owner == Owner::Work);
    let statements = |found: Vec<(Owner, Statement)>| found.into_iter().map(|(_, s)| s).collect();
    (statements(work), statements(instance))
}

/// The relation one linking entry gives; `None` for another field or an entry that neither
/// names nor identifies the other resource.
pub(super) fn of_field(tag: [u8; 3], field: DataField<'_>) -> Option<(Owner, Statement)> {
    let (relationship, owner) = relationship(tag, field.indicators[1])?;
    let titles: Vec<Statement> = (*b"ts")
        .into_iter()
        .filter_map(|code| field.text(code))
        .map(|title| resource("title", "Title", None, vec![literal("mainTitle", title)]))
        .collect();
    let identifiers = IDENTIFIERS.iter().flat_map(|(code, class)| {
        field
            .values(*code)
            .filter_map(text::trimmed)
            .map(|number| resource("identifiedBy", class, Some(number), Vec::new()))
    });
    let mut instance = texts(field);
    instance.extend(identifiers);
    let identified = instance.iter().any(|s| s.property == "identifiedBy");
    if titles.is_empty() && !identified {
        return None;
    }
    let notes = field.values(b'n').filter_map(text::clean);
    instance.extend(notes.map(|note| resource("note", "Note", Some(note), Vec::new())));

    let mut related = titles;
    let class = match owner {
        Owner::Work => {
            related.extend(field.text(b'a').map(contribution));
            if !instance.is_empty() {
                related.push(resource("hasInstance", "Instance", None, instance));
            }
            "Work"
        }
        Owner::Instance => {
            related.extend(
                field
                    .text(b'a')
                    .map(|name| literal("responsibilityStatement", name)),
            );
            related.extend(instance);
            "Instance"
        }
    };
    let mut statements = vec![
        Statement {
            property: "relationship".to_owned(),
            value: Value::Concept {
                scheme: "relationship".to_owned(),
                code: relationship.to_owned(),
            },
        },
        resource("associatedResource", class, None, related),
    ];
    statements.extend(
        field
            .values(b'g')
            .filter_map(text::trimmed)
            .map(|parts| literal("part", parts)),
    );
    statements.extend(
        field
            .values(b'i')
            .filter_map(text::clean)
            .map(|text| resource("note", "Note", Some(text), Vec::new())),
    );
    Some((owner, resource("relation", "Relation", None, statements)))
}

/// What `tag` says with its second indicator, and which entity says it.
fn relationship(tag: [u8; 3], second: u8) -> Option<(&'static str, Owner)> {
    let by_indicator = |codes: &[&'static str; 8], other: &'static str| {
        let code = second
            .checked_sub(b'0')
            .and_then(|digit| codes.get(usize::from(digit)))
            .copied()
            .unwrap_or(other);
        (code, Owner::Work)
    };
    match &tag {
        b"780" => Some(by_indicator(&EARLIER, PRECEDED_BY)),
        // "Changed back to": the list has no term of its own for it.
        b"785" if second == b'8' => Some((LATER[0], Owner::Work)),
        b"785" => Some(by_indicator(&LATER, SUCCEEDED_BY)),
        _ => PLAIN
            .iter()
            .find(|(plain, _, _)| **plain == tag)
            .map(|(_, code, owner)| (*code, *owner)),
    }
}

/// The edition, publication, series and extent as the entry transcribes them.
fn texts(field: DataField<'_>) -> Vec<Statement> {
    TEXTS
        .iter()
        .flat_map(|(code, property)| {
            field
                .values(*code)
                .filter_map(text::clean)
                .map(|value| match *property {
                    "extent" => resource(property, "Extent", Some(value), Vec::new()),
                    _ => literal(property, value),
                })
        })
        .collect()
}

fn contribution(name: String) -> Statement {
    let agent = resource("agent", "Agent", Some(name), Vec::new());
    resource("contribution", "Contribution", None, vec![agent])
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
