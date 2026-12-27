// SPDX-License-Identifier: GPL-3.0-or-later
//! What a batch does to each record (docs/specs/catalog/record-batches.md, items 9 to 18):
//! the change asked for, checked once, and the decision for one block, which the preview and
//! the writer share.

use elzevir_domain::statement::{
    self, Description, EntityKind, EntityRef, Resource, Statement, StatementRefusal, Value,
};
use serde::{Deserialize, Serialize};

use super::property::{BatchProperty, BlockChanges, PropertyValue, statements, values, writing};
use crate::catalog::{InstanceChange, WorkChange};
use crate::editing::{is_language_code, validate_work_changes};
use crate::entity_image::EntityImage;

/// Longest text to look for or to put in its place, in characters (section 6).
pub const MAX_TEXT: usize = 1_000;

/// What a batch does with the values of its property (items 10 to 14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// The record gets this value too.
    Add(PropertyValue),
    /// The record loses this value.
    Remove(PropertyValue),
    /// The record has the second where it had the first.
    Swap {
        /// The value that goes.
        from: PropertyValue,
        /// The one that takes its place.
        to: PropertyValue,
    },
    /// The record has these values and no other; none clears the property.
    Set(Vec<PropertyValue>),
    /// Every text of the property says one thing where it said another.
    ReplaceText {
        /// What it said.
        find: String,
        /// What it says instead; empty takes it out.
        with: String,
        /// Only where it is the whole text.
        whole: bool,
    },
}

/// What a batch changes in every record (item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordChange {
    /// One property.
    Property {
        /// Which.
        property: BatchProperty,
        /// What becomes of it.
        action: Box<Action>,
    },
    /// Whether the public sees the Instances (item 9).
    ShownToPublic(bool),
}

/// Why a change is refused before the batch opens (item 17).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeRefusal {
    /// The value is empty, or there is no text to look for.
    #[error("nothing was filled in")]
    Empty,
    /// Both sides say the same.
    #[error("the change changes nothing")]
    NoChange,
    /// The property takes another kind of value.
    #[error("the property does not take this kind of value")]
    WrongValue,
    /// A property of one value was given more.
    #[error("the property has one value")]
    OneValue,
    /// The title takes only the replacing of text (item 15).
    #[error("only the text of a title changes")]
    TitleText,
    /// Its text is a code, or a heading kept in Authorities (item 16).
    #[error("the text of this property is not replaced")]
    NoText,
    /// The text to look for, or the new one, is too long.
    #[error("the text is longer than {MAX_TEXT} characters")]
    TooLong,
    /// The record form refuses the value; the key of its message.
    #[error("the value is refused: {0}")]
    Field(&'static str),
    /// The description refuses the value.
    #[error(transparent)]
    Statement(#[from] StatementRefusal),
}

/// Why a record is left as it is, though the change would change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    /// Someone changed it after it was read (item 19).
    ChangedMeanwhile,
    /// It is no longer in the catalog (item 20).
    Gone,
    /// The property has one value, and the record has another one (item 10).
    HasAnother,
    /// It would be left without a title (item 15).
    NoTitle,
    /// The result breaks a rule of the description (item 17).
    DoesNotFit,
    /// The Work would be related to itself.
    Itself,
    /// The value would create an authority, where the library has who catalogs choose one
    /// the catalog has (docs/specs/catalog/quality-rules.md, item 37).
    HeadingNotInCatalog,
    /// It went back at the undoing, but something it named is no longer there (item 36).
    Partly,
}

impl Obstacle {
    /// Every one.
    pub const ALL: [Self; 8] = [
        Self::ChangedMeanwhile,
        Self::Gone,
        Self::HasAnother,
        Self::NoTitle,
        Self::DoesNotFit,
        Self::Itself,
        Self::HeadingNotInCatalog,
        Self::Partly,
    ];

    /// Its name where it is kept.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ChangedMeanwhile => "changed_meanwhile",
            Self::Gone => "gone",
            Self::HasAnother => "has_another",
            Self::NoTitle => "no_title",
            Self::DoesNotFit => "does_not_fit",
            Self::Itself => "itself",
            Self::HeadingNotInCatalog => "heading_not_in_catalog",
            Self::Partly => "partly",
        }
    }
}

/// What a batch does with one record (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// It changes.
    Changes(BlockChanges),
    /// It already is as the change would leave it.
    AlreadyRight,
    /// It is left as it is.
    LeftOut(Obstacle),
}

impl RecordChange {
    /// The entity it changes.
    #[must_use]
    pub const fn entity(&self) -> EntityKind {
        match self {
            Self::Property { property, .. } => property.entity(),
            Self::ShownToPublic(_) => EntityKind::Instance,
        }
    }

