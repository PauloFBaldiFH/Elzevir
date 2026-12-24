// SPDX-License-Identifier: GPL-3.0-or-later
//! The property a batch changes and the values it takes, read from the image of a block and
//! written with the changes of the record form (docs/specs/catalog/record-batches.md, items
//! 7 to 9 and 17).

use elzevir_data::bibframe;
use elzevir_domain::catalog::{WorkId, WorkRelationKind};
use elzevir_domain::quality::PUBLICATION_PARTS;
use elzevir_domain::statement::{EntityKind, Statement, Value};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

use crate::catalog::{
    ClassChoice, InstanceChange, NewContribution, NewNote, NewSubject, NewWorkRelation, WorkChange,
};
use crate::entity_image::{ContributionImage, EntityImage, InstanceImage, SubjectImage, WorkImage};

/// What no batch changes (item 8), whatever the entity.
const NOT_OFFERED: [&str; 7] = [
    "identifiedBy",
    "coverArt",
    "expressionOf",
    "hasExpression",
    "hasInstance",
    "instanceOf",
    "hasItem",
];

/// The subclasses of the entity, which the ontology says with `rdf:type`.
const TYPE: &str = "type";
/// The preferred title and the other ones.
const TITLE: &str = "title";
/// The hosts and the other relations of an Instance, which have a command of their own.
const RELATION: &str = "relation";

/// A property a batch may change in the Works or in the Instances of a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct BatchProperty {
    entity: EntityKind,
    property: &'static str,
}

/// No batch changes this property of this entity (items 7 and 8).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no batch changes {property} of {entity:?}")]
pub struct NotOffered {
    /// The entity given.
    pub entity: EntityKind,
    /// The property given.
    pub property: String,
}

/// Read through [`BatchProperty::new`]: a name this build does not know is refused.
impl<'de> Deserialize<'de> for BatchProperty {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Named {
            entity: EntityKind,
            property: String,
        }
        let named = Named::deserialize(deserializer)?;
        Self::new(named.entity, &named.property).map_err(D::Error::custom)
    }
}

impl BatchProperty {
    /// The property called `property` of `entity`, by its name in the ontology, one of
    /// [`PUBLICATION_PARTS`], or `type`.
    ///
    /// # Errors
    ///
    /// [`NotOffered`].
    pub fn new(entity: EntityKind, property: &str) -> Result<Self, NotOffered> {
        offered(entity)
            .into_iter()
            .find(|offered| offered.property == property)
            .ok_or_else(|| NotOffered {
                entity,
                property: property.to_owned(),
            })
    }

    /// The entity it is of.
    #[must_use]
    pub const fn entity(self) -> EntityKind {
        self.entity
    }

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.property
    }

    /// Whether it is the title, of which only the text changes (item 15).
    #[must_use]
    pub fn is_title(self) -> bool {
        self.property == TITLE
    }

    /// The kind of value it has beside its statements: that of its own field, when it has
    /// one.
    #[must_use]
    pub fn field(self) -> Option<ValueKind> {
        Some(match (self.entity, self.property) {
            (EntityKind::Work | EntityKind::Instance, TYPE) => ValueKind::Class,
            (EntityKind::Work, TITLE | "summary" | "intendedAudience")
            | (EntityKind::Instance, TITLE | "editionStatement" | "extent" | "seriesStatement") => {
                ValueKind::Text
            }
            (EntityKind::Work, "language") => ValueKind::Language,
            (EntityKind::Work, "classification") => ValueKind::Classification,
            (EntityKind::Work, "contribution") => ValueKind::Contribution,
            (EntityKind::Work, "subject") => ValueKind::Subject,
            (EntityKind::Work, name) if relation_named(name).is_some() => ValueKind::Work,
            (EntityKind::Instance, "note") => ValueKind::Note,
            (EntityKind::Instance, name) if PUBLICATION_PARTS.contains(&name) => ValueKind::Text,
            _ => return None,
        })
    }
}

/// How a Work relates to another under the property `name`.
fn relation_named(name: &str) -> Option<WorkRelationKind> {
    use WorkRelationKind::{AdaptationOf, ContinuationOf, PartOf, SupplementTo, TranslationOf};
    [
        TranslationOf,
        AdaptationOf,
        PartOf,
        SupplementTo,
        ContinuationOf,
    ]
    .into_iter()
    .find(|kind| kind.bibframe_property() == name)
}

