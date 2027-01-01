// SPDX-License-Identifier: GPL-3.0-or-later
//! What the empty fields of a new record start with
//! (docs/specs/catalog/record-templates.md, items 18 to 18b).

use elzevir_app::form_templates::KeptList;
use elzevir_data::bibframe::Entity;
use elzevir_domain::form_template::{
    FieldName, FormTemplate, StartingValue, TemplateField, ValueSource,
};
use elzevir_domain::statement::EntityKind;
use elzevir_web_templates::{
    ColumnKind, FormCell, FormField, FormInput, FormOption, FormSection, I18n,
};
use jiff::civil::Date;

use super::lens::is_of;
use super::sources;
use crate::form_sections::{described_sections, instance_sections, work_sections};
use crate::new_record::blank;

/// What a value of a new record that the library chose says of itself.
const DEFAULT: &str = "edit-default";

/// How a field may start.
pub(super) enum Start {
    /// With any text.
    Text,
    /// With one of a list.
    List(Vec<FormOption>),
}

/// The fields of an empty new record.
pub(super) struct Blank {
    work: Vec<FormSection>,
    instance: Vec<FormSection>,
    item: Vec<FormSection>,
}

impl Blank {
    pub(super) fn new(t: &I18n) -> Self {
        let record = blank();
        Self {
            work: work_sections(t, &record),
            instance: instance_sections(t, &record),
            item: described_sections(t, Entity::Item, &[]),
        }
    }

    /// The field of the form that `named` brings first; none for what the item grid keeps
    /// of a copy.
    pub(super) fn field(&self, named: FieldName) -> Option<&FormField> {
        let sections = match named.entity() {
            EntityKind::Work => &self.work,
            EntityKind::Instance => &self.instance,
            EntityKind::Item => &self.item,
            EntityKind::Hub => return None,
        };
        let mut fields = sections.iter().flat_map(|section| &section.fields);
        fields.find(|field| is_of(named.entity(), field, named))
    }

    /// Whether `named` may have several values on the form.
    pub(super) fn repeats(&self, named: FieldName) -> bool {
        let sections = match named.entity() {
            EntityKind::Work => &self.work,
            EntityKind::Instance => &self.instance,
            EntityKind::Item => &self.item,
            EntityKind::Hub => return false,
        };
        let mut fields = sections.iter().flat_map(|section| &section.fields);
        // The numbers of a copy are in the columns of the grid too, each with its own.
        let numbers = named.entity() == EntityKind::Item && named.property() == "identifiedBy";
        !named.is_fixed()
            && !numbers
            && fields.any(|field| is_of(named.entity(), field, named) && sources::repeats(field))
    }

    /// How `named` may start; none for a field that cannot (item 18b), nor for a copy,
    /// which the grid starts (item 32).
    pub(super) fn start(&self, named: FieldName) -> Option<Start> {
        if named.is_fixed() || named.entity() == EntityKind::Item {
            return None;
        }
        start_of(&self.field(named)?.input)
    }

    /// The same for a field of a template, whose text may come from one of `lists`.
    pub(super) fn start_in(&self, kept: &TemplateField, lists: &[KeptList]) -> Option<Start> {
        let start = self.start(kept.field)?;
        let Some(ValueSource::List(id)) = kept.source else {
            return Some(start);
        };
        let list = sources::list(lists, id)?;
        let options = list.values.iter().map(|value| FormOption {
            value: value.clone(),
            label: value.clone(),
            icon: None,
        });
        Some(Start::List(options.collect()))
    }
}

fn start_of(input: &FormInput) -> Option<Start> {
    let list = |options: &[FormOption]| {
        let real = options.iter().filter(|option| !option.value.is_empty());
        Start::List(real.cloned().collect())
    };
    Some(match input {
        FormInput::Text { .. } | FormInput::LongText { .. } | FormInput::Texts { .. } => {
            Start::Text
        }
        FormInput::Select { options, .. } | FormInput::Values { options, .. } => list(options),
        FormInput::Rows { blank, .. } => match &blank.get(starting_cell(blank)?)?.column.kind {
            ColumnKind::Select(options) => list(options),
            _ => Start::Text,
        },
        FormInput::Check { .. } | FormInput::Group { .. } => return None,
    })
}