    /// The property it changes, when it is one.
    #[must_use]
    pub const fn property(&self) -> Option<BatchProperty> {
        match self {
            Self::Property { property, .. } => Some(*property),
            Self::ShownToPublic(_) => None,
        }
    }

    /// The Works and Instances it would write as a value, by number (item 45).
    #[must_use]
    pub fn records_named(&self) -> Vec<EntityRef> {
        let Self::Property { action, .. } = self else {
            return Vec::new();
        };
        let written = match &**action {
            Action::Add(value) | Action::Swap { to: value, .. } => std::slice::from_ref(value),
            Action::Set(values) => values,
            Action::Remove(_) | Action::ReplaceText { .. } => &[],
        };
        written
            .iter()
            .filter_map(|value| match value {
                PropertyValue::Work(work) => Some(EntityRef {
                    entity: EntityKind::Work,
                    id: work.0,
                }),
                PropertyValue::Statement(Value::Entity(named)) => {
                    matches!(named.entity, EntityKind::Work | EntityKind::Instance)
                        .then_some(*named)
                }
                _ => None,
            })
            .collect()
    }

    /// The change with its values as the record form would store them (item 17).
    ///
    /// # Errors
    ///
    /// [`ChangeRefusal`].
    pub fn checked(self) -> Result<Self, ChangeRefusal> {
        match self {
            Self::Property { property, action } => Ok(Self::Property {
                property,
                action: Box::new(checked_action(property, *action)?),
            }),
            shown @ Self::ShownToPublic(_) => Ok(shown),
        }
    }

    /// What the change does with `block`, a Work or an Instance as [`Self::entity`] says.
    #[must_use]
    pub fn decide(&self, block: &EntityImage) -> Decision {
        match self {
            Self::Property { property, action } => decide(*property, action, block),
            Self::ShownToPublic(shown) => match block {
                EntityImage::Instance(instance) if instance.opac_hidden == *shown => {
                    Decision::Changes(BlockChanges::Instance(vec![InstanceChange::OpacHidden(
                        !shown,
                    )]))
                }
                _ => Decision::AlreadyRight,
            },
        }
    }

    /// What the property says of `block` once changed, for a block the change changes;
    /// `None` when it leaves the block out or is of no property.
    #[must_use]
    pub fn values_after(&self, block: &EntityImage) -> Option<Vec<PropertyValue>> {
        match self {
            Self::Property { property, action } => {
                acted(*property, action, &values(*property, block)).ok()
            }
            Self::ShownToPublic(_) => None,
        }
    }
}

fn checked_action(property: BatchProperty, action: Action) -> Result<Action, ChangeRefusal> {
    if let Action::ReplaceText { find, with, whole } = action {
        if property.field().is_some_and(|kind| !kind.has_text()) {
            return Err(ChangeRefusal::NoText);
        }
        if find.trim().is_empty() {
            return Err(ChangeRefusal::Empty);
        }
        if find == with {
            return Err(ChangeRefusal::NoChange);
        }
        if [&find, &with]
            .into_iter()
            .any(|text| text.chars().count() > MAX_TEXT)
        {
            return Err(ChangeRefusal::TooLong);
        }
        return Ok(Action::ReplaceText { find, with, whole });
    }
    if property.is_title() {
        return Err(ChangeRefusal::TitleText);
    }
    let value = |value| checked_value(property, value);
    Ok(match action {
        Action::Add(added) => Action::Add(value(added)?),
        Action::Remove(removed) => Action::Remove(value(removed)?),
        Action::Swap { from, to } => {
            let (from, to) = (value(from)?, value(to)?);
            if from.says(&to) {
                return Err(ChangeRefusal::NoChange);
            }
            Action::Swap { from, to }
        }
        Action::Set(set) => {
            let mut checked: Vec<PropertyValue> = Vec::with_capacity(set.len());
            for given in set {
                let given = value(given)?;
                if !checked.iter().any(|value| value.says(&given)) {
                    checked.push(given);
                }
            }
            let single = property.field().is_some_and(super::ValueKind::single);
            if single && checked.iter().filter(|v| v.kind().is_some()).count() > 1 {
                return Err(ChangeRefusal::OneValue);
            }
            Action::Set(checked)
        }
        text @ Action::ReplaceText { .. } => text,
    })
}

/// `text` without the spaces around it, when something is left.
fn filled(text: &str) -> Result<String, ChangeRefusal> {
    let text = text.trim();
    if text.is_empty() {
        Err(ChangeRefusal::Empty)
    } else {
        Ok(text.to_owned())
    }
}

