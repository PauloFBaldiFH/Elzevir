// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the value of a field comes from, on the form of a record
//! (docs/specs/catalog/record-templates.md, items 21 to 26).

use elzevir_app::form_templates::KeptList;
use elzevir_domain::catalog::SubjectKind;
use elzevir_domain::form_template::{FieldName, FormTemplate, ValueSource, authority_kinds};
use elzevir_domain::statement::EntityKind;
use elzevir_domain::value_list::{ValueList, ValueListId};
use elzevir_web_templates::{
    ColumnKind, FormCell, FormField, FormInput, FormOption, FormSection, I18n,
};

use super::lens::is_of;
use super::starting::Blank;
use crate::record_form::subject_names;

/// What a template may choose of where a field's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Takes {
    /// Nothing: BIBFRAME or the form decides.
    Nothing,
    /// The official list alone.
    Official,
    /// A list of the library.
    Lists,
    /// Authorities of some of these kinds.
    Kinds(&'static [SubjectKind]),
}

/// What `named` takes (item 21).
pub(super) fn takes(blank: &Blank, named: FieldName) -> Takes {
    let kinds = authority_kinds(named);
    if !kinds.is_empty() {
        return Takes::Kinds(kinds);
    }
    if named.is_fixed() {
        return Takes::Nothing;
    }
    match blank.field(named).map(|field| &field.input) {
        Some(FormInput::Text { .. } | FormInput::Texts { .. }) => Takes::Lists,
        Some(FormInput::Rows { blank, .. }) if has(blank, "kept") && !has(blank, "class") => {
            if has(blank, "concept") {
                Takes::Official
            } else if has(blank, "text") {
                Takes::Lists
            } else {
                Takes::Nothing
            }
        }
        _ => Takes::Nothing,
    }
}

fn has(row: &[FormCell], name: &str) -> bool {
    row.iter().any(|cell| cell.column.name == name)
}

/// The first field of `template` with a source it cannot have.
pub(super) fn misplaced(t: &I18n, template: &FormTemplate) -> Option<FieldName> {
    let blank = Blank::new(t);
    let fits = |named, source: &ValueSource| match (takes(&blank, named), source) {
        (Takes::Official, ValueSource::Official) | (Takes::Lists, ValueSource::List(_)) => true,
        (Takes::Kinds(allowed), ValueSource::Authorities(kinds)) => {
            kinds.iter().all(|kind| allowed.contains(kind))
        }
        _ => false,
    };
    let mut fields = template.fields();
    fields.find_map(|kept| {
        let source = kept.source.as_ref()?;
        (!fits(kept.field, source)).then_some(kept.field)
    })
}

/// Whether the form lets `field` have several values, each in a row that says no more than
/// its own. The relations and the hosts hold several properties in one field.
pub(super) fn repeats(field: &FormField) -> bool {
    !matches!(field.change, "Relations" | "Hosts")
        && matches!(
            field.input,
            FormInput::Rows { .. } | FormInput::Values { .. } | FormInput::Texts { .. }
        )
}

/// The list `id` among `lists`.
pub(super) fn list(lists: &[KeptList], id: ValueListId) -> Option<&ValueList> {
    lists
        .iter()
        .find(|kept| kept.id == id)
        .map(|kept| &kept.list)
}

/// Draws the fields of `entity` by the sources of `template`, and by where it takes one
/// value.
pub(super) fn draw(
    t: &I18n,
    entity: EntityKind,
    sections: &mut [FormSection],
    template: &FormTemplate,
    lists: &[KeptList],
) {
    for kept in template
        .fields()
        .filter(|kept| kept.field.entity() == entity && !kept.field.is_fixed())
        .filter(|kept| kept.single || kept.source.is_some())
    {
        for field in sections
            .iter_mut()
            .flat_map(|section| &mut section.fields)
            .filter(|field| is_of(entity, field, kept.field))
        {
            field.asked.single = kept.single && repeats(field);
            match &kept.source {
                None => {}
                Some(ValueSource::Official) => official(field),
                Some(ValueSource::List(id)) => {
                    // A list that could not be read leaves the field free.
                    if let Some(list) = list(lists, *id)
                        && listed(field, list, &t.get("form-source-outside"))
                    {
                        field.asked.source = Some(format!("list:{}", id.0));
                    }
                }
                Some(ValueSource::Authorities(kinds)) => limited(field, kinds),
            }
        }
    }
}

/// The cells of a text or an address are out of sight while they are empty: the style sheet
/// reads the source.
fn official(field: &mut FormField) {
    if let FormInput::Rows { blank, .. } = &field.input
        && has(blank, "concept")
    {
        field.asked.source = Some("official".to_owned());
    }
}

/// The choices of a field of `list` that holds `values`: none first, and the ones it has
/// from outside the list last, each with its `mark` (item 24).
fn options<'a>(
    list: &ValueList,
    values: impl IntoIterator<Item = &'a str>,
    mark: &str,
) -> Vec<FormOption> {
    let option = |value: &str, label: String| FormOption {
        value: value.to_owned(),
        label,
        icon: None,
    };
    let mut options = vec![option("", String::new())];
    options.extend(list.values.iter().map(|one| option(one, one.clone())));
    for value in values {
        if !options.iter().any(|option| option.value == value) {
            options.push(option(value, format!("{value} ({mark})")));
        }
    }
    options
}

/// Turns the text of `field` into a choice of `list`, and says whether it has one.
fn listed(field: &mut FormField, list: &ValueList, mark: &str) -> bool {
    match &mut field.input {
        FormInput::Text { value, .. } => {
            let mut options = options(list, [value.as_str()], mark);
            // The form writes the empty choice itself while there is no value.
            if value.is_empty() {
                options.remove(0);
            }
            field.input = FormInput::Select {
                value: std::mem::take(value),
                options,
            };
        }
        FormInput::Texts { values, .. } => {
            let mut options = options(list, values.iter().map(String::as_str), mark);
            options.remove(0);
            field.input = FormInput::Values {
                values: std::mem::take(values),
                options,
            };
        }
        FormInput::Rows { rows, blank } if has(blank, "kept") && has(blank, "text") => {
            let cells = rows.iter_mut().flatten().chain(blank);
            for cell in cells.filter(|cell| cell.column.name == "text") {
                cell.column.kind = ColumnKind::Select(options(list, [cell.value.as_str()], mark));
            }
        }
        _ => return false,
    }
    true
}

/// Leaves only `kinds` to choose, and the kind a stored row has.
fn limited(field: &mut FormField, kinds: &[SubjectKind]) {
    let names: Vec<_> = kinds
        .iter()
        .filter_map(|kind| Some(subject_names(*kind)?.0))
        .collect();
    let FormInput::Rows { rows, blank } = &mut field.input else {
        return;
    };
    for cell in blank.iter_mut().filter(|cell| cell.column.name == "kind") {
        if let Some(first) = names.first()
            && !names.contains(&cell.value.as_str())
        {
            (*first).clone_into(&mut cell.value);
        }
    }
    let cells = rows.iter_mut().flatten().chain(blank);
    for cell in cells.filter(|cell| cell.column.name == "kind") {
        if let ColumnKind::Select(options) = &mut cell.column.kind {
            options.retain(|option| {
                option.value == cell.value || names.contains(&option.value.as_str())
            });
        }
    }
    field.asked.source = Some(format!("kinds:{}", names.join(",")));
}

#[cfg(test)]
#[path = "sources_tests.rs"]
mod tests;
