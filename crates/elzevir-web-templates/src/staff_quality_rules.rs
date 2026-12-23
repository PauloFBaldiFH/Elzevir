// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library expects of a record, under Administration
//! (docs/specs/catalog/quality-rules.md, items 12 to 14).

use askama::Template;

use crate::I18n;

/// One property the library may expect.
pub struct QualityOption {
    /// The value posted: the entity and the property.
    pub value: String,
    /// The property, by its name in the form.
    pub label: String,
    /// How many records miss it, in words, when it was counted.
    pub missing: Option<String>,
    /// Whether it is marked.
    pub checked: bool,
}

/// The properties of one section of the record form.
pub struct QualityGroup {
    /// The section.
    pub name: String,
    /// How many are marked, in words, when some are; the section then starts open.
    pub marked: Option<String>,
    /// The properties.
    pub options: Vec<QualityOption>,
}

/// The properties of one entity.
pub struct QualityEntity {
    /// The entity.
    pub name: String,
    /// Its sections.
    pub groups: Vec<QualityGroup>,
}

/// `GET /equipe/admin/qualidade`.
#[derive(Template)]
#[template(path = "staff_quality_rules.html")]
pub struct QualityRulesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The version of the rules the form edits.
    pub row_version: i64,
    /// How many records are incomplete under the rules in force.
    pub now: String,
    /// Whether a rule is still reading the catalog.
    pub measuring: bool,
    /// The properties offered.
    pub entities: Vec<QualityEntity>,
    /// What the rules marked would find, when asked.
    pub preview: Option<String>,
    /// Whether the form holds marks that were not saved.
    pub unsaved: bool,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}
