// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements of a nested resource as named lines of the form, in place of a box of
//! `property: value` text (docs/specs/catalog/editing.md, items 57 to 59).

use askama::Template;

use crate::{FormOption, I18n};

/// The lines of one row's nested resource, and the class "+ Detail" offers properties of.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetailCell {
    /// The class of the row's resource, such as `ProvisionActivity`; empty when the row
    /// can take no lines.
    pub class: String,
    /// Its statements, a nested resource's own ones right under it, one level further in.
    pub lines: Vec<DetailLine>,
}

/// One statement as a line: the property's label and the field its value takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailLine {
    /// How far in: 0 for a statement of the row's resource.
    pub depth: usize,
    /// The property's local name, such as `date`.
    pub property: String,
    /// The property's label in the ontology, which the page shows in its language.
    pub label: &'static str,
    /// Its value.
    pub value: DetailValue,
}

/// The field of a line, by what its property takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailValue {
    /// A text, and its language when it has one.
    Literal {
        /// The text.
        text: String,
        /// The language tag, possibly empty.
        language: String,
    },
    /// A concept of the property's vocabulary, as `scheme/code`.
    Concept {
        /// The choices, the empty one first.
        options: Vec<FormOption>,
        /// The chosen one, possibly empty.
        chosen: String,
    },
    /// A resource by its name, or a link when the name is an IRI.
    Named {
        /// The class of the resource; empty when the property takes only a link.
        class: String,
        /// Its name or the IRI.
        name: String,
    },
    /// A value the line cannot edit (an entity of the catalogue), shown and kept.
    Kept {
        /// What is shown.
        shown: String,
        /// The value as JSON, sent back as it is.
        json: String,
    },
}

impl DetailLine {
    /// The label shown; a property the ontology does not have, by its name.
    #[must_use]
    pub fn shown_label(&self, t: &I18n) -> String {
        if self.label.is_empty() {
            self.property.clone()
        } else {
            t.ontology(&self.property, self.label)
        }
    }

    /// Whether the line names an outside resource by its IRI.
    #[must_use]
    pub fn is_link(&self) -> bool {
        matches!(&self.value, DetailValue::Named { name, .. }
            if name.starts_with("http://") || name.starts_with("https://"))
    }

    /// The depth of the lines under it.
    #[must_use]
    pub const fn inner(&self) -> usize {
        self.depth + 1
    }
}

/// One new, empty line, as "+ Detail" adds it.
#[derive(Template)]
#[template(path = "staff_detail_line_alone.html")]
pub struct DetailLineFragment<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The line.
    pub line: DetailLine,
}

/// The properties "+ Detail" offers for a class (item 58).
#[derive(Template)]
#[template(path = "staff_detail_picker.html")]
pub struct DetailPicker<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The class's label.
    pub class_label: String,
    /// The class's own properties, as `(name, label)`.
    pub own: Vec<(String, String)>,
    /// The properties of no class.
    pub anywhere: Vec<(String, String)>,
}