/// Every property a batch may change in `entity`: the subclasses, then those of the ontology
/// by name. None for a Hub or an Item.
#[must_use]
pub fn offered(entity: EntityKind) -> Vec<BatchProperty> {
    if !matches!(entity, EntityKind::Work | EntityKind::Instance) {
        return Vec::new();
    }
    let one = |property| BatchProperty { entity, property };
    let mut offered = vec![one(TYPE)];
    for property in bibframe::properties_of(entity.bibframe()) {
        if NOT_OFFERED.contains(&property.name)
            || (entity == EntityKind::Instance && property.name == RELATION)
        {
            continue;
        }
        if entity == EntityKind::Instance && property.name == "provisionActivity" {
            offered.extend(PUBLICATION_PARTS.map(one));
        }
        offered.push(one(property.name));
    }
    offered
}

/// The kinds of value that have a field of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// A text, of which there is one.
    Text,
    /// A subclass of the entity.
    Class,
    /// A language.
    Language,
    /// The main classification, of which there is one.
    Classification,
    /// A contributor.
    Contribution,
    /// A subject.
    Subject,
    /// A note.
    Note,
    /// Another Work.
    Work,
}

impl ValueKind {
    /// Whether an entity has at most one.
    #[must_use]
    pub const fn single(self) -> bool {
        matches!(self, Self::Text | Self::Classification)
    }

    /// Whether its text is the entity's own, and not a code or a heading kept elsewhere
    /// (item 16).
    #[must_use]
    pub const fn has_text(self) -> bool {
        matches!(self, Self::Text | Self::Classification | Self::Note)
    }
}

/// One value of a property, in the terms of the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyValue {
    /// The text of a property that has one.
    Text(String),
    /// A subclass, by its local name.
    Class(String),
    /// A language, by its code.
    Language(String),
    /// The main classification.
    Classification {
        /// The number.
        number: String,
        /// The code of its scheme.
        scheme: Option<String>,
    },
    /// A contributor.
    Contribution(NewContribution),
    /// A subject.
    Subject(NewSubject),
    /// A note.
    Note(NewNote),
    /// Another Work, for a relation between Works.
    Work(WorkId),
    /// Any other value: one of a statement.
    Statement(Value),
}

impl PropertyValue {
    /// The kind of field that holds it; `None` for a statement.
    #[must_use]
    pub const fn kind(&self) -> Option<ValueKind> {
        Some(match self {
            Self::Text(_) => ValueKind::Text,
            Self::Class(_) => ValueKind::Class,
            Self::Language(_) => ValueKind::Language,
            Self::Classification { .. } => ValueKind::Classification,
            Self::Contribution(_) => ValueKind::Contribution,
            Self::Subject(_) => ValueKind::Subject,
            Self::Note(_) => ValueKind::Note,
            Self::Work(_) => ValueKind::Work,
            Self::Statement(_) => return None,
        })
    }

    /// Whether both say the same, whatever else each carries: the place among the
    /// contributors, the links, the visibility of a note. A value chosen from Authorities is
    /// told by its authority.
    #[must_use]
    pub fn says(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Contribution(one), Self::Contribution(other)) => {
                let same_agent = match (one.authority, other.authority) {
                    (Some(one), Some(other)) => one == other,
                    _ => (one.kind, &one.heading) == (other.kind, &other.heading),
                };
                same_agent && one.role == other.role
            }
            (Self::Subject(one), Self::Subject(other)) => match (one.authority, other.authority) {
                (Some(one), Some(other)) => one == other,
                _ => {
                    (one.kind, &one.heading, &one.thesaurus, one.uncontrolled)
                        == (
                            other.kind,
                            &other.heading,
                            &other.thesaurus,
                            other.uncontrolled,
                        )
                }
            },
            (Self::Note(one), Self::Note(other)) => {
                (one.kind, &one.text) == (other.kind, &other.text)
            }
            _ => self == other,
        }
    }
}

/// The changes that write a value in one block, those of the record form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockChanges {
    /// Of a Work.
    Work(Vec<WorkChange>),
    /// Of an Instance.
    Instance(Vec<InstanceChange>),
}

