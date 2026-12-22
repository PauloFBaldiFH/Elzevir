// SPDX-License-Identifier: GPL-3.0-or-later
//! The form that exports the authority file (docs/specs/catalog/authority-export.md,
//! items 25 to 30).

use askama::Template;

use crate::I18n;

/// The form: which authorities, in which format, numbered by whom.
#[derive(Template)]
#[template(path = "staff_authority_export.html")]
pub struct AuthorityExportPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The authorities a search found, when the list of authorities led here.
    pub found: Option<FoundAuthorities>,
    /// The classes to choose from, without a search.
    pub classes: Vec<ExportChoice>,
    /// The formats.
    pub formats: Vec<ExportChoice>,
    /// The organization code that numbers the authorities made here.
    pub agency: String,
    /// Whether that code is why nothing was exported: the field takes the focus.
    pub agency_refused: bool,
    /// Why nothing was exported.
    pub refused: Option<String>,
    /// The authorities that cannot go out in the format chosen.
    pub left: Option<LeftOut>,
}

/// What a search of the list of authorities found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundAuthorities {
    /// How many and by which search, in the screen's language.
    pub text: String,
    /// The search.
    pub query: String,
    /// The `classe` of the tab searched.
    pub class: &'static str,
    /// The list, as the search left it.
    pub list: String,
}

/// One class or one format of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportChoice {
    /// What the form sends.
    pub value: &'static str,
    /// Its name.
    pub label: String,
    /// What it is for; empty when the name says it.
    pub hint: String,
    /// Whether it is chosen.
    pub checked: bool,
}

/// The authorities left out, before the file is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// How many cannot go out, and how many can.
    pub text: String,
    /// The first of them, each with its number and the reason.
    pub rows: Vec<String>,
    /// How many are not shown.
    pub more: Option<String>,
    /// The button that exports the others; `None` when there are none.
    pub others: Option<String>,
}
