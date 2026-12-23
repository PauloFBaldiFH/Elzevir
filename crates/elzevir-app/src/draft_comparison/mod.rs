// SPDX-License-Identifier: GPL-3.0-or-later
//! A record found elsewhere beside the stored one, part by part, and the changes that
//! complete the stored one without erasing anything
//! (docs/specs/catalog/copy-cataloging.md, items 25 and 29).

use std::collections::BTreeSet;

use elzevir_domain::catalog::IdentifierKind;
use elzevir_domain::statement::{Description, Statement};

use crate::catalog::{
    ClassChoice, InstanceChange, NewContribution, NewIdentifier, NewNote, NewRecord, NewSubject,
    WorkChange,
};
use crate::duplicates::same_author;
use crate::matching::identifier_key;
use crate::suggestion_catalog::folded;

/// Statements about the record that was copied, not about the book.
const ABOUT_THE_RECORD: &str = "adminMetadata";

/// Which block of the family is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// The Work.
    Work,
    /// The Instance.
    Instance,
}

/// One part of a block.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// The title of the block.
    Title,
    /// The subclasses of the block.
    Classes,
    /// The contributors of the Work.
    Contributions,
    /// The languages of the Work.
    Languages,
    /// The subjects of the Work.
    Subjects,
    /// The classification number of the Work, with its scheme.
    Classification,
    /// The summary of the Work.
    Summary,
    /// The target audience of the Work.
    Audience,
    /// The edition statement.
    Edition,
    /// The place of publication.
    Place,
    /// The publisher.
    Publisher,
    /// The date of publication.
    Date,
    /// The physical description.
    Extent,
    /// The series statement.
    Series,
    /// The identifiers of the Instance.
    Identifiers,
    /// The notes of the Instance.
    Notes,
    /// The statements of one property, by its local name.
    Property(String),
}

const WORK_PARTS: [Part; 8] = [
    Part::Title,
    Part::Contributions,
    Part::Languages,
    Part::Subjects,
    Part::Classification,
    Part::Summary,
    Part::Audience,
    Part::Classes,
];

const INSTANCE_PARTS: [Part; 10] = [
    Part::Title,
    Part::Edition,
    Part::Place,
    Part::Publisher,
    Part::Date,
    Part::Extent,
    Part::Series,
    Part::Identifiers,
    Part::Notes,
    Part::Classes,
];

/// Names the parts have in a form.
const NAMES: [(Part, &str); 16] = [
    (Part::Title, "title"),
    (Part::Classes, "classes"),
    (Part::Contributions, "contributions"),
    (Part::Languages, "languages"),
    (Part::Subjects, "subjects"),
    (Part::Classification, "classification"),
    (Part::Summary, "summary"),
    (Part::Audience, "audience"),
    (Part::Edition, "edition"),
    (Part::Place, "place"),
    (Part::Publisher, "publisher"),
    (Part::Date, "date"),
    (Part::Extent, "extent"),
    (Part::Series, "series"),
    (Part::Identifiers, "identifiers"),
    (Part::Notes, "notes"),
];

impl Part {
    /// The name of the part in a form: `subjects`, or `property:genreForm`.
    #[must_use]
    pub fn name(&self) -> String {
        if let Self::Property(property) = self {
            return format!("property:{property}");
        }
        let known = NAMES.iter().find(|(part, _)| part == self);
        known.map_or_else(String::new, |(_, name)| (*name).to_owned())
    }

    /// The part with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        if let Some(property) = name.strip_prefix("property:") {
            return Some(Self::Property(property.to_owned()));
        }
        let known = NAMES.iter().find(|(_, known)| *known == name);
        known.map(|(part, _)| part.clone())
    }

    /// Whether the part is a list in which values of two records live together.
    fn is_list(&self) -> bool {
        matches!(
            self,
            Self::Contributions
                | Self::Languages
                | Self::Subjects
                | Self::Identifiers
                | Self::Notes
        )
    }
}

/// One value of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// Text, as written.
    Text(String),
    /// A classification number and its scheme code.
    Number {
        /// The number.
        number: String,
        /// The scheme code, such as `ddc`.
        scheme: Option<String>,
    },
    /// The local name of a class.
    Class(String),
    /// A language code.
    Language(String),
    /// A contributor.
    Contributor(NewContribution),
    /// A subject.
    Subject(NewSubject),
    /// An identifier.
    Identifier(NewIdentifier),
    /// A note.
    Note(NewNote),
    /// A statement.
    Statement(Statement),
}

/// How the two records stand in one part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Both say the same.
    Equal,
    /// Only the stored record says it.
    OnlyHere,
    /// Only the record found says it.
    OnlyThere,
    /// Both say something, and not the same.
    Different,
}

/// One part of the two records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    /// The part.
    pub part: Part,
    /// How they stand.
    pub standing: Standing,
    /// What the stored record says.
    pub here: Vec<Said>,
    /// What the record found says.
    pub there: Vec<Said>,
    /// What completing the part adds to the stored record. Empty when there is nothing to
    /// add, or when adding would replace what is stored.
    pub adds: Vec<Said>,
}

