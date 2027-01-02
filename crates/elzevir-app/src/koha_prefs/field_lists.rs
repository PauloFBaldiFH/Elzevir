// SPDX-License-Identifier: GPL-3.0-or-later
//! The lists of fields among Koha's preferences, each read as the fields that exist here.

use elzevir_domain::guarantor::SharedField;
use elzevir_domain::patron_form::FormField;

use super::Values;
use crate::circulation_settings::{ChoiceValue, OptionSet};

/// The field of an Item each subfield of `952` holds, in Koha's own framework.
const ITEM_SUBFIELDS: [(&str, &str); 20] = [
    ("952$a", "home_branch"),
    ("952$b", "holding_branch"),
    ("952$y", "policy"),
    ("952$c", "location"),
    ("952$8", "collection"),
    ("952$o", "call_number"),
    ("952$t", "copy_number"),
    ("952$i", "inventory_number"),
    ("952$g", "price"),
    ("952$v", "replacement_price"),
    ("952$d", "acquired_on"),
    ("952$e", "came_from"),
    ("952$w", "replacement_price_on"),
    ("952$1", "lost"),
    ("952$4", "damaged"),
    ("952$0", "withdrawn"),
    ("952$7", "not_for_loan"),
    ("952$5", "restricted"),
    ("952$z", "public_note"),
    ("952$x", "staff_note"),
];

/// The fields a limited account changes (docs/specs/catalog/item-batches.md, item 44).
/// Koha has a list for the batch form and another for one Item, and an empty list limits
/// nothing; Elzevir has one list for both, so it takes the fields that every list Koha
/// filled allows. `None`, so that the report says it was not brought, when those lists
/// leave no field Elzevir has: an empty choice would open every field.
///
/// Koha: `tools/batchMod.pl` and `cataloguing/additem.pl`, `split ' '` of each preference.
pub(super) fn limited_item_fields(values: &Values) -> Option<ChoiceValue> {
    let [batch, single] = [
        "SubfieldsToAllowForRestrictedBatchmod",
        "SubfieldsToAllowForRestrictedEditing",
    ];
    if !values.has(batch) && !values.has(single) {
        return None;
    }
    let lists: Vec<Vec<&str>> = [batch, single]
        .into_iter()
        .map(|name| values.get(name).split_whitespace().collect())
        .filter(|list: &Vec<&str>| !list.is_empty())
        .collect();
    if lists.is_empty() {
        return Some(ChoiceValue::OptionSet(OptionSet::EMPTY));
    }
    let fields: Vec<&str> = ITEM_SUBFIELDS
        .iter()
        .filter(|(subfield, _)| lists.iter().all(|list| list.contains(subfield)))
        .map(|(_, field)| *field)
        .collect();
    if fields.is_empty() {
        return None;
    }
    OptionSet::of(fields).map(ChoiceValue::OptionSet)
}

/// Koha's columns, joined by bars, as fields of the patron form
/// (docs/specs/circulation/patron-form.md, item 9). Each field comes from one or more
/// columns, and `takes` says from which of them the preference names whether it is one: any
/// for a required field, every one for a field left out, so a field the library still uses
/// never disappears. A column with no field in Elzevir, such as `sex`, brings nothing, and
/// the surname and the card number are always required.
pub(super) fn form_fields(
    text: &str,
    takes: impl Fn(&[(&str, bool)]) -> bool,
) -> Option<ChoiceValue> {
    let named: Vec<&str> = text.split('|').map(str::trim).collect();
    let chosen = FormField::ALL.into_iter().filter(|field| {
        let columns = form_columns(*field);
        let fed: Vec<(&str, bool)> = columns.iter().map(|c| (*c, named.contains(c))).collect();
        !fed.is_empty() && takes(&fed)
    });
    OptionSet::of(chosen.map(FormField::name)).map(ChoiceValue::OptionSet)
}

/// Koha's columns of `borrowers` that make a field of the patron form; none for a field that
/// is an additional one there.
const fn form_columns(field: FormField) -> &'static [&'static str] {
    match field {
        FormField::FirstName => &["firstname"],
        FormField::PreferredName => &["preferred_name"],
        FormField::Cpf | FormField::ExternalId => &[],
        FormField::DateOfBirth => &["dateofbirth"],
        FormField::Email => &["email"],
        FormField::SecondEmail => &["emailpro"],
        FormField::Phone => &["phone", "mobile", "phonepro"],
        FormField::Address => crate::patron_sheet::ADDRESS,
        FormField::StaffNote => &["borrowernotes"],
    }
}

/// The kinds of note of Koha's list of MARC21 fields, joined by commas (docs/specs/catalog/
/// opac-visibility.md, item 32). A field with no kind of its own, which the record in the OPAC
/// never shows among the notes, is left out; a list of nothing else is not brought, and the
/// report says so.
///
/// Koha: `Koha::Biblio::get_marc_notes`, `NotesToHide`
pub(super) fn hidden_notes(text: &str) -> Option<ChoiceValue> {
    let kinds: Vec<&str> = text
        .split(',')
        .flat_map(|tag| crate::marc_mapping::note_kinds(tag.trim()))
        .collect();
    if kinds.is_empty() && !text.trim().is_empty() {
        return None;
    }
    OptionSet::of(kinds).map(ChoiceValue::OptionSet)
}

/// The fields the desk form folds, from Koha's two preferences on the same question
/// (docs/specs/circulation/patron-form.md, item 14): the ones in a section the full form
/// `collapsed` and, when the library chose what its `quick` form shows, the ones it does not
/// show there.
///
/// Koha: `memberentrygen.tt`, the sections of `CollapseFieldsPatronAddForm` joined by commas
/// and the columns of `PatronQuickAddFields` joined by bars.
pub(super) fn folded_fields(collapsed: &str, quick: &str) -> Option<ChoiceValue> {
    let sections: Vec<&str> = collapsed.split(',').map(str::trim).collect();
    let shown: Vec<&str> = quick
        .split('|')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let chosen = FormField::ALL.into_iter().filter(|field| {
        let section = match field {
            FormField::FirstName | FormField::PreferredName | FormField::DateOfBirth => "identity",
            FormField::Email | FormField::SecondEmail | FormField::Phone => "primary_contact",
            FormField::Address => "primary_address",
            FormField::StaffNote => "lib_setup",
            FormField::Cpf | FormField::ExternalId => "additional",
        };
        let left_out = !shown.is_empty()
            && !form_columns(*field)
                .iter()
                .any(|column| shown.contains(column));
        sections.contains(&section) || left_out
    });
    OptionSet::of(chosen.map(FormField::name)).map(ChoiceValue::OptionSet)
}

/// Koha's columns, joined by commas, as the fields a dependent's form copies from the
/// guarantor (docs/specs/circulation/guarantors.md, item 20): any column of a field brings
/// it, and a column with no field in Elzevir, such as the alternate address, nothing.
pub(super) fn shared_fields(text: &str) -> Option<ChoiceValue> {
    let named: Vec<&str> = text.split(',').map(str::trim).collect();
    let chosen = SharedField::ALL.into_iter().filter(|field| {
        let columns: &[&str] = match field {
            SharedField::Surname => &["surname"],
            SharedField::Email => &["email", "emailpro"],
            SharedField::Phone => &["phone", "mobile", "phonepro"],
            SharedField::Address => crate::patron_sheet::ADDRESS,
        };
        columns.iter().any(|column| named.contains(column))
    });
    OptionSet::of(chosen.map(SharedField::name)).map(ChoiceValue::OptionSet)
}