/// `value` as the record form stores it.
fn checked_value(
    property: BatchProperty,
    value: PropertyValue,
) -> Result<PropertyValue, ChangeRefusal> {
    if value.kind().is_some() && value.kind() != property.field() {
        return Err(ChangeRefusal::WrongValue);
    }
    Ok(match value {
        PropertyValue::Text(text) => PropertyValue::Text(filled(&text)?),
        PropertyValue::Class(class) => {
            let class = filled(&class)?;
            statement::check_description(
                property.entity(),
                &Description {
                    classes: vec![class.clone()],
                    statements: Vec::new(),
                },
            )?;
            PropertyValue::Class(class)
        }
        PropertyValue::Language(code) => {
            let code = filled(&code)?;
            if !is_language_code(&code) {
                return Err(ChangeRefusal::Field("edit-error-language-code"));
            }
            PropertyValue::Language(code)
        }
        PropertyValue::Classification { number, scheme } => PropertyValue::Classification {
            number: filled(&number)?,
            scheme: scheme.and_then(|scheme| filled(&scheme).ok()),
        },
        PropertyValue::Note(mut note) => {
            note.text = filled(&note.text)?;
            PropertyValue::Note(note)
        }
        PropertyValue::Contribution(contribution) => {
            match validated(WorkChange::Contributions(vec![contribution]))? {
                WorkChange::Contributions(mut one) => one.pop().map(PropertyValue::Contribution),
                _ => None,
            }
            .ok_or(ChangeRefusal::Empty)?
        }
        PropertyValue::Subject(subject) => match validated(WorkChange::Subjects(vec![subject]))? {
            WorkChange::Subjects(mut one) => one.pop().map(PropertyValue::Subject),
            _ => None,
        }
        .ok_or(ChangeRefusal::Empty)?,
        PropertyValue::Work(work) => PropertyValue::Work(work),
        PropertyValue::Statement(value) => {
            let value = PropertyValue::Statement(value);
            statement::check(
                property.entity(),
                &statements(property, std::slice::from_ref(&value)),
            )?;
            value
        }
    })
}

/// `change` after the validation of the record form.
fn validated(change: WorkChange) -> Result<WorkChange, ChangeRefusal> {
    let mut changes = [change];
    validate_work_changes(&mut changes).map_err(|errors| {
        errors.first().map_or(ChangeRefusal::WrongValue, |error| {
            ChangeRefusal::Field(error.message_key)
        })
    })?;
    let [change] = changes;
    Ok(change)
}

fn decide(property: BatchProperty, action: &Action, block: &EntityImage) -> Decision {
    let before = values(property, block);
    let after = match acted(property, action, &before) {
        Ok(after) => after,
        Err(obstacle) => return Decision::LeftOut(obstacle),
    };
    if after == before {
        return Decision::AlreadyRight;
    }
    if let EntityImage::Work(work) = block
        && after.contains(&PropertyValue::Work(work.id))
    {
        return Decision::LeftOut(Obstacle::Itself);
    }
    if !fits(property, block, &after) {
        return Decision::LeftOut(Obstacle::DoesNotFit);
    }
    writing(property, block, &before, &after).map_or(Decision::AlreadyRight, Decision::Changes)
}

/// Whether the whole description still passes with `after` as the values of `property`.
fn fits(property: BatchProperty, block: &EntityImage, after: &[PropertyValue]) -> bool {
    let description = match block {
        EntityImage::Work(work) => &work.description,
        EntityImage::Instance(instance) => &instance.description,
        EntityImage::Hub(_) | EntityImage::Item(_) => return false,
    };
    let mut classes = description.classes.clone();
    if property.field() == Some(super::ValueKind::Class) {
        classes = after
            .iter()
            .filter_map(|value| match value {
                PropertyValue::Class(class) => Some(class.clone()),
                _ => None,
            })
            .collect();
    }
    let mut others: Vec<Statement> = description
        .statements
        .iter()
        .filter(|statement| statement.property != property.name())
        .cloned()
        .collect();
    others.extend(statements(property, after));
    let whole = Description {
        classes,
        statements: others,
    };
    statement::check_description(property.entity(), &whole).is_ok()
}