/// Compares a block of `stored` with the same block of `found`, in the order of the parts.
/// A part that neither record says is left out.
#[must_use]
pub fn compare(block: Block, stored: &NewRecord, found: &NewRecord) -> Vec<Compared> {
    let typed: &[Part] = match block {
        Block::Work => &WORK_PARTS,
        Block::Instance => &INSTANCE_PARTS,
    };
    let properties: BTreeSet<&str> = [stored, found]
        .into_iter()
        .flat_map(|record| &described(block, record).statements)
        .map(|statement| statement.property.as_str())
        .filter(|property| *property != ABOUT_THE_RECORD)
        .collect();
    let properties = properties
        .into_iter()
        .map(|property| Part::Property(property.to_owned()));
    typed
        .iter()
        .cloned()
        .chain(properties)
        .filter_map(|part| compared(block, part, stored, found))
        .collect()
}

fn compared(block: Block, part: Part, stored: &NewRecord, found: &NewRecord) -> Option<Compared> {
    let (here, there) = (said(block, &part, stored), said(block, &part, found));
    let missing: Vec<Said> = missing_from(&here, &there);
    let standing = match (here.is_empty(), there.is_empty()) {
        (true, true) => return None,
        (false, true) => Standing::OnlyHere,
        (true, false) => Standing::OnlyThere,
        (false, false) if missing.is_empty() && missing_from(&there, &here).is_empty() => {
            Standing::Equal
        }
        (false, false) => Standing::Different,
    };
    let adds = if here.is_empty() || part.is_list() {
        joining(&here, missing)
    } else {
        Vec::new()
    };
    Some(Compared {
        part,
        standing,
        here,
        there,
        adds,
    })
}

/// The values of `there` that `here` does not have.
fn missing_from(here: &[Said], there: &[Said]) -> Vec<Said> {
    let known = |value: &&Said| !here.iter().any(|stored| same(stored, value));
    there.iter().filter(known).cloned().collect()
}

/// The values `added` as they join `here`: a Work has one main contributor.
fn joining(here: &[Said], mut added: Vec<Said>) -> Vec<Said> {
    let main = |value: &Said| matches!(value, Said::Contributor(who) if who.primary);
    if here.iter().any(main) {
        for value in &mut added {
            if let Said::Contributor(who) = value {
                who.primary = false;
            }
        }
    }
    added
}

/// Whether two values say the same.
fn same(one: &Said, other: &Said) -> bool {
    match (one, other) {
        (Said::Text(one), Said::Text(other)) => folded(one) == folded(other),
        // An abbreviated name and the full one are one person, as in the duplicates.
        (Said::Contributor(one), Said::Contributor(other)) => {
            one.kind == other.kind && same_author(Some(&one.heading), Some(&other.heading))
        }
        (Said::Subject(one), Said::Subject(other)) => {
            folded(&one.heading) == folded(&other.heading)
        }
        (Said::Identifier(one), Said::Identifier(other)) => number(one) == number(other),
        (Said::Note(one), Said::Note(other)) => {
            one.kind == other.kind && folded(&one.text) == folded(&other.text)
        }
        _ => one == other,
    }
}

/// What an identifier is compared by: an ISBN counts in either form.
fn number(identifier: &NewIdentifier) -> (IdentifierKind, String) {
    let key = identifier_key(identifier.kind, &identifier.value).map(|key| key.key);
    (
        identifier.kind,
        key.unwrap_or_else(|| folded(&identifier.value)),
    )
}

fn described(block: Block, record: &NewRecord) -> &Description {
    match block {
        Block::Work => &record.work_description,
        Block::Instance => &record.instance.description,
    }
}

/// What `record` says of `part`.
fn said(block: Block, part: &Part, record: &NewRecord) -> Vec<Said> {
    let instance = &record.instance;
    let text = |text: Option<&String>| {
        let text = text.filter(|text| !text.trim().is_empty());
        text.map(|text| Said::Text(text.clone()))
            .into_iter()
            .collect()
    };
    match part {
        Part::Title => text(Some(match block {
            Block::Work => &record.work_title,
            Block::Instance => &instance.title,
        })),
        Part::Classes => {
            let classes = described(block, record).classes.iter();
            classes.cloned().map(Said::Class).collect()
        }
        Part::Contributions => {
            let contributors = record.contributions.iter();
            contributors.cloned().map(Said::Contributor).collect()
        }
        Part::Languages => record
            .languages
            .iter()
            .cloned()
            .map(Said::Language)
            .collect(),
        Part::Subjects => record.subjects.iter().cloned().map(Said::Subject).collect(),
        Part::Classification => {
            let number = record.classification.iter().cloned();
            let scheme = &record.classification_scheme;
            number
                .map(|number| Said::Number {
                    number,
                    scheme: scheme.clone(),
                })
                .collect()
        }
        Part::Summary => text(record.summary.as_ref()),
        Part::Audience => text(record.audience.as_ref()),
        Part::Edition => text(instance.edition.as_ref()),
        Part::Place => text(instance.place.as_ref()),
        Part::Publisher => text(instance.publisher.as_ref()),
        Part::Date => text(instance.date.as_ref()),
        Part::Extent => text(instance.extent.as_ref()),
        Part::Series => text(instance.series.as_ref()),
        Part::Identifiers => {
            let identifiers = instance.identifiers.iter();
            identifiers.cloned().map(Said::Identifier).collect()
        }
        Part::Notes => instance.notes.iter().cloned().map(Said::Note).collect(),
        Part::Property(property) => {
            let statements = described(block, record).statements.iter();
            statements
                .filter(|statement| statement.property == *property)
                .cloned()
                .map(Said::Statement)
                .collect()
        }
    }
}

