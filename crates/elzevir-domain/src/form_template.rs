// SPDX-License-Identifier: GPL-3.0-or-later
//! What a record template chooses of the cataloging form
//! (docs/specs/catalog/record-templates.md, items 1 to 3): its fields, in sections, and
//! when it is used. A template is a lens over the form: nothing here changes what a
//! record keeps.

use std::collections::{BTreeSet, HashSet};

use elzevir_data::{bibframe, vocabulary};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

use crate::catalog::SubjectKind;
use crate::quality::PUBLICATION_PARTS;
use crate::statement::{Description, EntityKind, Value};
use crate::value_list::ValueListId;

/// The most sections a template has.
pub const MAX_SECTIONS: usize = 40;
/// The most kinds of record a template is for.
pub const MAX_USES: usize = 40;
/// The longest name of a template, a section or a field, in characters.
pub const MAX_NAME: usize = 80;
/// The longest description of a template, or help of a field, in characters.
pub const MAX_TEXT: usize = 500;

/// The structure of the catalogue, which no form edits as a field.
const STRUCTURE: &[(EntityKind, &str)] = &[
    (EntityKind::Work, "expressionOf"),
    (EntityKind::Work, "hasExpression"),
    (EntityKind::Work, "hasInstance"),
    (EntityKind::Instance, "instanceOf"),
    (EntityKind::Instance, "hasItem"),
    (EntityKind::Item, "itemOf"),
];

/// The field of the Work's and of the Instance's title, which every record has.
const TITLE: &str = "title";

/// The vocabulary of the content types.
pub const CONTENT_TYPES: &str = "contentTypes";
/// The vocabulary of the modes of issuance.
pub const ISSUANCE: &str = "issuance";

/// One field of the form: a property of the ontology, or one of the parts of the
/// publication that the form shows apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct FieldName {
    entity: EntityKind,
    property: &'static str,
}

/// The names given are no field of the form.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the form has no field {property} of {entity:?}")]
pub struct NoSuchField {
    /// The entity given.
    pub entity: EntityKind,
    /// The property given.
    pub property: String,
}

/// Read through [`FieldName::new`].
impl<'de> Deserialize<'de> for FieldName {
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

impl FieldName {
    /// The field `property` of `entity`.
    ///
    /// # Errors
    ///
    /// [`NoSuchField`] when the form of the entity has no such field.
    pub fn new(entity: EntityKind, property: &str) -> Result<Self, NoSuchField> {
        offered(entity)
            .into_iter()
            .find(|field| field.property == property)
            .ok_or_else(|| NoSuchField {
                entity,
                property: property.to_owned(),
            })
    }

    /// The entity it is of.
    #[must_use]
    pub const fn entity(self) -> EntityKind {
        self.entity
    }

    /// A local name of the ontology, or one of [`PUBLICATION_PARTS`].
    #[must_use]
    pub const fn property(self) -> &'static str {
        self.property
    }

    /// The property of the ontology it belongs to, without the part.
    #[must_use]
    pub fn ontology_property(self) -> &'static str {
        self.property
            .split_once('.')
            .map_or(self.property, |(property, _)| property)
    }

    /// Whether every template has it, required: a record cannot be without it.
    #[must_use]
    pub fn is_fixed(self) -> bool {
        self.property == TITLE && self.entity != EntityKind::Item
    }
}

/// Every field a template may have of `entity`, in the order of the ontology. None for a
/// Hub. The three parts of the publication come before the other provision activities.
#[must_use]
pub fn offered(entity: EntityKind) -> Vec<FieldName> {
    if entity == EntityKind::Hub {
        return Vec::new();
    }
    let mut fields = Vec::new();
    for property in bibframe::properties_of(entity.bibframe()) {
        if STRUCTURE.contains(&(entity, property.name)) {
            continue;
        }
        if entity == EntityKind::Instance && property.name == "provisionActivity" {
            fields.extend(PUBLICATION_PARTS.map(|property| FieldName { entity, property }));
        }
        fields.push(FieldName {
            entity,
            property: property.name,
        });
    }
    fields
}

/// How much a template asks for a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Demand {
    /// A person cannot create the record without it.
    Required,
    /// Marked when it is missing; never refuses.
    Recommended,
    /// Shown, and asks for nothing.
    #[default]
    Optional,
    /// Kept under "More fields" of its section.
    Folded,
}

impl Demand {
    /// Every demand, from the most to the least.
    pub const ALL: [Self; 4] = [
        Self::Required,
        Self::Recommended,
        Self::Optional,
        Self::Folded,
    ];

    /// Its stable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Recommended => "recommended",
            Self::Optional => "optional",
            Self::Folded => "folded",
        }
    }

    /// The demand of a code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|demand| demand.code() == code)
    }
}

/// What an empty field of a new record starts with (item 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartingValue {
    /// This text, or the option of a list with this value.
    Text(String),
    /// The current year.
    Year,
    /// Today's date.
    Today,
}

impl StartingValue {
    /// What the field shows on `today`.
    #[must_use]
    pub fn on(&self, today: jiff::civil::Date) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Year => today.year().to_string(),
            Self::Today => today.to_string(),
        }
    }
}