fn contribution(image: &ContributionImage) -> PropertyValue {
    PropertyValue::Contribution(NewContribution {
        kind: image.agent.kind,
        heading: image.agent.heading.clone(),
        role: image.role.clone(),
        role_term: image.role_term.clone(),
        primary: image.primary,
        name_parts: image.agent.name_parts.clone(),
        identifiers: image.identifiers.clone(),
        authority: Some(image.agent.id),
    })
}

fn subject(image: &SubjectImage) -> PropertyValue {
    PropertyValue::Subject(NewSubject {
        kind: image.kind,
        heading: image.heading.clone(),
        thesaurus: image.thesaurus.clone(),
        uncontrolled: image.uncontrolled,
        subdivisions: image.subdivisions.clone(),
        name_parts: image.name_parts.clone(),
        identifiers: image.identifiers.clone(),
        authority: Some(image.id),
    })
}

fn text(value: Option<&String>) -> Vec<PropertyValue> {
    value
        .cloned()
        .map(PropertyValue::Text)
        .into_iter()
        .collect()
}

fn work_field(property: &str, work: &WorkImage) -> Vec<PropertyValue> {
    match property {
        TITLE => text(Some(&work.title)),
        "summary" => text(work.summary.as_ref()),
        "intendedAudience" => text(work.audience.as_ref()),
        "language" => work
            .languages
            .iter()
            .cloned()
            .map(PropertyValue::Language)
            .collect(),
        "classification" => work
            .classification
            .iter()
            .map(|number| PropertyValue::Classification {
                number: number.clone(),
                scheme: work.classification_scheme.clone(),
            })
            .collect(),
        "contribution" => work.contributions.iter().map(contribution).collect(),
        "subject" => work.subjects.iter().map(subject).collect(),
        name => work
            .relations
            .iter()
            .filter(|relation| relation.kind.bibframe_property() == name)
            .map(|relation| PropertyValue::Work(relation.work))
            .collect(),
    }
}

fn instance_field(property: &str, instance: &InstanceImage) -> Vec<PropertyValue> {
    match property {
        TITLE => text(Some(&instance.title)),
        "editionStatement" => text(instance.edition.as_ref()),
        "extent" => text(instance.extent.as_ref()),
        "seriesStatement" => text(instance.series.as_ref()),
        "provisionActivity.place" => text(instance.place.as_ref()),
        "provisionActivity.agent" => text(instance.publisher.as_ref()),
        "provisionActivity.date" => text(instance.date.as_ref()),
        "note" => instance
            .notes
            .iter()
            .cloned()
            .map(PropertyValue::Note)
            .collect(),
        _ => Vec::new(),
    }
}

/// The values `property` has in a block: that of its own field first, then its statements.
/// None in a block of another kind.
#[must_use]
pub fn values(property: BatchProperty, block: &EntityImage) -> Vec<PropertyValue> {
    let (mut values, description) = match block {
        EntityImage::Work(work) if property.entity == EntityKind::Work => {
            (work_field(property.property, work), &work.description)
        }
        EntityImage::Instance(instance) if property.entity == EntityKind::Instance => (
            instance_field(property.property, instance),
            &instance.description,
        ),
        _ => return Vec::new(),
    };
    if property.property == TYPE {
        values.extend(
            description
                .classes
                .iter()
                .cloned()
                .map(PropertyValue::Class),
        );
    }
    values.extend(
        description
            .statements
            .iter()
            .filter(|statement| statement.property == property.property)
            .map(|statement| PropertyValue::Statement(statement.value.clone())),
    );
    values
}

/// The statements among `values`.
#[must_use]
pub(super) fn statements(property: BatchProperty, values: &[PropertyValue]) -> Vec<Statement> {
    values
        .iter()
        .filter_map(|value| match value {
            PropertyValue::Statement(value) => Some(Statement {
                property: property.property.to_owned(),
                value: value.clone(),
            }),
            _ => None,
        })
        .collect()
}

/// The values of a field among `values`.
fn field_values(values: &[PropertyValue]) -> Vec<PropertyValue> {
    values
        .iter()
        .filter(|value| value.kind().is_some())
        .cloned()
        .collect()
}

/// Each value `read` finds in `values`.
fn each<T>(values: &[PropertyValue], read: impl Fn(&PropertyValue) -> Option<T>) -> Vec<T> {
    values.iter().filter_map(read).collect()
}

