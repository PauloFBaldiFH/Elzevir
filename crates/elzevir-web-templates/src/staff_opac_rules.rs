// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public does not see by rule, under Administration
//! (docs/specs/catalog/opac-visibility.md, items 18 to 21).

use askama::Template;

use crate::I18n;

/// One rule the form offers.
pub struct OpacRuleOption {
    /// The value posted: the criterion, and the number after a colon.
    pub value: String,
    /// What it hides, in words.
    pub label: String,
    /// How many Items it matches now, in words.
    pub count: String,
    /// Whether it is marked.
    pub checked: bool,
}

/// The rules about one thing, such as the collection.
pub struct OpacRuleGroup {
    /// What the rules read.
    pub name: String,
    /// How many are marked, in words, when some are.
    pub marked: Option<String>,
    /// Whether the group starts open.
    pub open: bool,
    /// The rules.
    pub options: Vec<OpacRuleOption>,
}

/// One patron category that may see what the rules hide (item 28).
pub struct OpacExemptCategory {
    /// Its row.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is marked.
    pub checked: bool,
}

/// The choice of saying in the OPAC how many copies of a title are on the way
/// (docs/specs/acquisitions/orders.md, item 24a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnOrderView {
    /// The version of the catalog settings the form edits.
    pub row_version: i64,
    /// Whether the OPAC says it now.
    pub on: bool,
    /// How many titles it is about now.
    pub titles: String,
    /// The last change, which can be undone.
    pub last: Option<String>,
}

/// For how many days the searches of the public without a result are kept
/// (docs/specs/opac/searches-without-result.md, items 19 to 22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissedDaysView {
    /// The version of the catalog settings the form edits.
    pub row_version: i64,
    /// The days in the field.
    pub days: u16,
    /// The most it takes.
    pub most: u16,
    /// The period in force and whose choice it is.
    pub source: String,
    /// Whether the library saved one, which it may take back.
    pub saved: bool,
    /// What the days in the field would delete, when asked.
    pub preview: Option<String>,
    /// The last change, which can be undone.
    pub last: Option<String>,
}

/// `GET /equipe/admin/visibilidade`.
#[derive(Template)]
#[template(path = "staff_opac_rules.html")]
pub struct OpacRulesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The version of the rules the form edits.
    pub row_version: i64,
    /// What the rules in force hide.
    pub now: String,
    /// The rules offered.
    pub groups: Vec<OpacRuleGroup>,
    /// Whether a record left without copies is marked to leave too.
    pub hides_emptied: bool,
    /// Where the value of that choice comes from.
    pub source: String,
    /// The patron categories, to mark the ones that see what the rules hide.
    pub exempt: Vec<OpacExemptCategory>,
    /// What the rules marked would hide, when asked.
    pub preview: Option<String>,
    /// Whether the form holds marks that were not saved.
    pub unsaved: bool,
    /// What the last command did.
    pub notice: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
    /// The choice of showing the copies on the way, when orders are kept.
    pub on_order: Option<OnOrderView>,
    /// The period of the searches without a result, when they are counted.
    pub missed_days: Option<MissedDaysView>,
    /// Who may report a mistake in a record, when reports are kept.
    pub who_reports: Vec<crate::WhoReportsView>,
    /// The page of the most used titles, when they are counted.
    pub popular: Option<OnOrderView>,
    /// The next shelf, when the shelves are connected.
    pub shelf: Option<crate::NextShelfView>,
    /// The choice to list a visitor's own searches.
    pub own_searches: Option<OnOrderView>,
}
