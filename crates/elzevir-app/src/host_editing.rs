// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing the host entries of an Instance (docs/specs/catalog/parts-and-host.md, items 4,
//! 16, 21 and 22): what the screen sends, how it is checked, and the statements each row
//! becomes.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::Limits;
use serde::{Deserialize, Serialize};

use crate::catalog::NewRecord;
use crate::export::{ExportFailure, written_record};
use crate::hosts::{
    ControlNumber, MAX_HOSTS, PART_OF, RELATIONSHIP_SCHEME, described_host, described_part,
};
use crate::marc_mapping::linked_host_entry;

/// The longest text of a described host or of a place, in characters.
pub const MAX_HOST_TEXT: usize = 500;

/// A new family contained in other records (docs/specs/catalog/parts-and-host.md, item
/// 23): the family, then its host entries, written in one transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPart {
    /// The family.
    pub record: NewRecord,
    /// Its hosts, already normalized, as the `Hosts` change of an edit names them.
    pub hosts: Vec<HostChoice>,
}

/// One row of the "Contained in" field: the host and the place in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostChoice {
    /// The host.
    pub host: HostTarget,
    /// The place in the host (`$g`), such as "v. 3, n. 2 (2024), p. 15-32".
    pub place: Option<String>,
}

/// The host a row names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostTarget {
    /// An entry the Instance has, by its position among its host entries, kept as stored:
    /// only its place is the row's (item 15).
    Kept(usize),
    /// An Instance of this catalog, described from its record (item 16).
    Record(InstanceId),
    /// A host described in the row.
    Described(HostDescription),
}

/// A host the row describes (item 21).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostDescription {
    /// Title (`$t`).
    pub title: Option<String>,
    /// Main author (`$a`).
    pub author: Option<String>,
    /// Publication (`$d`).
    pub publication: Option<String>,
    /// ISSN (`$x`).
    pub issn: Option<String>,
    /// ISBN (`$z`).
    pub isbn: Option<String>,
}

/// One row of the "Contained in" field as the screen sends it (item 21): the stored entry
/// it keeps, by position, or the record chosen, or the description typed, and the place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostRow {
    /// The position of the stored entry the row keeps, as the form wrote it.
    #[serde(default)]
    pub kept: Option<String>,
    /// The record chosen as the host.
    #[serde(default)]
    pub record: Option<i64>,
    /// Title of a described host.
    #[serde(default)]
    pub title: Option<String>,
    /// Main author of a described host.
    #[serde(default)]
    pub author: Option<String>,
    /// Publication of a described host.
    #[serde(default)]
    pub publication: Option<String>,
    /// ISSN of a described host.
    #[serde(default)]
    pub issn: Option<String>,
    /// ISBN of a described host.
    #[serde(default)]
    pub isbn: Option<String>,
    /// The place in the host.
    #[serde(default)]
    pub place: Option<String>,
}

impl HostRow {
    /// The choice the row makes: a kept entry wins over a chosen record, which wins over
    /// the description the row's hidden fields may still hold.
    #[must_use]
    pub fn choice(self) -> HostChoice {
        let kept = self
            .kept
            .as_deref()
            .and_then(|kept| kept.trim().parse::<usize>().ok());
        let host = match (kept, self.record) {
            (Some(position), _) => HostTarget::Kept(position),
            (None, Some(record)) => HostTarget::Record(InstanceId(record)),
            (None, None) => HostTarget::Described(HostDescription {
                title: self.title,
                author: self.author,
                publication: self.publication,
                issn: self.issn,
                isbn: self.isbn,
            }),
        };
        HostChoice {
            host,
            place: self.place,
        }
    }
}

/// Why a row was refused (item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostProblem {
    /// More rows than an Instance may have.
    TooMany,
    /// A described host with neither a title nor an identifier.
    Empty,
    /// A text over [`MAX_HOST_TEXT`].
    TooLong,
    /// The Instance itself.
    Itself,
    /// A host an earlier row names.
    Twice,
    /// A host that is part of the Instance, or of one of its parts.
    Circle,
    /// No Instance has this number, or the kept entry is gone.
    Unknown,
    /// Another record has the host's control number, so the link cannot find it.
    Ambiguous,
}