/// The kinds of authority a contribution may be of.
const AGENTS: &[SubjectKind] = &[
    SubjectKind::Person,
    SubjectKind::Organization,
    SubjectKind::Meeting,
    SubjectKind::Family,
];

/// Where the value of a field comes from, when the form takes less than BIBFRAME allows
/// (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueSource {
    /// The official list of the property alone, without a text or an address in its place.
    Official,
    /// A list of the library.
    List(ValueListId),
    /// Authorities of these kinds, for the contributions and the subjects of a Work.
    Authorities(Vec<SubjectKind>),
}

/// The kinds of authority `field` may be limited to; none for a field that names no
/// authority.
#[must_use]
pub fn authority_kinds(field: FieldName) -> &'static [SubjectKind] {
    match (field.entity(), field.property()) {
        (EntityKind::Work, "contribution") => AGENTS,
        (EntityKind::Work, "subject") => SubjectKind::ALL,
        _ => &[],
    }
}

/// A field as a template shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateField {
    /// Which field.
    pub field: FieldName,
    /// How much it is asked for.
    pub demand: Demand,
    /// Whether the form takes one value only.
    pub single: bool,
    /// The library's own name for it; the official one without it.
    pub label: Option<String>,
    /// A short text under the field.
    pub help: Option<String>,
    /// What it starts with in a new record.
    #[serde(default)]
    pub starting: Option<StartingValue>,
    /// Where its value comes from; all that BIBFRAME allows without it.
    #[serde(default)]
    pub source: Option<ValueSource>,
}

impl TemplateField {
    /// `field`, optional, with nothing of the library's.
    #[must_use]
    pub fn new(field: FieldName) -> Self {
        Self {
            field,
            demand: if field.is_fixed() {
                Demand::Required
            } else {
                Demand::Optional
            },
            single: false,
            label: None,
            help: None,
            starting: None,
            source: None,
        }
    }
}

/// A section of the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSection {
    /// Its name.
    pub name: String,
    /// Whether it starts folded.
    pub folded: bool,
    /// Its fields, in order.
    pub fields: Vec<TemplateField>,
}

/// A kind of record a template is for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TemplateUse {
    /// Works of a class of the ontology, such as `Serial`.
    Class(String),
    /// Works of a content type of the official list, such as `txt`.
    Content(String),
    /// Instances of a mode of issuance of the official list, such as `serl`.
    Issuance(String),
}

impl TemplateUse {
    /// Whether the ontology or the official list has it.
    #[must_use]
    pub fn is_known(&self) -> bool {
        match self {
            Self::Class(name) => bibframe::subclasses(EntityKind::Work.bibframe().class_name())
                .any(|class| class.name == name),
            Self::Content(code) => in_list(CONTENT_TYPES, code),
            Self::Issuance(code) => in_list(ISSUANCE, code),
        }
    }
}

fn in_list(scheme: &str, code: &str) -> bool {
    vocabulary::scheme(scheme).is_some_and(|list| list.concept(code).is_some())
}

/// The kinds one record is of, which say the template its form opens with
/// (docs/specs/catalog/record-templates.md, item 1a).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecordKinds(BTreeSet<TemplateUse>);

impl RecordKinds {
    /// Those of a Work and its Instance: the classes, the content types and the modes of
    /// issuance.
    #[must_use]
    pub fn of(work: &Description, instance: &Description) -> Self {
        let coded = |description: &Description, property: &str, list: &str| -> Vec<String> {
            let code = |value: &Value| match value {
                Value::Concept { scheme, code } if scheme == list => Some(code.clone()),
                _ => None,
            };
            let statements = description.statements.iter();
            statements
                .filter(|statement| statement.property == property)
                .filter_map(|statement| code(&statement.value))
                .collect()
        };
        let classes = work.classes.iter().cloned().map(TemplateUse::Class);
        let contents = coded(work, "content", CONTENT_TYPES);
        let issuances = coded(instance, "issuance", ISSUANCE);
        Self(
            classes
                .chain(contents.into_iter().map(TemplateUse::Content))
                .chain(issuances.into_iter().map(TemplateUse::Issuance))
                .collect(),
        )
    }
}

/// What a library writes of a template.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FormTemplate {
    /// Its name, unlike any other template's.
    pub name: String,
    /// What it is for, in the library's words.
    pub description: String,
    /// The records it opens for; none for a template that somebody picks by hand.
    pub uses: Vec<TemplateUse>,
    /// The sections of the form, in order.
    pub sections: Vec<TemplateSection>,
}

