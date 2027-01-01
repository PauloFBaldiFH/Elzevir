// SPDX-License-Identifier: GPL-3.0-or-later
//! What a record template asks of the copies of a record, in the item grid and in the
//! form of one copy (docs/specs/catalog/record-templates.md, items 27 to 32).

use elzevir_domain::catalog::{ItemId, SubjectKind};
use elzevir_domain::form_template::{FieldName, FormTemplate, TemplateField};
use elzevir_domain::statement::{EntityKind, Statement, Value};

use crate::form_demands::{Holds, one, required, stated};
use crate::form_sources::{stated_texts, unlisted};
use crate::items::{GridItem, ItemFields, ItemRow};

/// The property of an Item that a column of the grid keeps; none for the prices, which the
/// ontology has no property for (item 27).
#[must_use]
pub fn property_of(column: &str) -> Option<&'static str> {
    Some(match column {
        "barcode" | "inventory_number" | "copy_number" => "identifiedBy",
        "call_number" => "shelfMark",
        "home_branch" | "holding_branch" => "heldBy",
        "location" | "collection" => "sublocation",
        "policy" => "usageAndAccessPolicy",
        _ => return None,
    })
}

/// Whether every copy has `property`, so that no template puts it out of sight.
#[must_use]
pub fn always_there(property: &str) -> bool {
    matches!(property, "heldBy" | "status" | "usageAndAccessPolicy")
}

/// Whether `template` says anything of copies. One that does not leaves them as they are
/// without a template (item 27).
#[must_use]
pub fn speaks_of_copies(template: &FormTemplate) -> bool {
    template
        .fields()
        .any(|kept| kept.field.entity() == EntityKind::Item)
}

/// A copy as a form leaves it: what the grid keeps of it and its statements.
#[derive(Debug, Clone, Copy)]
pub struct CopyLeft<'a> {
    /// Its columns.
    pub fields: &'a ItemFields,
    /// Its statements.
    pub statements: &'a [Statement],
}

impl<'a> Holds<'a> for CopyLeft<'a> {
    fn values(self, field: FieldName) -> usize {
        let of = self.fields;
        let own = match field.property() {
            "identifiedBy" => {
                let numbers = [&of.barcode, &of.inventory_number, &of.copy_number];
                numbers.into_iter().map(|text| one(text.as_deref())).sum()
            }
            "shelfMark" => one(of.call_number.as_deref()),
            "sublocation" => {
                usize::from(of.location.is_some()) + usize::from(of.collection.is_some())
            }
            // The date of the purchase is on no form, so nothing here says it is missing.
            "immediateAcquisition" => 1,
            property => usize::from(always_there(property)),
        };
        own + stated(self.statements, field.property()).count()
    }

    fn texts(self, field: FieldName) -> Vec<&'a str> {
        stated_texts(self.statements, field).collect()
    }

    fn unlisted(self, field: FieldName) -> Vec<&'a Value> {
        unlisted(self.statements, field)
    }

    fn headings(self, _: FieldName) -> Vec<(&'a str, SubjectKind, bool)> {
        Vec::new()
    }
}

/// A cell of the grid that a template requires and a row leaves empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyCell<'a> {
    /// Zero-based position of the row in the batch.
    pub row: usize,
    /// The column that the refusal points to.
    pub column: &'static str,
    /// Whether the copy is stored and had a value.
    pub had: bool,
    /// The field of the template.
    pub field: &'a TemplateField,
}

/// The cells of `rows` that `template` requires and that a new copy lacks or a stored one
/// loses (item 30). `numbered` says that the save gives an empty barcode one;
/// `statements` are those of a stored copy.
///
/// # Errors
///
/// Those of `statements`.
pub fn empty_cells<'a, E>(
    template: &'a FormTemplate,
    rows: &[ItemRow],
    stored: &[GridItem],
    numbered: bool,
    mut statements: impl FnMut(ItemId) -> Result<Vec<Statement>, E>,
) -> Result<Vec<EmptyCell<'a>>, E> {
    let asked: Vec<_> = required(template, EntityKind::Item)
        .filter_map(|kept| Some((kept, first_column(kept.field)?)))
        .collect();
    let mut empty = Vec::new();
    for (row, sent) in rows.iter().enumerate() {
        let before = sent.id.map(|id| stored.iter().find(|item| item.id == id));
        // An unknown copy is refused by the save itself.
        if before == Some(None) {
            continue;
        }
        for (field, column) in &asked {
            let holds = |fields: &ItemFields, statements: &[Statement]| {
                let left = CopyLeft { fields, statements };
                left.values(field.field) > 0
            };
            if holds(&sent.fields, &[]) || (*column == "barcode" && numbered) {
                continue;
            }
            let had = before
                .flatten()
                .is_some_and(|item| holds(&item.fields, &[]));
            let lost = match sent.id {
                None => true,
                // What it already lacked is not refused, nor what a statement still says.
                Some(id) => had && !holds(&sent.fields, &statements(id)?),
            };
            if lost {
                empty.push(EmptyCell {
                    row,
                    column,
                    had,
                    field,
                });
            }
        }
    }
    Ok(empty)
}

/// The column that stands for `field` in a refusal; none for one the grid does not keep.
fn first_column(field: FieldName) -> Option<&'static str> {
    Some(match field.property() {
        "identifiedBy" => "barcode",
        "shelfMark" => "call_number",
        "sublocation" => "location",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "form_items_tests.rs"]
mod tests;