impl HostProblem {
    /// The Fluent key of the message that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::TooMany => "edit-error-host-too-many",
            Self::Empty => "edit-error-host-empty",
            Self::TooLong => "edit-error-host-too-long",
            Self::Itself => "edit-error-host-itself",
            Self::Twice => "edit-error-host-twice",
            Self::Circle => "edit-error-host-circle",
            Self::Unknown => "edit-error-host-unknown",
            Self::Ambiguous => "edit-error-host-ambiguous",
        }
    }
}

/// A refused row: its position in the field, from 0, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRefusal {
    /// The row.
    pub row: usize,
    /// Why.
    pub problem: HostProblem,
}

/// Trims every row and checks what needs no storage: the number of rows, empty and long
/// descriptions, and long places.
///
/// # Errors
///
/// Every refused row.
pub fn normalize(choices: &mut [HostChoice]) -> Result<(), Vec<HostRefusal>> {
    let mut refused = Vec::new();
    if choices.len() > MAX_HOSTS {
        refused.push(HostRefusal {
            row: MAX_HOSTS,
            problem: HostProblem::TooMany,
        });
    }
    for (row, choice) in choices.iter_mut().enumerate() {
        let mut long = trim(&mut choice.place);
        if let HostTarget::Described(description) = &mut choice.host {
            for text in [
                &mut description.title,
                &mut description.author,
                &mut description.publication,
                &mut description.issn,
                &mut description.isbn,
            ] {
                long |= trim(text);
            }
            if description.title.is_none()
                && description.issn.is_none()
                && description.isbn.is_none()
            {
                refused.push(HostRefusal {
                    row,
                    problem: HostProblem::Empty,
                });
                continue;
            }
        }
        if long {
            refused.push(HostRefusal {
                row,
                problem: HostProblem::TooLong,
            });
        }
    }
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused)
    }
}

/// Trims `text`, empties a blank one, and says whether it is too long.
fn trim(text: &mut Option<String>) -> bool {
    if let Some(value) = text {
        let trimmed = value.trim();
        if trimmed.len() != value.len() {
            *value = trimmed.to_owned();
        }
    }
    if text.as_deref().is_some_and(str::is_empty) {
        *text = None;
    }
    text.as_deref()
        .is_some_and(|value| value.chars().count() > MAX_HOST_TEXT)
}

/// The entry of a host the row describes.
#[must_use]
pub fn described_entry(description: &HostDescription, place: Option<&str>) -> Statement {
    let mut host = Vec::new();
    if let Some(title) = &description.title {
        host.push(title_of(title));
    }
    host.extend(literal(
        "responsibilityStatement",
        description.author.as_deref(),
    ));
    host.extend(literal(
        "provisionActivityStatement",
        description.publication.as_deref(),
    ));
    host.extend(identifier("Issn", description.issn.as_deref()));
    host.extend(identifier("Isbn", description.isbn.as_deref()));
    entry(host, place)
}

/// The entry that links a host of this catalog, `host` being its stored record: the `773`
/// Koha's `generate_marc_host_field` writes from the record as the export writes it, read
/// back as an entry (item 16). `None` when the host has neither a title nor a control
/// number.
///
/// # Errors
///
/// When the export cannot write the host's record.
pub fn linked_entry(
    host: &NewRecord,
    place: Option<&str>,
) -> Result<Option<Statement>, ExportFailure> {
    let marc = written_record(host, &Limits::default())?;
    Ok(linked_host_entry(&marc, place))
}

/// The `bf:adminMetadata` statements of a host chosen without a control number, given
/// `number` as its control number (`001`): inside its first administrative metadata, after
/// the status and conventions that come before it in MARC, or in a new one (item 16, by
/// Paulo's choice of 2026-12-07).
#[must_use]
pub fn numbered(mut admin: Vec<Statement>, number: &ControlNumber) -> Vec<Statement> {
    let first = admin.iter_mut().find_map(|s| match &mut s.value {
        Value::Resource(resource) if s.property == "adminMetadata" => Some(resource),
        _ => None,
    });
    match first {
        Some(resource) => {
            let at = resource
                .statements
                .iter()
                .position(|s| !matches!(s.property.as_str(), "status" | "descriptionConventions"))
                .unwrap_or(resource.statements.len());
            resource.statements.insert(at, number.statement());
        }
        None => admin.push(resource(
            "adminMetadata",
            "AdminMetadata",
            None,
            vec![number.statement()],
        )),
    }
    admin
}