/// The changes that add to the Work of `stored` what `found` has in the parts `marked`.
/// Everything stored stays, in its order, before what is added.
#[must_use]
pub fn work_completion(
    stored: &NewRecord,
    found: &NewRecord,
    marked: &BTreeSet<Part>,
) -> Vec<WorkChange> {
    let completed = completed(Block::Work, stored, found, marked);
    completed
        .into_iter()
        .filter_map(|(part, values)| work_change(part, values))
        .collect()
}

/// As [`work_completion`], for the Instance.
#[must_use]
pub fn instance_completion(
    stored: &NewRecord,
    found: &NewRecord,
    marked: &BTreeSet<Part>,
) -> Vec<InstanceChange> {
    let completed = completed(Block::Instance, stored, found, marked);
    completed
        .into_iter()
        .filter_map(|(part, values)| instance_change(part, values))
        .collect()
}

/// Each part of `marked` that has something to add, with all its values.
fn completed(
    block: Block,
    stored: &NewRecord,
    found: &NewRecord,
    marked: &BTreeSet<Part>,
) -> Vec<(Part, Vec<Said>)> {
    let compared = compare(block, stored, found).into_iter();
    compared
        .filter(|compared| marked.contains(&compared.part) && !compared.adds.is_empty())
        .map(|compared| {
            let values = compared.here.into_iter().chain(compared.adds);
            (compared.part, values.collect())
        })
        .collect()
}

fn work_change(part: Part, values: Vec<Said>) -> Option<WorkChange> {
    let mut values = values.into_iter();
    Some(match part {
        Part::Classes => WorkChange::Classes(values.filter_map(class).collect()),
        Part::Contributions => WorkChange::Contributions(
            values
                .filter_map(|value| match value {
                    Said::Contributor(who) => Some(who),
                    _ => None,
                })
                .collect(),
        ),
        Part::Languages => WorkChange::Languages(
            values
                .filter_map(|value| match value {
                    Said::Language(code) => Some(code),
                    _ => None,
                })
                .collect(),
        ),
        Part::Subjects => WorkChange::Subjects(
            values
                .filter_map(|value| match value {
                    Said::Subject(subject) => Some(subject),
                    _ => None,
                })
                .collect(),
        ),
        Part::Classification => match values.next()? {
            Said::Number { number, scheme } => WorkChange::Classification {
                number: Some(number),
                scheme,
            },
            _ => return None,
        },
        Part::Summary => WorkChange::Summary(values.find_map(text)),
        Part::Audience => WorkChange::Audience(values.find_map(text)),
        Part::Property(property) => WorkChange::Statements {
            statements: values.filter_map(statement).collect(),
            property,
        },
        _ => return None,
    })
}

fn instance_change(part: Part, values: Vec<Said>) -> Option<InstanceChange> {
    let mut values = values.into_iter();
    Some(match part {
        Part::Classes => InstanceChange::Classes(values.filter_map(class).collect()),
        Part::Edition => InstanceChange::Edition(values.find_map(text)),
        Part::Place => InstanceChange::Place(values.find_map(text)),
        Part::Publisher => InstanceChange::Publisher(values.find_map(text)),
        Part::Date => InstanceChange::Date(values.find_map(text)),
        Part::Extent => InstanceChange::Extent(values.find_map(text)),
        Part::Series => InstanceChange::Series(values.find_map(text)),
        Part::Identifiers => InstanceChange::Identifiers(
            values
                .filter_map(|value| match value {
                    Said::Identifier(identifier) => Some(identifier),
                    _ => None,
                })
                .collect(),
        ),
        Part::Notes => InstanceChange::Notes(
            values
                .filter_map(|value| match value {
                    Said::Note(note) => Some(note),
                    _ => None,
                })
                .collect(),
        ),
        Part::Property(property) => InstanceChange::Statements {
            statements: values.filter_map(statement).collect(),
            property,
        },
        _ => return None,
    })
}

fn text(value: Said) -> Option<String> {
    match value {
        Said::Text(text) => Some(text),
        _ => None,
    }
}

fn class(value: Said) -> Option<ClassChoice> {
    match value {
        Said::Class(class) => Some(ClassChoice { class }),
        _ => None,
    }
}

fn statement(value: Said) -> Option<Statement> {
    match value {
        Said::Statement(statement) => Some(statement),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