/// The values after `action`; the same ones when it has nothing to change.
fn acted(
    property: BatchProperty,
    action: &Action,
    before: &[PropertyValue],
) -> Result<Vec<PropertyValue>, Obstacle> {
    let mut after = before.to_vec();
    match action {
        Action::Add(value) => {
            if before.iter().any(|present| present.says(value)) {
                return Ok(after);
            }
            let single = value.kind().is_some_and(super::ValueKind::single);
            if single && before.iter().any(|present| present.kind() == value.kind()) {
                return Err(Obstacle::HasAnother);
            }
            after.push(joining(value, before));
        }
        Action::Remove(value) => after.retain(|present| !present.says(value)),
        Action::Swap { from, to } => {
            if !before.iter().any(|present| present.says(from)) {
                return Ok(after);
            }
            let mut there = before.iter().any(|present| present.says(to));
            after = Vec::with_capacity(before.len());
            for present in before {
                if !present.says(from) {
                    after.push(present.clone());
                } else if !there {
                    after.push(in_place_of(to, present));
                    there = true;
                }
            }
        }
        Action::Set(set) => {
            let same = set.len() == before.len()
                && set
                    .iter()
                    .zip(before)
                    .all(|(value, present)| present.says(value));
            if !same {
                after.clone_from(set);
            }
        }
        Action::ReplaceText { find, with, whole } => {
            let replacing = Replacing {
                find,
                with,
                whole: *whole,
            };
            after = before
                .iter()
                .filter_map(|value| replacing.value(value))
                .collect();
        }
    }
    let titled = |values: &[PropertyValue]| {
        values
            .iter()
            .any(|value| matches!(value, PropertyValue::Text(_)))
    };
    if property.is_title() && !titled(&after) {
        return Err(Obstacle::NoTitle);
    }
    Ok(after)
}

/// `value` as it joins `present`: a contributor is the main entry only when no other is.
fn joining(value: &PropertyValue, present: &[PropertyValue]) -> PropertyValue {
    let mut value = value.clone();
    if let PropertyValue::Contribution(contribution) = &mut value {
        contribution.primary = contribution.primary
            && !present
                .iter()
                .any(|value| matches!(value, PropertyValue::Contribution(other) if other.primary));
    }
    value
}

/// `to` in the place of `from`: it keeps being the main entry, or the visibility.
fn in_place_of(to: &PropertyValue, from: &PropertyValue) -> PropertyValue {
    let mut to = to.clone();
    match (&mut to, from) {
        (PropertyValue::Contribution(to), PropertyValue::Contribution(from)) => {
            to.primary = from.primary;
        }
        (PropertyValue::Note(to), PropertyValue::Note(from)) => {
            to.visibility = to.visibility.or(from.visibility);
        }
        _ => {}
    }
    to
}

/// The replacing of one text by another (item 14).
#[derive(Clone, Copy)]
struct Replacing<'a> {
    find: &'a str,
    with: &'a str,
    whole: bool,
}

impl Replacing<'_> {
    /// `text` after it; `None` when nothing is left. A text without what is looked for stays
    /// as it was written.
    fn text(self, text: &str) -> Option<String> {
        let found = if self.whole {
            text == self.find
        } else {
            text.contains(self.find)
        };
        if !found {
            return Some(text.to_owned());
        }
        let replaced = if self.whole {
            self.with.to_owned()
        } else {
            text.replace(self.find, self.with)
        };
        filled(&replaced).ok()
    }

    /// A value of a property after it; `None` when nothing is left of the value.
    fn value(self, value: &PropertyValue) -> Option<PropertyValue> {
        Some(match value {
            PropertyValue::Text(text) => PropertyValue::Text(self.text(text)?),
            PropertyValue::Classification { number, scheme } => PropertyValue::Classification {
                number: self.text(number)?,
                scheme: scheme.clone(),
            },
            PropertyValue::Note(note) => {
                let mut note = note.clone();
                note.text = self.text(&note.text)?;
                PropertyValue::Note(note)
            }
            PropertyValue::Statement(value) => PropertyValue::Statement(self.described(value)?),
            PropertyValue::Class(_)
            | PropertyValue::Language(_)
            | PropertyValue::Contribution(_)
            | PropertyValue::Subject(_)
            | PropertyValue::Work(_) => value.clone(),
        })
    }

    /// The value of a statement after it, and what is described inside it.
    fn described(self, value: &Value) -> Option<Value> {
        Some(match value {
            Value::Literal { text, language } => Value::Literal {
                text: self.text(text)?,
                language: language.clone(),
            },
            Value::Iri(iri) => Value::Iri(self.text(iri)?),
            Value::Resource(resource) => {
                let replaced = Resource {
                    class: resource.class.clone(),
                    label: resource.label.as_deref().and_then(|label| self.text(label)),
                    statements: resource
                        .statements
                        .iter()
                        .filter_map(|statement| {
                            Some(Statement {
                                property: statement.property.clone(),
                                value: self.described(&statement.value)?,
                            })
                        })
                        .collect(),
                };
                // Emptied by the change, and not empty before it.
                if replaced != *resource
                    && replaced.label.is_none()
                    && replaced.statements.is_empty()
                {
                    return None;
                }
                Value::Resource(replaced)
            }
            Value::Concept { .. } | Value::Entity(_) => value.clone(),
        })
    }
}
