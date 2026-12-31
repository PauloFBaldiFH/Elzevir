// SPDX-License-Identifier: GPL-3.0-or-later
//! Series and related works back to `440`, `740`, `775` and `830` (bibframe-completo.md,
//! item 29, part 5d), and the other relations to their linking entries.

use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::Field;

use super::super::notes::note_code;
use super::super::relations::{INDEX_NOTES, TAGS, of_field};
use super::super::titles::Owner;
use super::described::StatementFields;
use super::fields::data_field;
use super::links;

/// The fields of series and related works.
pub(super) const RELATIONS: StatementFields = StatementFields {
    tags: &TAGS,
    read: of_field,
    write: field_of,
    twins: &[],
};

/// The field one relation is written as; `None` for any other statement.
fn field_of(owner: Owner, statement: &Statement) -> Option<Field> {
    if statement.property != "relation" {
        return None;
    }
    let Value::Resource(relation) = &statement.value else {
        return None;
    };
    let relationship = relation.statements.iter().find_map(|s| match &s.value {
        Value::Concept { scheme, code }
            if s.property == "relationship" && scheme == "relationship" =>
        {
            Some(code.as_str())
        }
        _ => None,
    })?;
    let related = relation.statements.iter().find_map(|s| match &s.value {
        Value::Resource(r) if s.property == "associatedResource" => Some(r),
        _ => None,
    })?;
    if owner == Owner::Instance || !own_field(relationship, relation, related) {
        return links::field_of(owner, relationship, relation, related);
    }
    let title = resource(related, "title")?;
    let mut subfields: Vec<(u8, &str)> = Vec::new();
    let (tag, indicators) = match (relationship, related.class.as_str()) {
        ("series", class @ ("Series" | "Hub")) => {
            subfields.extend(title_parts(title, b'a'));
            subfields.extend(literal(relation, "seriesEnumeration").map(|v| (b'v', v)));
            subfields.extend(
                resource(related, "identifiedBy")
                    .filter(|id| id.class == "Issn")
                    .and_then(|id| id.label.as_deref())
                    .map(|issn| (b'x', issn)),
            );
            if class == "Series" {
                (*b"440", *b" 0")
            } else {
                (*b"830", *b" 0")
            }
        }
        ("indexedin", "Work") => {
            subfields.extend(title_parts(title, b'a').into_iter().take(1));
            for (code, kind) in INDEX_NOTES {
                subfields.extend(note_of(related, kind).map(|text| (code, text)));
            }
            subfields.extend(
                resource(related, "identifiedBy")
                    .filter(|id| id.class == "Issn")
                    .and_then(|id| id.label.as_deref())
                    .map(|issn| (b'x', issn)),
            );
            (*b"510", *b"0 ")
        }
        ("part", "Work") => {
            subfields.extend(title_parts(title, b'a'));
            (*b"740", *b"02")
        }
        ("relatedwork", "Work") => {
            subfields.extend(title_parts(title, b'a'));
            (*b"740", *b"0 ")
        }
        ("otheredition", "Work") => {
            let agent = resource(related, "contribution")
                .and_then(|c| resource(c, "agent"))
                .and_then(|a| a.label.as_deref());
            subfields.extend(agent.map(|name| (b'a', name)));
            subfields.extend(title_parts(title, b't'));
            let instance = resource(related, "hasInstance");
            subfields.extend(
                instance
                    .and_then(|i| literal(i, "editionStatement"))
                    .map(|edition| (b'b', edition)),
            );
            subfields.extend(
                instance
                    .and_then(|i| resource(i, "identifiedBy"))
                    .and_then(|id| id.label.as_deref())
                    .map(|number| (b'w', number)),
            );
            (*b"775", *b"0 ")
        }
        _ => return None,
    };
    Some(data_field(tag, indicators, &subfields))
}

/// Whether a relation of the Work goes to one of this module's fields: a series described
/// as a series or a Hub, another edition, or a Work known by its title alone.
fn own_field(relationship: &str, relation: &Resource, related: &Resource) -> bool {
    match relationship {
        "series" => related.class != "Work",
        "part" | "otheredition" | "indexedin" => true,
        "relatedwork" => {
            relation.statements.len() == 2
                && related.statements.iter().all(|s| s.property == "title")
        }
        _ => false,
    }
}

/// The main title under `main`, then the part numbers and names.
fn title_parts(title: &Resource, main: u8) -> Vec<(u8, &str)> {
    let mut parts: Vec<(u8, &str)> = literal(title, "mainTitle")
        .map(|t| (main, t))
        .into_iter()
        .collect();
    for (code, property) in [(b'n', "partNumber"), (b'p', "partName")] {
        parts.extend(
            title
                .statements
                .iter()
                .filter(|s| s.property == property)
                .filter_map(|s| match &s.value {
                    Value::Literal { text, .. } => Some((code, text.as_str())),
                    _ => None,
                }),
        );
    }
    parts
}

/// The text of the note of `mnotetype` code `kind`.
fn note_of<'a>(of: &'a Resource, kind: &str) -> Option<&'a str> {
    of.statements.iter().find_map(|s| match &s.value {
        Value::Resource(note)
            if s.property == "note"
                && literal(note, "noteType").and_then(note_code) == Some(kind) =>
        {
            note.label.as_deref()
        }
        _ => None,
    })
}

fn resource<'a>(of: &'a Resource, property: &str) -> Option<&'a Resource> {
    of.statements.iter().find_map(|s| match &s.value {
        Value::Resource(r) if s.property == property => Some(r),
        _ => None,
    })
}

fn literal<'a>(of: &'a Resource, property: &str) -> Option<&'a str> {
    of.statements.iter().find_map(|s| match &s.value {
        Value::Literal { text, .. } if s.property == property => Some(text.as_str()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use elzevir_domain::statement::Description;
    use elzevir_marc::Record;

    use super::super::super::Marc;
    use super::super::super::relations::of_owner;
    use super::super::described::write;
    use super::*;

    #[test]
    fn every_relation_comes_back_from_the_field_it_is_written_to() {
        let fields = vec![
            data_field(*b"440", *b" 0", &[(b'a', "Coleção"), (b'v', "2")]),
            data_field(
                *b"510",
                *b"0 ",
                &[
                    (b'a', "Índice Fictício"),
                    (b'b', "1980-1990"),
                    (b'c', "v. 3, p. 12"),
                    (b'x', "1234-5678"),
                ],
            ),
            data_field(
                *b"740",
                *b"02",
                &[(b'a', "A Democracia"), (b'n', "Parte 1")],
            ),
            data_field(*b"740", *b"0 ", &[(b'a', "O Caso")]),
            data_field(
                *b"775",
                *b"0 ",
                &[
                    (b'a', "Ramalho"),
                    (b't', "Os fundamentos"),
                    (b'b', "7. ed"),
                    (b'w', "153256"),
                ],
            ),
            data_field(
                *b"830",
                *b" 0",
                &[(b'a', "Grandes vultos"), (b'v', "3"), (b'x', "1234-5678")],
            ),
        ];
        let source = Record {
            leader: *b"00000nam a2200000 i 4500",
            fields: fields.clone(),
        };
        let work = Description {
            classes: Vec::new(),
            statements: of_owner(&Marc(&source), Owner::Work),
        };
        assert_eq!(work.statements.len(), 6);
        let mut out = Record {
            leader: source.leader,
            fields: Vec::new(),
        };
        write(&mut out, &RELATIONS, &work, &Description::default(), None);
        assert_eq!(out.fields, fields);
    }
}