/// The cell of a row that one value fills: the choice of a list, or the text of a row that
/// needs no kind. A row of several parts, such as an author, has none.
fn starting_cell(blank: &[FormCell]) -> Option<usize> {
    let named = |name: &str| blank.iter().position(|cell| cell.column.name == name);
    // Only the rows of a property of the ontology keep what they do not show.
    named("kept")?;
    named("concept").or_else(|| {
        if named("class").is_some() {
            return None;
        }
        named("text")
    })
}

/// Puts `value` in `field`, and says whether it could: a value that left the list it was
/// chosen from does not.
fn put(field: &mut FormField, value: &str) -> bool {
    let offered = |options: &[FormOption]| options.iter().any(|option| option.value == value);
    match &mut field.input {
        FormInput::Text { value: kept, .. } | FormInput::LongText { value: kept } => {
            value.clone_into(kept);
        }
        FormInput::Select {
            value: kept,
            options,
        } if offered(options) => value.clone_into(kept),
        FormInput::Values { values, options } if offered(options) => {
            *values = vec![value.to_owned()];
        }
        FormInput::Texts { values, .. } => *values = vec![value.to_owned()],
        FormInput::Rows { rows, blank } => {
            let mut row = blank.clone();
            let Some(cell) = starting_cell(blank).and_then(|at| row.get_mut(at)) else {
                return false;
            };
            if matches!(&cell.column.kind, ColumnKind::Select(options) if !offered(options)) {
                return false;
            }
            value.clone_into(&mut cell.value);
            *rows = vec![row];
        }
        _ => return false,
    }
    true
}

/// Gives the fields of `entity` the starting values of `template`, where the record has
/// nothing of its own: an empty field, one the sets of the library filled, or what every
/// blank form has (item 18a).
pub(super) fn fill(
    t: &I18n,
    entity: EntityKind,
    sections: &mut [FormSection],
    template: &FormTemplate,
    today: Date,
) {
    let mut starting = template
        .fields()
        .filter(|kept| kept.field.entity() == entity)
        .filter_map(|kept| Some((kept.field, kept.starting.as_ref()?)))
        .peekable();
    if starting.peek().is_none() {
        return;
    }
    let blank = Blank::new(t);
    for (named, value) in starting {
        let mut fields = sections.iter_mut().flat_map(|section| &mut section.fields);
        let Some(field) = fields.find(|field| is_of(entity, field, named)) else {
            continue;
        };
        let own = field.input.filled()
            && field.inherited != Some(DEFAULT)
            && (field.inherited.is_some()
                || blank.field(named).map(|blank| &blank.input) != Some(&field.input));
        if !own && put(field, &value.on(today)) {
            field.inherited = Some(DEFAULT);
            field.asked.started = true;
        }
    }
}

/// The first field of `template` whose starting value it cannot have.
pub(super) fn refused(t: &I18n, template: &FormTemplate, lists: &[KeptList]) -> Option<FieldName> {
    let blank = Blank::new(t);
    let refuses =
        |kept: &TemplateField, value: &StartingValue| match (blank.start_in(kept, lists), value) {
            (Some(Start::Text), _) => false,
            (Some(Start::List(options)), StartingValue::Text(text)) => {
                !options.iter().any(|option| option.value == *text)
            }
            _ => true,
        };
    let mut fields = template.fields();
    fields.find_map(|kept| {
        let value = kept.starting.as_ref()?;
        refuses(kept, value).then_some(kept.field)
    })
}

#[cfg(test)]
#[path = "starting_tests.rs"]
mod tests;