/// `stored` with `place` in place of its places; everything else stays as stored.
#[must_use]
pub fn placed(stored: &Statement, place: Option<&str>) -> Statement {
    let mut statement = stored.clone();
    if let Value::Resource(relation) = &mut statement.value {
        let at = relation
            .statements
            .iter()
            .position(|s| s.property == "part")
            .unwrap_or(relation.statements.len());
        relation.statements.retain(|s| s.property != "part");
        let at = at.min(relation.statements.len());
        if let Some(place) = place {
            relation
                .statements
                .insert(at, literal_statement("part", place));
        }
    }
    statement
}

/// The places of a stored entry, joined as the field shows them.
#[must_use]
pub fn place_of(stored: &Statement) -> Option<String> {
    let Value::Resource(relation) = &stored.value else {
        return None;
    };
    let places: Vec<&str> = relation
        .statements
        .iter()
        .filter(|s| s.property == "part")
        .filter_map(|s| match &s.value {
            Value::Literal { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    (!places.is_empty()).then(|| places.join("; "))
}

/// The Instance's `bf:relation` statements with `entries` as its host entries: its other
/// relations and named parts stay first, in their order.
#[must_use]
pub fn with_host_entries(relations: &[Statement], entries: Vec<Statement>) -> Vec<Statement> {
    let mut kept: Vec<Statement> = relations
        .iter()
        .filter(|s| described_host(s).is_none())
        .cloned()
        .collect();
    kept.extend(entries);
    kept
}

/// The Instance's `bf:relation` statements when its generic relations are replaced by
/// `posted`: its host entries and named parts, which have their own field, stay.
#[must_use]
pub fn with_other_relations(relations: &[Statement], posted: Vec<Statement>) -> Vec<Statement> {
    let mut kept: Vec<Statement> = posted.into_iter().filter(|s| !is_entry(s)).collect();
    kept.extend(relations.iter().filter(|s| is_entry(s)).cloned());
    kept
}

/// Whether `statement` is a host entry or a named part.
#[must_use]
pub fn is_entry(statement: &Statement) -> bool {
    described_host(statement).is_some() || described_part(statement).is_some()
}

fn entry(host: Vec<Statement>, place: Option<&str>) -> Statement {
    let mut relation = vec![
        Statement {
            property: "relationship".to_owned(),
            value: Value::Concept {
                scheme: RELATIONSHIP_SCHEME.to_owned(),
                code: PART_OF.to_owned(),
            },
        },
        resource("associatedResource", "Instance", None, host),
    ];
    relation.extend(place.map(|place| literal_statement("part", place)));
    resource("relation", "Relation", None, relation)
}

fn title_of(title: &str) -> Statement {
    resource(
        "title",
        "Title",
        None,
        vec![literal_statement("mainTitle", title)],
    )
}

fn identifier(class: &str, value: Option<&str>) -> Option<Statement> {
    value.map(|value| resource("identifiedBy", class, Some(value.to_owned()), Vec::new()))
}

fn literal(property: &str, text: Option<&str>) -> Option<Statement> {
    text.map(|text| literal_statement(property, text))
}

fn literal_statement(property: &str, text: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_view::host_entries;

    #[test]
    fn rows_are_trimmed_and_empty_or_long_ones_refused() {
        let mut choices = vec![
            HostChoice {
                host: HostTarget::Described(HostDescription {
                    title: Some("  Revista  ".to_owned()),
                    ..HostDescription::default()
                }),
                place: Some(" v. 1 ".to_owned()),
            },
            HostChoice {
                host: HostTarget::Described(HostDescription {
                    author: Some("Só autor".to_owned()),
                    ..HostDescription::default()
                }),
                place: None,
            },
            HostChoice {
                host: HostTarget::Record(InstanceId(3)),
                place: Some("x".repeat(MAX_HOST_TEXT + 1)),
            },
        ];
        let refused = normalize(&mut choices).unwrap_err();
        assert_eq!(
            refused,
            [
                HostRefusal {
                    row: 1,
                    problem: HostProblem::Empty
                },
                HostRefusal {
                    row: 2,
                    problem: HostProblem::TooLong
                },
            ]
        );
        assert_eq!(choices[0].place.as_deref(), Some("v. 1"));
        let HostTarget::Described(first) = &choices[0].host else {
            panic!("described")
        };
        assert_eq!(first.title.as_deref(), Some("Revista"));
        let mut many = vec![
            HostChoice {
                host: HostTarget::Record(InstanceId(1)),
                place: None,
            };
            MAX_HOSTS + 1
        ];
        assert!(
            normalize(&mut many)
                .unwrap_err()
                .iter()
                .any(|r| r.problem == HostProblem::TooMany)
        );
    }

    #[test]
    fn only_the_place_of_a_kept_entry_changes() {
        let entry = described_entry(
            &HostDescription {
                title: Some("Revista inventada".to_owned()),
                ..HostDescription::default()
            },
            Some("v. 1"),
        );
        let read = host_entries(std::slice::from_ref(&entry));
        assert_eq!(read[0].place.as_deref(), Some("v. 1"));
        let moved = placed(&entry, Some("v. 2"));
        assert_eq!(place_of(&moved).as_deref(), Some("v. 2"));
        assert_eq!(place_of(&placed(&entry, None)), None);
        assert_eq!(placed(&moved, Some("v. 1")), entry);
    }

    #[test]
    fn a_row_keeps_then_links_then_describes() {
        let row: HostRow =
            serde_json::from_str(r#"{"kept": "1", "record": 7, "title": "T", "place": "v. 2"}"#)
                .unwrap();
        assert_eq!(
            row.choice(),
            HostChoice {
                host: HostTarget::Kept(1),
                place: Some("v. 2".to_owned())
            }
        );
        let row: HostRow =
            serde_json::from_str(r#"{"kept": null, "record": 7, "title": "T"}"#).unwrap();
        assert_eq!(row.choice().host, HostTarget::Record(InstanceId(7)));
        let row: HostRow =
            serde_json::from_str(r#"{"kept": null, "record": null, "title": "T"}"#).unwrap();
        assert_eq!(
            row.choice().host,
            HostTarget::Described(HostDescription {
                title: Some("T".to_owned()),
                ..HostDescription::default()
            })
        );
        // The command's own shape is not a row.
        assert!(serde_json::from_str::<HostRow>(r#"{"host": {"Kept": 0}}"#).is_err());
    }

    #[test]
    fn a_host_gets_its_number_in_its_administrative_metadata() {
        let number = ControlNumber {
            number: "57".to_owned(),
            agency: None,
        };
        let given = numbered(Vec::new(), &number);
        assert_eq!(
            crate::hosts::own_control_number(&given),
            Some(number.clone())
        );
        let status = Statement {
            property: "status".to_owned(),
            value: Value::Concept {
                scheme: "mstatus".to_owned(),
                code: "n".to_owned(),
            },
        };
        let date = literal_statement("creationDate", "2026-12-07");
        let admin = vec![resource(
            "adminMetadata",
            "AdminMetadata",
            None,
            vec![status.clone(), date.clone()],
        )];
        let given = numbered(admin, &number);
        let Value::Resource(only) = &given[0].value else {
            panic!("administrative metadata")
        };
        assert_eq!(given.len(), 1);
        assert_eq!(only.statements, [status, number.statement(), date]);
    }

    #[test]
    fn host_entries_and_other_relations_are_replaced_apart() {
        let other = resource("relation", "Relation", Some("outra".to_owned()), Vec::new());
        let old = described_entry(
            &HostDescription {
                title: Some("Velha".to_owned()),
                ..HostDescription::default()
            },
            None,
        );
        let new = described_entry(
            &HostDescription {
                isbn: Some("9788535910667".to_owned()),
                ..HostDescription::default()
            },
            Some("p. 3"),
        );
        let relations = vec![old.clone(), other.clone()];
        assert_eq!(
            with_host_entries(&relations, vec![new.clone()]),
            [other.clone(), new.clone()]
        );
        // The generic field cannot drop or add an entry.
        assert_eq!(with_other_relations(&relations, vec![new]), [old]);
        assert!(!is_entry(&other));
    }
}
