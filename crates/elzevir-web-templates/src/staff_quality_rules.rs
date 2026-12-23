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
    /// The staff listing of those records, for a rule in force.
    pub records: Option<String>,
    /// Whether it is marked.
    pub checked: bool,
}

/// What a block misses, on the button that goes to the first field
/// (quality-rules.md, items 16 and 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingMark {
    /// "2 missing".
    pub text: String,
    /// The properties, by their names in the form.
    pub names: String,
}

/// The menu "To fill in" of the staff listing (quality-rules.md, item 19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteMenu {
    /// Any expected property, then each one.
    pub options: Vec<IncompleteOption>,
    /// Whether the filter in force answers from a catalog not read whole yet (item 21).
    pub measuring: bool,
}

/// One choice of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteOption {
    /// What the records miss.
    pub label: String,
    /// The listing with it as the filter; `None` when it is the filter in force.
    pub add_url: Option<String>,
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

/// What the library's Koha required and the rules in force do not ask yet
/// (quality-rules.md, section 6).
pub struct QualitySuggestion {
    /// The properties, one line for each entity.
    pub groups: Vec<String>,
    /// The page with them marked; `None` when they are.
    pub mark_url: Option<String>,
    /// The Koha fields no rule answers for, in words.
    pub without_rule: Option<String>,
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
    /// What Koha required, while some of it is not in force.
    pub suggestion: Option<QualitySuggestion>,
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