fn one_text(values: &[PropertyValue]) -> Option<String> {
    values.iter().find_map(|value| match value {
        PropertyValue::Text(text) => Some(text.clone()),
        _ => None,
    })
}

fn classes(values: &[PropertyValue]) -> Vec<ClassChoice> {
    each(values, |value| match value {
        PropertyValue::Class(class) => Some(ClassChoice {
            class: class.clone(),
        }),
        _ => None,
    })
}

/// The change that gives the field of a Work `values`; its other relations stay.
fn work_change(
    property: BatchProperty,
    work: &WorkImage,
    values: &[PropertyValue],
) -> Option<WorkChange> {
    Some(match property.property {
        TYPE => WorkChange::Classes(classes(values)),
        TITLE => WorkChange::Title(one_text(values)?),
        "summary" => WorkChange::Summary(one_text(values)),
        "intendedAudience" => WorkChange::Audience(one_text(values)),
        "language" => WorkChange::Languages(each(values, |value| match value {
            PropertyValue::Language(code) => Some(code.clone()),
            _ => None,
        })),
        "classification" => {
            let (number, scheme) = values
                .iter()
                .find_map(|value| match value {
                    PropertyValue::Classification { number, scheme } => {
                        Some((Some(number.clone()), scheme.clone()))
                    }
                    _ => None,
                })
                .unwrap_or_default();
            WorkChange::Classification { number, scheme }
        }
        "contribution" => WorkChange::Contributions(each(values, |value| match value {
            PropertyValue::Contribution(contribution) => Some(contribution.clone()),
            _ => None,
        })),
        "subject" => WorkChange::Subjects(each(values, |value| match value {
            PropertyValue::Subject(subject) => Some(subject.clone()),
            _ => None,
        })),
        name => {
            let kind = relation_named(name)?;
            let mut relations = work.relations.clone();
            relations.retain(|relation| relation.kind != kind);
            relations.extend(each(values, |value| match value {
                PropertyValue::Work(work) => Some(NewWorkRelation { kind, work: *work }),
                _ => None,
            }));
            WorkChange::Relations(relations)
        }
    })
}

/// The change that gives the field of an Instance `values`.
fn instance_change(property: BatchProperty, values: &[PropertyValue]) -> Option<InstanceChange> {
    Some(match property.property {
        TYPE => InstanceChange::Classes(classes(values)),
        TITLE => InstanceChange::Title(one_text(values)?),
        "editionStatement" => InstanceChange::Edition(one_text(values)),
        "extent" => InstanceChange::Extent(one_text(values)),
        "seriesStatement" => InstanceChange::Series(one_text(values)),
        "provisionActivity.place" => InstanceChange::Place(one_text(values)),
        "provisionActivity.agent" => InstanceChange::Publisher(one_text(values)),
        "provisionActivity.date" => InstanceChange::Date(one_text(values)),
        "note" => InstanceChange::Notes(each(values, |value| match value {
            PropertyValue::Note(note) => Some(note.clone()),
            _ => None,
        })),
        _ => return None,
    })
}

/// The changes that take `property` of `block` from `before`, its values now, to `after`:
/// its field, its statements, or both. `None` for a block of another kind.
#[must_use]
pub(super) fn writing(
    property: BatchProperty,
    block: &EntityImage,
    before: &[PropertyValue],
    after: &[PropertyValue],
) -> Option<BlockChanges> {
    let field = field_values(after);
    let field_changed = field != field_values(before);
    let described = statements(property, after);
    let described = (described != statements(property, before)).then_some(described);
    let name = property.property.to_owned();
    match block {
        EntityImage::Work(work) => {
            let mut changes = Vec::new();
            if field_changed {
                changes.extend(work_change(property, work, &field));
            }
            changes.extend(described.map(|statements| WorkChange::Statements {
                property: name,
                statements,
            }));
            Some(BlockChanges::Work(changes))
        }
        EntityImage::Instance(_) => {
            let mut changes = Vec::new();
            if field_changed {
                changes.extend(instance_change(property, &field));
            }
            changes.extend(described.map(|statements| InstanceChange::Statements {
                property: name,
                statements,
            }));
            Some(BlockChanges::Instance(changes))
        }
        EntityImage::Hub(_) | EntityImage::Item(_) => None,
    }
}