/// Why a template cannot be kept as written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateProblem {
    /// It has no name.
    #[error("the template has no name")]
    Unnamed,
    /// A section has no name. Counted from 1.
    #[error("section {0} has no name")]
    UnnamedSection(usize),
    /// A name or a text is longer than the limit.
    #[error("a text has more than {limit} characters: {text}")]
    TooLong {
        /// How the text starts.
        text: String,
        /// The most characters it may have.
        limit: usize,
    },
    /// Two sections have one name.
    #[error("two sections are called {0}")]
    SectionTwice(String),
    /// A field is in it twice.
    #[error("{0:?} is in the template twice")]
    FieldTwice(FieldName),
    /// A title is missing, or is not required.
    #[error("{0:?} must be in the template, required")]
    TitleMissing(FieldName),
    /// It has more sections or uses than the limit.
    #[error("the template has more than {0} sections or uses")]
    TooMany(usize),
    /// A field takes authorities of a kind it does not name.
    #[error("{0:?} does not take these authorities")]
    WrongAuthorities(FieldName),
    /// It is for a kind of record that the ontology or the official list does not have.
    #[error("no record is {0:?}")]
    UnknownUse(TemplateUse),
}

impl FormTemplate {
    /// Every field of it, in order.
    pub fn fields(&self) -> impl Iterator<Item = &TemplateField> {
        self.sections.iter().flat_map(|section| &section.fields)
    }

    /// By how many of the three kinds it is for `record`: none when it is for other records.
    #[must_use]
    pub fn fits(&self, record: &RecordKinds) -> usize {
        let axes: HashSet<_> = self
            .uses
            .iter()
            .filter(|kind| record.0.contains(kind))
            .map(std::mem::discriminant)
            .collect();
        axes.len()
    }

    /// The template as it is kept: texts without spaces around, an empty one of a field as
    /// none, and each use once.
    ///
    /// # Errors
    ///
    /// The first [`TemplateProblem`] in it.
    pub fn checked(mut self) -> Result<Self, TemplateProblem> {
        self.name = short(&self.name, MAX_NAME)?;
        self.description = short(&self.description, MAX_TEXT)?;
        if self.name.is_empty() {
            return Err(TemplateProblem::Unnamed);
        }
        if self.sections.len() > MAX_SECTIONS {
            return Err(TemplateProblem::TooMany(MAX_SECTIONS));
        }
        self.check_uses()?;
        let mut names = BTreeSet::new();
        let mut fields = BTreeSet::new();
        for (section, number) in self.sections.iter_mut().zip(1..) {
            section.name = short(&section.name, MAX_NAME)?;
            if section.name.is_empty() {
                return Err(TemplateProblem::UnnamedSection(number));
            }
            if !names.insert(section.name.to_lowercase()) {
                return Err(TemplateProblem::SectionTwice(section.name.clone()));
            }
            for field in &mut section.fields {
                field.label = own(field.label.as_deref(), MAX_NAME)?;
                field.help = own(field.help.as_deref(), MAX_TEXT)?;
                if let Some(StartingValue::Text(text)) = &field.starting {
                    field.starting = own(Some(text), MAX_TEXT)?.map(StartingValue::Text);
                }
                field.source = match field.source.take() {
                    Some(ValueSource::Authorities(kinds)) => authorities(field.field, kinds)?,
                    source => source,
                };
                if !fields.insert(field.field) {
                    return Err(TemplateProblem::FieldTwice(field.field));
                }
            }
        }
        for entity in EntityKind::ALL {
            for title in offered(entity).into_iter().filter(|name| name.is_fixed()) {
                let kept = self
                    .fields()
                    .any(|field| field.field == title && field.demand == Demand::Required);
                if !kept {
                    return Err(TemplateProblem::TitleMissing(title));
                }
            }
        }
        Ok(self)
    }

    fn check_uses(&mut self) -> Result<(), TemplateProblem> {
        self.uses.sort();
        self.uses.dedup();
        if self.uses.len() > MAX_USES {
            return Err(TemplateProblem::TooMany(MAX_USES));
        }
        match self.uses.iter().find(|kind| !kind.is_known()) {
            Some(unknown) => Err(TemplateProblem::UnknownUse(unknown.clone())),
            None => Ok(()),
        }
    }
}

/// `text` without the spaces around it, when it has at most `limit` characters.
fn short(text: &str, limit: usize) -> Result<String, TemplateProblem> {
    let text = text.trim();
    if text.chars().count() > limit {
        return Err(TemplateProblem::TooLong {
            text: text.chars().take(40).collect(),
            limit,
        });
    }
    Ok(text.to_owned())
}

/// The source that limits `field` to `kinds`, each once; none when they are every kind it
/// takes, or none was chosen.
fn authorities(
    field: FieldName,
    mut kinds: Vec<SubjectKind>,
) -> Result<Option<ValueSource>, TemplateProblem> {
    let allowed = authority_kinds(field);
    if kinds.iter().any(|kind| !allowed.contains(kind)) {
        return Err(TemplateProblem::WrongAuthorities(field));
    }
    kinds.sort_by_key(|kind| kind.code());
    kinds.dedup();
    let limits = !kinds.is_empty() && kinds.len() < allowed.len();
    Ok(limits.then_some(ValueSource::Authorities(kinds)))
}

/// The library's own text of a field; none when it is empty.
fn own(text: Option<&str>, limit: usize) -> Result<Option<String>, TemplateProblem> {
    let text = short(text.unwrap_or_default(), limit)?;
    Ok((!text.is_empty()).then_some(text))
}

#[cfg(test)]
#[path = "form_template_tests.rs"]
mod tests;
